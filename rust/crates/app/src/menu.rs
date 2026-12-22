//! The menu that every program of macOS has. Its «Quit» ends the program at once, past everything the window does when
//! it is closed: a sheet would stop in the middle of a stroke without a question.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::NSString;

/// Takes Cmd+Q from the menu, so that the window is told of it like of any other key. The entry itself stays, for a hand
/// that means it; `guardian` lets the motors go then.
pub fn give_up_quit_key() {
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let Some(menu) = NSApplication::sharedApplication(main_thread).mainMenu() else { return };
    for entry in menu.itemArray().to_vec().iter().filter_map(|title| title.submenu()).flat_map(|m| m.itemArray().to_vec()) {
        if entry.keyEquivalent().to_string() == "q" {
            entry.setKeyEquivalent(&NSString::new());
        }
    }
}

/// Takes a place in the Dock and the bar of menus. The application that an update of the Python program leaves is still the
/// old one but for the program in it, and its `Info.plist` says `LSUIElement`: that program had its page in the browser and
/// no window.
pub fn stand_in_the_dock() {
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main_thread);
    if app.activationPolicy() != NSApplicationActivationPolicy::Regular {
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    }
}
