//! The profile and its file, which the Python versions read too.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};
use vecscribe_machine::profile::{Corner, MachineProfile, Motion, ProfileStore, StoreError};

/// What 0.3.10 knows; it refuses a whole file for anything else.
const KNOWN_TO_0_3_10: &str = "name travel_x travel_y hold_motors original_g54 original_idle_delay pen pen.mechanism
    pen.z_up pen.z_down pen.z_feed pen.z_limit pen.s_up pen.s_down pen.s_max pen.delay_up pen.delay_down pen.calibrated
    axes axes.corner axes.x_dir axes.y_dir axes.calibrated motion motion.draw_feed motion.travel_feed motion.max_feed
    motion.max_accel motion.simplify motion.join link link.port link.baudrate link.rx_budget";

/// A folder of its own for every test, taken away at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vecscribe-profile-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn path(&self) -> PathBuf {
        self.0.join("profile.json")
    }

    fn store(&self) -> ProfileStore {
        ProfileStore::new(self.path())
    }

    fn file(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.path()).expect("a file")).expect("JSON")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
        let _ = fs::remove_dir(&self.0);
    }
}

fn fields(value: &Value, parent: &str, into: &mut BTreeSet<String>) {
    for (name, value) in value.as_object().into_iter().flatten() {
        into.insert(format!("{parent}{name}"));
        fields(value, &format!("{parent}{name}."), into);
    }
}

fn is_known_to_0_3_10(file: &Value) -> bool {
    let known: BTreeSet<String> = KNOWN_TO_0_3_10.split_whitespace().map(str::to_owned).collect();
    let mut found = BTreeSet::new();
    fields(file, "", &mut found);
    found.is_subset(&known)
}

#[test]
fn a_profile_comes_back_as_it_was_saved() {
    let folder = Folder::new();
    let store = folder.store();
    let patch = json!({"pen": {"z_down": 3.5, "calibrated": true}, "axes": {"corner": "bottom-left", "y_dir": "up"},
                       "link": {"port": "socket://10.0.0.1:7000"}, "name": "Плоттер"});
    store.update(&patch).expect("a profile");
    let again = folder.store().get().expect("a profile");
    assert_eq!(again, store.get().expect("a profile"));
    assert_eq!((again.pen.z_down, again.axes.corner, again.name.as_str()), (3.5, Corner::BottomLeft, "Плоттер"));
    assert_eq!(again.motion, Motion::default());
    assert!(fs::read_to_string(folder.path()).expect("a file").contains("Плоттер"));
}

#[test]
fn wrong_values_are_refused_and_the_old_ones_stay() {
    let folder = Folder::new();
    let store = folder.store();
    let before = store.get().expect("the default");
    for patch in [
        json!({"pen": {"z_down": 11}}),
        json!({"pen": {"z_down": -10.1}}),
        json!({"pen": {"s_down": 26}}),
        json!({"pen": {"s_up": -1}}),
        json!({"pen": {"z_up": 2.0, "z_down": 2.0}}),
        json!({"pen": {"mechanism": "spindle", "s_up": 25}}),
        json!({"pen": {"z_down": "deep"}}),
        json!({"pen": {"z_down": "nan"}}),
        json!({"pen": {"z_down": null}}),
        json!({"pen": {"z_feed": 0}}),
        json!({"pen": {"z_limit": 51}}),
        json!({"pen": {"delay_up": 5.1}}),
        json!({"pen": {"delay_down": -0.1}}),
        json!({"pen": {"s_max": 1001}}),
        json!({"pen": {"calibrated": 1}}),
        json!({"pen": 3}),
        json!({"pen": {"tilt": 1}}),
        json!({"axes": {"x_dir": "up", "y_dir": "down"}}),
        json!({"axes": {"corner": "middle"}}),
        json!({"motion": {"draw_feed": 6000}}),
        json!({"motion": {"travel_feed": 0}}),
        json!({"motion": {"max_feed": 20001}}),
        json!({"motion": {"max_accel": 0}}),
        json!({"motion": {"simplify": 1.1}}),
        json!({"motion": {"join": -0.1}}),
        json!({"link": {"baudrate": 0}}),
        json!({"link": {"rx_budget": 31}}),
        json!({"link": {"rx_budget": 65537}}),
        json!({"travel_x": 0}),
        json!({"travel_y": 2000.5}),
        json!({"travel_y": "inf"}),
        json!({"go_home": "yes"}),
        json!({"nonsense": 1}),
        json!([]),
        json!(null),
    ] {
        let found = store.update(&patch);
        assert!(matches!(found, Err(StoreError::Profile(_))), "{patch}: {found:?}");
    }
    assert_eq!(store.get().expect("the default"), before);
    assert!(!folder.path().exists());
}

