//! VecScribe in a window of its own: notes laid out on their sheets as the Python version lays them out.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backup;
mod calibration;
mod chooser;
mod crash;
mod figures;
mod frames;
mod history;
mod i18n;
mod kept;
mod keys;
mod legal;
mod look;
mod marks;
#[cfg(target_os = "macos")]
mod menu;
mod notebook;
mod notice;
mod opened;
mod own_hand;
mod pens;
mod pictures;
mod reach;
mod report;
mod rest;
mod samples;
mod seek;
mod sheet;
mod single;
mod stats;
mod strings;
mod system;
mod tabler;
mod tour;
mod tuning;
mod units;
mod update;
mod watch;
mod wizard;
mod wording;
mod work;

use std::ffi::OsString;
use std::path::PathBuf;

use app::{App, Start};
use vecscribe_device::guardian::ROLE;
use vecscribe_machine::profile::home_dir;

/// `vecscribe [FILE]`: a document, a photo, a drawing or a text to open; `--picture FILE.png` takes a picture of the window a
/// moment after it opens and ends the program, so that the window can be checked without a person; `--plot PORT`
/// connects, sets the zero and writes the first sheet, to see the plotter's panel at work; `--calibrate PORT WHAT`
/// connects and opens the calibration (`dialog`), the wizard (`pen`, `axes`, `field`), the settings (`settings`), the
/// policy (`privacy`), the statistics (`sent`), the report of a problem (`report`), the sheet that was left (`rest`) or
/// nothing (`panel`); `--notes` opens «Мои конспекты».
fn start(args: impl Iterator<Item = OsString>) -> Start {
    let mut start = Start::default();
    let mut args = args.peekable();
    if args.peek().is_some_and(|first| first == "serve") {
        // the Python program that has put this one in its own place starts it so: `serve --host ... --after-update`
        return start;
    }
    while let Some(arg) = args.next() {
        if arg == "--version" {
            // as `vecscribe --version` of the Python program, which an update starts to see it is the right one
            println!("vecscribe {}", update::VERSION);
            std::process::exit(0);
        } else if arg == "--picture" {
            start.picture = args.next().map(PathBuf::from);
        } else if arg == "--plot" {
            start.plot = args.next().map(|p| p.to_string_lossy().into_owned());
        } else if arg == "--notes" {
            start.notes = true;
        } else if arg == "--calibrate" {
            let port = args.next().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let what = args.next().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            start.calibrate = Some((port, what));
        } else {
            start.open = Some(PathBuf::from(arg));
        }
    }
    start
}

/// The logo for the bar of the window: the picture of 64 pixels out of the icon of the program.
fn window_icon() -> Option<iced::window::Icon> {
    const ICON: &[u8] = include_bytes!("../../../packaging/vecscribe.ico");
    const SIZE: u8 = 64;
    let count = usize::from(u16::from_le_bytes([ICON[4], ICON[5]]));
    let entry = ICON[6..].as_chunks::<16>().0.iter().take(count).find(|entry| entry[0] == SIZE)?;
    let at = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
    let mut reader = png::Decoder::new(std::io::Cursor::new(ICON.get(at..)?)).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let picture = reader.next_frame(&mut rgba).ok()?;
    if (picture.color_type, picture.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return None;
    }
    rgba.truncate(picture.buffer_size());
    iced::window::icon::from_rgba(rgba, picture.width, picture.height).ok()
}

fn main() -> iced::Result {
    // `vecscribe write|query|profile|fonts|licenses ...` is the command line, as with the Python program; on Windows the
    // window's program has no console, and `vecscribe-cli` is the one to use there
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|a| ["write", "query", "profile", "fonts", "licenses", "-h", "--help", ROLE].contains(&a.as_str()))
    {
        std::process::exit(vecscribe_cli::run(&args));
    }
    #[cfg(windows)]
    vecscribe_graphics::select();
    if let Some(home) = home_dir() {
        vecscribe_pdfium::keep_in(home.join("lib"));
        crash::watch(&home);
    }
    let asked = start(std::env::args_os().skip(1));
    // a window for a picture or a trial ends by itself and stands beside the ordinary one
    let _window = match home_dir() {
        Some(home) if asked.ordinary() => {
            match single::begin(&home, single::Request { open: asked.open, notes: asked.notes }, single::PATIENCE) {
                Ok(single::Start::First(lock)) => Some(lock),
                Ok(single::Start::Handed) => return Ok(()),
                Ok(single::Start::Unanswered) => {
                    notice::alert(app::spoken(&home).own(
                        "VecScribe уже открыт, но не отвечает. Закройте его окно и запустите программу ещё раз.",
                        "VecScribe is already open but does not answer. Close its window and start the program again.",
                    ));
                    return Ok(());
                }
                Ok(single::Start::Unasked(why)) => {
                    let words = app::spoken(&home).own(
                        "VecScribe уже открыт, но передать ему файл не удалось. Перейдите в его окно и откройте файл там.",
                        "VecScribe is already open, but the file could not be handed to it. Open the file in its window.",
                    );
                    notice::alert(&format!("{words}\n\n{why}"));
                    return Ok(());
                }
                // the disk of the notes knows no locks or cannot be written to: without this the program would never open
                Err(_) => None,
            }
        }
        _ => None,
    };
    update::tidy_in_background();
    iced::application(|| App::new(start(std::env::args_os().skip(1))), App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .scale_factor(App::scale)
        .subscription(App::subscription)
        .window(iced::window::Settings {
            size: app::WINDOW,
            // macOS takes the one of the bundle
            icon: if cfg!(target_os = "macos") { None } else { window_icon() },
            exit_on_close_request: false,
            ..Default::default()
        })
        .antialiasing(true)
        .run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_its_icon() {
        let (pixels, size) = window_icon().expect("the logo").into_raw();
        assert_eq!((size.width, size.height, pixels.len()), (64, 64, 64 * 64 * 4));
        assert!(pixels.chunks(4).any(|p| p[3] == 255), "something is drawn");
    }

    #[test]
    fn a_file_is_opened_and_the_start_after_an_update_from_python_is_not_one() {
        let of = |args: &[&str]| start(args.iter().map(OsString::from));
        assert_eq!(of(&["конспект.docx"]).open, Some(PathBuf::from("конспект.docx")));
        assert_eq!(of(&["--notes", "a b.pdf"]).open, Some(PathBuf::from("a b.pdf")));
        let after = of(&["serve", "--host", "127.0.0.1", "--port", "8765", "--after-update", "--no-browser"]);
        assert!(after.open.is_none() && after.calibrate.is_none() && after.plot.is_none() && after.picture.is_none());
    }
}
