//! `vecscribe-bridge`: the buffering serial-to-TCP bridge of `bridge.py` as one program, for the computer the
//! plotter is plugged into. Copy it there and run
//!
//! ```text
//! vecscribe-bridge --port COM3 --listen ADDRESS_OF_THIS_PC:7000
//! ```
//!
//! then choose «Другой адрес» in VecScribe and enter `socket://ADDRESS_OF_THIS_PC:7000`. Nothing else is needed on
//! that computer: no Python, no pyserial.

use std::net::{SocketAddr, TcpListener, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use vecscribe_device::bridge::Bridge;
use vecscribe_device::ports::listed;
use vecscribe_device::transport::open_transport;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "Buffering serial-to-TCP bridge for a Grbl plotter.

Usage: vecscribe-bridge --port PORT [--baud 115200] [--listen ADDRESS:PORT]
       vecscribe-bridge --list

  --port PORT       the plotter's serial port, e.g. COM3 or /dev/ttyUSB0
                    (demo: a simulated plotter, to try the bridge without one)
  --baud N          its speed, 115200 by default
  --listen ADDRESS:PORT
                    where VecScribe connects, 127.0.0.1:7000 by default;
                    the address of this computer in the network (or 0.0.0.0)
                    lets other computers connect
  --list            the serial ports of this computer
  --version         this program's version

VecScribe connects to socket://ADDRESS:PORT («Другой адрес» in its port list).
Only one client at a time; when it vanishes mid-sheet the pen is lifted.";

/// What was asked on the command line.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Bridge { port: String, baud: u32, listen: String },
    List,
    Version,
    Help,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Asked, String> {
    let (mut port, mut baud, mut listen) = (None, 115_200, "127.0.0.1:7000".to_owned());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // `--name=value` as argparse takes it
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name.to_owned(), Some(value.to_owned())),
            _ => (arg, None),
        };
        let mut value = || inline.clone().or_else(|| args.next()).ok_or_else(|| format!("{name} needs a value"));
        match name.as_str() {
            "--port" => port = Some(value()?),
            "--baud" => {
                let typed = value()?;
                baud = typed.parse().ok().filter(|b| *b > 0).ok_or_else(|| format!("--baud: not a speed: {typed}"))?;
            }
            "--listen" => listen = value()?,
            "--list" => return Ok(Asked::List),
            "--version" => return Ok(Asked::Version),
            "-h" | "--help" => return Ok(Asked::Help),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    let port = port.ok_or("--port is needed, e.g. --port COM3 (--list shows the ports)")?;
    Ok(Asked::Bridge { port, baud, listen })
}

/// `--listen` as `bridge.py` reads it: the part after the last colon is the port, an empty address is this
/// computer alone.
fn address(listen: &str) -> Result<SocketAddr, String> {
    let (host, port) = listen.rsplit_once(':').unwrap_or(("", listen));
    let port: u16 = port.parse().map_err(|_| format!("--listen: not a port: {port}"))?;
    let host = if host.is_empty() { "127.0.0.1" } else { host.trim_start_matches('[').trim_end_matches(']') };
    (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("--listen: {host}: {e}"))?
        .next()
        .ok_or_else(|| format!("--listen: {host}: no address"))
}

/// A line of the log, with the time in UTC: the program reads no time zones.
fn say(message: &str) {
    eprintln!("{} {message}", stamp(SystemTime::now()));
}

fn stamp(now: SystemTime) -> String {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil(days);
    let in_day = seconds % 86_400;
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", in_day / 3600, in_day / 60 % 60, in_day % 60)
}

/// The date of a day counted from 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    (year_of_era + era * 400 + i64::from(month <= 2), month, day)
}

fn main() -> ExitCode {
    let asked = match parse(std::env::args().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("{why}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let (port, baud, listen) = match asked {
        Asked::Help => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Asked::Version => {
            println!("vecscribe-bridge {VERSION}");
            return ExitCode::SUCCESS;
        }
        Asked::List => {
            let ports = listed();
            if ports.is_empty() {
                println!("no serial ports");
            }
            for p in ports {
                println!("{}{}", p.port, if p.name.is_empty() { String::new() } else { format!("  {}", p.name) });
            }
            return ExitCode::SUCCESS;
        }
        Asked::Bridge { port, baud, listen } => (port, baud, listen),
    };
    let address = match address(&listen) {
        Ok(address) => address,
        Err(why) => {
            say(&why);
            return ExitCode::from(2);
        }
    };
    // DTR and RTS stay low: raising them would reset an ESP32 and lose its zero
    let wire = match open_transport(&port, baud, true) {
        Ok(wire) => wire,
        Err(e) => {
            say(&format!("{e} (is the factory software closed?)"));
            return ExitCode::FAILURE;
        }
    };
    let listener = match TcpListener::bind(address) {
        Ok(listener) => listener,
        Err(e) => {
            say(&format!("cannot listen on {address}: {e}"));
            return ExitCode::FAILURE;
        }
    };
    say(&format!("listening on {address}, plotter on {port} at {baud} baud"));
    let bridge = Bridge::new(wire, say);
    let serial = Arc::clone(&bridge);
    std::thread::spawn(move || {
        let lost = serial.run_serial();
        say(&format!("serial port lost; restart the bridge: {lost}"));
        std::process::exit(1);
    });
    let failed = bridge.run_clients(&listener);
    say(&format!("cannot take clients: {failed}"));
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn parsed(line: &str) -> Result<Asked, String> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn the_command_line_is_read_as_bridge_py_reads_it() {
        let bridge = |port: &str, baud, listen: &str| Asked::Bridge { port: port.to_owned(), baud, listen: listen.to_owned() };
        assert_eq!(parsed("--port COM3"), Ok(bridge("COM3", 115_200, "127.0.0.1:7000")));
        assert_eq!(parsed("--port=COM3 --baud 250000 --listen=0.0.0.0:7001"), Ok(bridge("COM3", 250_000, "0.0.0.0:7001")));
        assert_eq!(parsed("--list"), Ok(Asked::List));
        assert_eq!(parsed("--port COM3 --version"), Ok(Asked::Version));
        assert!(parsed("").is_err_and(|e| e.contains("--port is needed")));
        assert!(parsed("--port").is_err_and(|e| e.contains("needs a value")));
        assert!(parsed("--port COM3 --baud fast").is_err_and(|e| e.contains("not a speed")));
        assert!(parsed("--port COM3 --verbose").is_err_and(|e| e.contains("unknown argument")));
    }

    #[test]
    fn the_address_to_listen_on() {
        assert_eq!(address("127.0.0.1:7000"), Ok(SocketAddr::from(([127, 0, 0, 1], 7000))));
        assert_eq!(address(":7001"), Ok(SocketAddr::from(([127, 0, 0, 1], 7001))));
        assert_eq!(address("7002"), Ok(SocketAddr::from(([127, 0, 0, 1], 7002))));
        assert_eq!(address("0.0.0.0:7000"), Ok(SocketAddr::from(([0, 0, 0, 0], 7000))));
        assert_eq!(address("[::1]:7000"), Ok(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], 7000))));
        assert!(address("0.0.0.0:http").is_err() && address("0.0.0.0:70000").is_err());
    }

    #[test]
    fn the_log_is_stamped_with_the_date_and_time() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01 00:00:00 UTC");
        let day = UNIX_EPOCH + Duration::from_secs(1_797_541_503); // 2026-12-17 21:05:03
        assert_eq!(stamp(day), "2026-12-17 21:05:03 UTC");
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(civil(11_017), (2000, 3, 1));
    }
}
