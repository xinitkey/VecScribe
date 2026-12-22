use super::*;

/// An empty home and a folder for what is written, both gone at the end of the test.
struct Place {
    home: PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("vecscribe-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        Self { home }
    }

    fn run(&self, args: &[&str]) -> i32 {
        run_at(&self.home, &args.iter().map(|&a| a.to_owned()).collect::<Vec<_>>())
    }

    fn out(&self) -> String {
        self.home.join("out").to_string_lossy().into_owned()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

#[test]
fn times_and_numbers_are_printed_as_python_prints_them() {
    assert_eq!([clock(0.0), clock(59.9), clock(61.0), clock(3725.0)], ["0:00", "0:59", "1:01", "1:02:05"]);
    let g = |v: f64| python_g(v);
    assert_eq!(
        [g(10.0), g(0.5), g(250.0), g(1e6), g(0.0001), g(0.00001), g(123_456_789.0), g(2.718_281_9), g(-2.5), g(0.0)],
        ["10", "0.5", "250", "1e+06", "0.0001", "1e-05", "1.23457e+08", "2.71828", "-2.5", "0"]
    );
    assert_eq!(python_list(&[0.0, 1.5, -3.0]), "[0.0, 1.5, -3.0]");
}

#[test]
fn values_are_json_when_they_are_json() {
    let got = pairs(&["a=5", " b = waves ", "c=true", "d=[1, 2]", "e=x=y"]).expect("pairs");
    assert_eq!(Value::Object(got), serde_json::json!({"a": 5, "b": "waves", "c": true, "d": [1, 2], "e": "x=y"}));
    assert!(matches!(pairs(&["nothing"]), Err(Failure::Plain(m)) if m == "expected NAME=VALUE, got \"nothing\""));
}

#[test]
fn options_are_read_with_their_values_in_either_way() {
    let args: Vec<String> =
        ["a.md", "--set", "x_height=2", "--set=line_step=5", "--dry-run", "--out=o"].iter().map(|&a| a.to_owned()).collect();
    let given = parse(&args, &["dry-run"], &["set", "out"], 1, "").expect("read").expect("not --help");
    assert_eq!(given.positional, ["a.md"]);
    assert_eq!(given.many("set"), ["x_height=2", "line_step=5"]);
    assert_eq!(given.one("out"), Some("o"));
    assert!(given.has("dry-run") && !given.has("trace"));
    let wrong = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(|&a| a.to_owned()).collect();
        matches!(parse(&args, &["dry-run"], &["set"], 1, ""), Err(Failure::Usage(_)))
    };
    assert!(wrong(&["--nope"]) && wrong(&["--set"]) && wrong(&["a", "b"]) && wrong(&["--dry-run=1"]));
}

#[test]
fn a_dry_run_saves_the_program_and_a_picture_of_every_sheet() {
    let place = Place::new("dry");
    let out = place.out();
    assert_eq!(place.run(&["write", "--text", "# Опыт\\nТекст конспекта.", "--dry-run", "--out", &out]), 0);
    let code = std::fs::read_to_string(Path::new(&out).join("note-1.gcode")).expect("the program");
    assert!(code.contains("G1") && code.lines().count() > 50, "{code}");
    let png = std::fs::read(Path::new(&out).join("note-1.png")).expect("the picture");
    assert_eq!(&png[1..4], b"PNG");
    // a file is named after itself, and a sheet that is not there is refused
    let file = place.home.join("lecture.md");
    std::fs::write(&file, "Строка").expect("a file");
    let file = file.to_string_lossy().into_owned();
    assert_eq!(place.run(&["write", &file, "--dry-run", "--out", &out, "--only", "1"]), 0);
    assert!(Path::new(&out).join("lecture-1.png").is_file());
    assert_eq!(place.run(&["write", &file, "--dry-run", "--out", &out, "--only", "2"]), 1);
    assert_eq!(place.run(&["write", &file, "--text", "x"]), 2);
    assert_eq!(place.run(&["write", "--text", "x", "--sheet", "napkin"]), 2);
}

#[test]
fn the_profile_is_changed_by_its_paths() {
    let place = Place::new("profile");
    assert_eq!(place.run(&["profile", "--set", "pen.z_down=3.5", "--set", "link.port=COM7"]), 0);
    let profile = ProfileStore::new(place.home.join("profile.json")).get().expect("a profile");
    assert_eq!((profile.pen.z_down, profile.link.port.as_str()), (3.5, "COM7"));
    assert_eq!(place.run(&["profile", "--set", "pen"]), 1);
}

#[test]
fn fonts_are_listed_and_the_plotter_is_asked() {
    let place = Place::new("fonts");
    assert_eq!(place.run(&["fonts"]), 0);
    assert_eq!(place.run(&["fonts", "--add", "/nowhere/font.ttf"]), 1);
    assert_eq!(place.run(&["query", "--port", "demo"]), 0);
    assert_eq!(place.run(&["query"]), 1, "no port was ever used");
    assert_eq!([place.run(&["--version"]), place.run(&["draw"]), place.run(&[])], [0, 2, 2]);
}

#[test]
fn a_sheet_is_written_on_the_simulated_plotter() {
    let place = Place::new("draw");
    let plotter = Plotter::new(Arc::new(ProfileStore::new(place.home.join("profile.json"))));
    connect(&plotter, Some("demo"), true).expect("connected");
    plotter.command(Command::Zero).expect("zero");
    let strokes: Vec<Stroke> = (0..5)
        .map(|i| {
            let y = 20.0 + f64::from(i) * 5.0;
            vec![vecscribe_geometry::Point::new(20.0, y), vecscribe_geometry::Point::new(60.0, y)]
        })
        .collect();
    let nobody = Interrupts(Arc::new(AtomicUsize::new(0)));
    assert!(draw_one(&plotter, &strokes, (148.0, 210.0), "sheet 1", &nobody).expect("drawn"));
    assert_eq!(plotter.status().job.state, "done");
    plotter.close(Duration::from_secs(2));
}

/// Dragging changes the position of the ink itself, even after a note is saved
/// and opened outside the editor. Plotter travel back to zero is not ink.
#[test]
fn moving_a_picture_translates_its_exported_strokes_without_resizing_it() {
    let place = Place::new("move-picture");
    let pictures = place.home.join("pictures");
    std::fs::create_dir(&pictures).expect("pictures");
    let svg = r#"<svg width="40mm" height="20mm" viewBox="0 0 40 20" xmlns="http://www.w3.org/2000/svg">
        <path fill="none" stroke="black" d="M0 0 L40 0 40 20 0 20 Z M0 0 L40 20"/>
    </svg>"#;
    std::fs::write(pictures.join("box.svg"), svg).expect("saved picture");
    let spec = SheetSpec::named("notebook", &Map::new()).expect("notebook");
    let profile = ProfileStore::new(place.home.join("profile.json")).get().expect("profile");
    let exported = |x, y| {
        let note = format!("![](box.svg){{width=40 x={x} y={y} sheet=1}}");
        assert_eq!(place.run(&["write", "--text", &note, "--sheet", "notebook", "--dry-run", "--out", &place.out()]), 0);
        let code = std::fs::read_to_string(place.home.join("out/note-1.gcode")).expect("export");
        let ink = program_to_sheet(&code, spec.width, spec.height, &profile).expect("safe strokes");
        ink.into_iter().flat_map(|stroke| stroke.points).collect::<Vec<_>>()
    };
    let before = exported(25, 35);
    let after = exported(68, 114);
    assert!(before.len() >= 5);
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(after) {
        assert!((b.x - a.x - 43.0).abs() < 0.01 && (b.y - a.y - 79.0).abs() < 0.01, "{a:?} -> {b:?}");
    }
}

#[test]
fn a_failed_picture_does_not_leave_a_new_program() {
    let place = Place::new("paired-export");
    let out = place.out();
    let code = Path::new(&out).join("note-1.gcode");
    let picture = Path::new(&out).join("note-1.png");
    std::fs::create_dir_all(&picture).expect("blocked picture");
    let export = || place.run(&["write", "--text", "A", "--dry-run", "--out", &out]);
    assert_eq!(export(), 1);
    assert!(!code.exists());
    std::fs::write(&code, "previous program").expect("previous program");
    assert_eq!(export(), 1);
    assert_eq!(std::fs::read_to_string(&code).unwrap(), "previous program");
    std::fs::remove_dir(&picture).expect("unblocked");
    std::fs::write(&picture, "previous picture").expect("previous picture");
    assert_eq!(export(), 0);
    assert!(std::fs::read_to_string(&code).unwrap().contains("G1"));
    assert!(std::fs::read(&picture).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(std::fs::read_dir(out).unwrap().count(), 2);
}