#[test]
fn values_on_the_edge_are_accepted() {
    for patch in [
        json!({"pen": {"z_down": 10, "z_up": -10}}),
        json!({"pen": {"z_limit": 50, "z_down": 50}}),
        json!({"pen": {"delay_up": 5, "delay_down": 0}}),
        json!({"pen": {"s_max": 1000, "s_down": 1000}}),
        json!({"pen": {"z_feed": 8000}}),
        json!({"motion": {"max_feed": 20000, "draw_feed": 20000, "travel_feed": 20000}}),
        json!({"motion": {"simplify": 0, "join": 1}}),
        json!({"link": {"rx_budget": 32}}),
        json!({"travel_x": 2000}),
        json!({"pen": {"z_down": "3.5", "s_down": 20.9}}),
    ] {
        assert!(MachineProfile::default().patched(&patch).is_ok(), "{patch}");
    }
}

#[test]
fn version_0_3_10_can_read_the_file_until_something_new_is_chosen() {
    let folder = Folder::new();
    let store = folder.store();
    let patch = json!({"link": {"port": "COM3"}, "pen": {"z_up": 1.0, "z_down": 3.0, "calibrated": true},
                       "axes": {"calibrated": true}, "hold_motors": true, "original_idle_delay": 25,
                       "original_g54": [0, 0, 0]});
    store.update(&patch).expect("a profile");
    assert!(is_known_to_0_3_10(&folder.file()));
    store.update(&json!({"go_home": false})).expect("a profile");
    assert_eq!(folder.file()["go_home"], json!(false));
    assert!(!folder.store().get().expect("a profile").go_home);
    store.update(&json!({"go_home": true})).expect("a profile");
    assert!(is_known_to_0_3_10(&folder.file()));
    assert!(folder.store().get().expect("a profile").go_home);
    assert_eq!(store.get().expect("a profile").to_json()["go_home"], json!(true));
}

#[test]
fn settings_of_a_newer_version_are_read_and_kept() {
    let folder = Folder::new();
    let mut newer = MachineProfile::default().to_json();
    newer["travel_x"] = json!(143.0);
    newer["later"] = json!({"a": [1, 2]});
    newer["window"] = json!(null);
    newer["pen"]["z_up"] = json!(1.5);
    newer["pen"]["tilt"] = json!(30);
    newer["axes"]["skew"] = json!(0.1);
    fs::write(folder.path(), newer.to_string()).expect("a file");
    let store = folder.store();
    assert_eq!(store.get().expect("a profile").travel_x, 143.0);
    store.update(&json!({"travel_y": 188.0, "pen": {"z_up": 1.0}})).expect("a profile");
    let after = folder.file();
    assert_eq!((&after["travel_y"], &after["pen"]["z_up"]), (&json!(188.0), &json!(1.0)));
    assert_eq!((&after["pen"]["tilt"], &after["axes"]["skew"]), (&json!(30), &json!(0.1)));
    assert_eq!(after["travel_x"], json!(143.0));
    assert!(after["later"] == json!({"a": [1, 2]}) && after.get("window") == Some(&Value::Null));
    let again = folder.store();
    again.update(&json!({"travel_x": 144.0})).expect("a profile");
    assert!(folder.file()["later"] == json!({"a": [1, 2]}) && folder.file()["pen"]["tilt"] == json!(30));
    assert!(again.get().expect("a profile").to_json().get("later").is_none());
}

#[test]
fn an_unknown_setting_is_still_refused_from_the_window() {
    let folder = Folder::new();
    for patch in [json!({"later": 1}), json!({"pen": {"tilt": 1}})] {
        let found = folder.store().update(&patch).expect_err("unknown");
        assert!(found.to_string().starts_with("unknown profile fields: "), "{found}");
    }
}

#[test]
fn a_broken_file_is_told_and_left_alone() {
    for broken in
        ["[]", "3", "\"x\"", "{\"pen\": 3}", "{\"travel_x\": \"wide\"}", "{\"pen\": {\"mechanism\": \"rocket\"}}", "{", ""]
    {
        let folder = Folder::new();
        fs::write(folder.path(), broken).expect("a file");
        let store = folder.store();
        assert!(store.get().is_err(), "{broken}");
        assert!(store.update(&json!({"travel_x": 100})).is_err(), "{broken}");
        assert_eq!(fs::read_to_string(folder.path()).expect("a file"), broken);
    }
}
