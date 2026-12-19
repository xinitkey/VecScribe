//! The serial ports there are, as `studio.ports` of the Python version lists them with pyserial: USB first, since
//! a plotter is never the COM1 on the mainboard, and what the system calls the adapter where it says.
//!
//! pyserial knows the USB ids of every port; here USB is told apart the way each system allows without drivers:
//! Linux by the device's place in `/sys`, Windows by the driver in `HARDWARE\DEVICEMAP\SERIALCOMM`, macOS by the
//! port's name (`cu.usbserial-*`, `cu.usbmodem*`, `cu.wchusbserial*`, `cu.SLAB_USBtoUART`).

/// A serial port.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PortInfo {
    /// What it is opened by.
    pub port: String,
    /// What the system calls the adapter, or nothing.
    pub name: String,
    /// It is on USB.
    pub usb: bool,
    /// It is that of a Bluetooth device, most likely earphones: never chosen without a person.
    pub bluetooth: bool,
}

/// The ports there are, in no order.
pub fn listed() -> Vec<PortInfo> {
    let found: Vec<String> = serial2::SerialPort::available_ports()
        .map(|ports| ports.into_iter().map(|p| p.to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    describe(found)
}

#[cfg(target_os = "linux")]
fn describe(found: Vec<String>) -> Vec<PortInfo> {
    found
        .into_iter()
        .map(|port| {
            let file = std::path::Path::new(&port).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let device = std::fs::canonicalize(format!("/sys/class/tty/{file}/device")).ok();
            let usb = device.as_ref().is_some_and(|d| d.to_string_lossy().contains("/usb"));
            // the interface, then the USB device above it, says what it is
            let name = device
                .filter(|_| usb)
                .and_then(|d| {
                    d.ancestors()
                        .take(3)
                        .find_map(|dir| ["interface", "product"].iter().find_map(|f| std::fs::read_to_string(dir.join(f)).ok()))
                })
                .map(|n| n.trim().to_owned())
                .unwrap_or_default();
            let bluetooth = file.starts_with("rfcomm");
            PortInfo { port, name, usb, bluetooth }
        })
        .collect()
}

#[cfg(windows)]
fn describe(found: Vec<String>) -> Vec<PortInfo> {
    use std::os::windows::process::CommandExt;
    /// No console window flashes up.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let listing = std::process::Command::new("reg")
        .args(["query", r"HKLM\HARDWARE\DEVICEMAP\SERIALCOMM"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    let drivers = drivers(&listing);
    found
        .into_iter()
        .map(|port| {
            let driver = drivers.iter().find(|(p, _)| p.eq_ignore_ascii_case(&port)).map_or("", |(_, driver)| driver.as_str());
            let (usb, bluetooth) = (!driver.is_empty() && driver_is_usb(driver), driver_is_bluetooth(driver));
            PortInfo { port, name: String::new(), usb, bluetooth }
        })
        .collect()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn describe(found: Vec<String>) -> Vec<PortInfo> {
    found
        .into_iter()
        .map(|port| {
            let usb = name_is_usb(&port);
            // what is paired gives a port of its own name: `cu.AirPods`
            PortInfo { port, name: String::new(), usb, bluetooth: !usb }
        })
        .collect()
}

/// The names macOS gives the ports of USB adapters.
#[cfg_attr(all(any(target_os = "linux", windows), not(test)), expect(dead_code, reason = "macOS and the BSDs only"))]
fn name_is_usb(port: &str) -> bool {
    let file = port.rsplit('/').next().unwrap_or(port).to_ascii_lowercase();
    ["usb", "wch", "slab"].iter().any(|w| file.contains(w))
}

/// The ports and their drivers from `reg query HKLM\HARDWARE\DEVICEMAP\SERIALCOMM`:
/// `    \Device\USBSER000    REG_SZ    COM3`.
#[cfg_attr(all(not(windows), not(test)), expect(dead_code, reason = "Windows only"))]
fn drivers(listing: &str) -> Vec<(String, String)> {
    listing
        .lines()
        .filter_map(|line| {
            let (driver, port) = line.split_once("REG_SZ")?;
            let (driver, port) = (driver.trim(), port.trim());
            (!driver.is_empty() && !port.is_empty()).then(|| (port.to_owned(), driver.to_owned()))
        })
        .collect()
}

/// The ports on the mainboard are `\Device\Serial0`…, those of Bluetooth `\Device\BthModem0`…; the rest come with
/// the driver of a USB adapter (`USBSER`, `VCP`, `Silabser`, `CH341SER`…).
#[cfg_attr(all(not(windows), not(test)), expect(dead_code, reason = "Windows only"))]
fn driver_is_usb(driver: &str) -> bool {
    let d = driver.to_ascii_lowercase();
    !d.starts_with(r"\device\serial") && !driver_is_bluetooth(driver)
}

#[cfg_attr(all(not(windows), not(test)), expect(dead_code, reason = "Windows only"))]
fn driver_is_bluetooth(driver: &str) -> bool {
    driver.to_ascii_lowercase().contains("bth")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_adapters_are_told_by_their_names_and_drivers() {
        assert!(name_is_usb("/dev/cu.usbserial-0001") && name_is_usb("/dev/cu.wchusbserial1410"));
        assert!(name_is_usb("/dev/cu.SLAB_USBtoUART") && name_is_usb("/dev/cu.usbmodem14101"));
        assert!(!name_is_usb("/dev/cu.realmeBudsAir7Pro") && !name_is_usb("/dev/cu.Bluetooth-Incoming-Port"));
        let listing = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DEVICEMAP\\SERIALCOMM\r\n    \\Device\\Serial0    REG_SZ    COM1\r\n    \\Device\\USBSER000    REG_SZ    COM3\r\n    \\Device\\BthModem0    REG_SZ    COM5\r\n\r\n";
        let found = drivers(listing);
        assert_eq!(found.len(), 3);
        let usb: Vec<&str> = found.iter().filter(|(_, d)| driver_is_usb(d)).map(|(p, _)| p.as_str()).collect();
        assert_eq!(usb, ["COM3"]);
        let bluetooth: Vec<&str> = found.iter().filter(|(_, d)| driver_is_bluetooth(d)).map(|(p, _)| p.as_str()).collect();
        assert_eq!(bluetooth, ["COM5"]);
    }
}
