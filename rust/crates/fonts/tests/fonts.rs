//! Font files, the library, and the shapes of letters.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;
use vecscribe_fonts::{
    DEFAULT_FONT, EXTENSION, FontError, FontLibrary, FontOrigin, GlyphShape, LOOSE_KERN, MAX_KERN, RUSSIAN, StrokeFont,
    TECHNICAL_FONT, Typeface, kern, subscript, superscript, written_out,
};
use vecscribe_geometry::{Point, Stroke};

const SIGNS: &str = "ζηικνξυχψΓΘΛΞΠΦΨΥΔΣΩ∏∐∮∬∭⋃⋂⨁⨂∑∫∇∂∝∼≡≅≪≫⊂⊃⊆⊇∪∩∉∋∄∧∨¬⇔⇐↦⇄∓⊕⊗∘∴∵⋯⋮⋱ℏℓℝℕℤℚℂ⟨⟩⌊⌋⌈⌉′″‴℃·°\
                     ΑΒΕΖΗΙΚΜΝΟΡΤΧοςϑϱϰ∣∖⟹⟸⟺⟵⇌△≃⋆〈〉‒";

/// A folder of its own for every test, taken away at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vecscribe-fonts-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn put(&self, id: &str, text: &str) {
        fs::write(self.0.join(format!("{id}{EXTENSION}")), text).expect("a file");
    }

    fn library(&self) -> FontLibrary {
        FontLibrary::new(&self.0)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let _ = fs::remove_file(entry.path());
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn library() -> FontLibrary {
    FontLibrary::new("no such folder")
}

fn stroke(points: &[(f64, f64)]) -> Stroke {
    points.iter().map(|&p| p.into()).collect()
}

fn font(glyphs: &[(&str, Vec<Stroke>)]) -> StrokeFont {
    let glyphs = glyphs.iter().map(|(ch, s)| ((*ch).to_owned(), s.clone())).collect();
    StrokeFont { name: "F".into(), glyphs, units: 500, license: "L".into(), source: "S".into(), ..StrokeFont::default() }
}

#[test]
fn a_font_comes_back_as_it_was_written() {
    let f =
        font(&[("a", vec![stroke(&[(0.0, 0.0), (10.0, -20.0)]), stroke(&[(5.0, 5.0)])]), ("\"", vec![stroke(&[(1.0, 2.0)])])]);
    assert_eq!(StrokeFont::from_text(&f.to_text(), "f").expect("a font"), f);
    let half = font(&[("б", vec![stroke(&[(0.5, 1.5), (2.5, -0.5)])])]);
    assert_eq!(
        half.to_text(),
        "{\"format\":\"strokefont\",\"version\":1,\"name\":\"F\",\"license\":\"L\",\"source\":\"S\",\"units\":500,\
         \"glyphs\":{\"б\":[[0,2,2,0]]}}\n"
    );
}

#[test]
fn damaged_files_are_refused() {
    let head = "{\"format\":\"strokefont\",\"version\":1,\"name\":\"x\",\"units\":1,\"glyphs\":";
    for text in [
        String::new(),
        "[]".into(),
        "{}".into(),
        "{\"format\": \"other\"}".into(),
        "{\"format\":\"strokefont\",\"version\":2,\"name\":\"x\",\"units\":1,\"glyphs\":{}}".into(),
        "{\"format\":\"strokefont\",\"version\":1,\"units\":1,\"glyphs\":{}}".into(),
        "{\"format\":\"strokefont\",\"version\":1,\"name\":\"x\",\"glyphs\":{}}".into(),
        format!("{head}[]}}"),
        format!("{head}{{\"a\":[[1]]}}}}"),
        format!("{head}{{\"a\":[[]]}}}}"),
        format!("{head}{{\"a\":[[1,\"x\"]]}}}}"),
        format!("{head}{{\"a\":3}}}}"),
    ] {
        let found = StrokeFont::from_text(&text, "f.strokefont");
        assert!(
            matches!(&found, Err(e) if e.code() == "FontError" && e.to_string().contains("f.strokefont")),
            "{text}: {found:?}"
        );
    }
}

#[test]
fn bundled_fonts_are_free_and_write_russian() {
    let fonts = library().list();
    assert_eq!(fonts.len(), 10);
    for f in &fonts {
        assert!(f.russian && f.origin == FontOrigin::Bundled && f.glyphs > 100, "{f:?}");
        let letters = library().get(&f.id).expect("a font");
        assert!(RUSSIAN.chars().chain("0123456789.,:;!?-".chars()).all(|ch| letters.has(ch)), "{}", f.id);
        if f.id == TECHNICAL_FONT {
            assert_eq!(f.license, "MIT");
            continue;
        }
        assert_eq!(f.license, "SIL Open Font License 1.1");
        assert!(f.source.starts_with("https://"));
        let text = fs::read_to_string(format!("{}/data/{}.OFL.txt", env!("CARGO_MANIFEST_DIR"), f.id)).expect("its licence");
        assert!(text.contains("SIL Open Font License"));
    }
}

#[test]
fn the_chain_begins_with_the_chosen_font() {
    let names = |chosen| -> Vec<String> { library().chain(chosen).expect("fonts").iter().map(|f| f.name.clone()).collect() };
    let name = |id: &str| library().get(id).expect("a font").name.clone();
    assert_eq!(names(None)[0], name(DEFAULT_FONT));
    assert_eq!(names(Some("neucha"))[..2], [name("neucha"), name(DEFAULT_FONT)]);
    assert_eq!(names(None).len(), 9);
    assert!(!names(Some("neucha")).contains(&name(TECHNICAL_FONT)));
    assert_eq!(names(Some(TECHNICAL_FONT))[0], name(TECHNICAL_FONT));
    assert!(matches!(library().chain(Some("nothing")), Err(FontError::NoSuchFont(_))));
}

#[test]
fn fonts_of_the_user_are_listed_read_anew_and_removed() {
    let folder = Folder::new();
    let lib = folder.library();
    let mine = font(&[("a", vec![stroke(&[(0.0, 0.0), (1.0, 1.0)])])]);
    folder.put("my-sticks", &mine.to_text());
    folder.put("шрифт_1", &StrokeFont { name: "Мой".into(), ..mine.clone() }.to_text());
    folder.put("broken", "{\"format\": \"nope\"}");
    let users: Vec<(String, String)> =
        lib.list().into_iter().filter(|f| f.origin == FontOrigin::User).map(|f| (f.id, f.name)).collect();
    assert_eq!(users, [("my-sticks".into(), "F".into()), ("шрифт_1".into(), "Мой".into())]);
    assert_eq!(lib.list().len(), 12);
    folder.put("my-sticks", &StrokeFont { name: "Again".into(), ..mine.clone() }.to_text());
    assert_eq!(lib.chain(Some("my-sticks")).expect("fonts")[0].name, "Again");
    folder.put("caveat", &StrokeFont { name: "Instead".into(), ..mine }.to_text());
    assert_eq!(lib.get("caveat").expect("a font").name, "Instead");
    lib.remove("caveat").expect("a font of the user");
    lib.remove("my-sticks").expect("a font of the user");
    assert!(lib.get("caveat").expect("a font").name.starts_with("Caveat"));
    assert!(matches!(lib.get("my-sticks"), Err(FontError::NoSuchFont(_))));
}

#[test]
fn the_library_is_confined_to_its_folder() {
    let lib = library();
    for name in ["../secret", "a/b", "a\\b", "", ".", "..", "a.b", "a b", "a\0", &"x".repeat(200)] {
        assert!(matches!(lib.get(name), Err(FontError::BadName(_))), "{name:?}");
        assert!(matches!(lib.remove(name), Err(FontError::BadName(_))), "{name:?}");
    }
    assert!(matches!(lib.remove("caveat"), Err(FontError::Bundled)));
    assert!(matches!(lib.remove("nothing"), Err(FontError::NoSuchFont(_))));
}

#[test]
fn every_sign_has_a_sane_glyph() {
    for id in ["caveat", "neucha", "pangolin", "shantell", "technical"] {
        let mut face = Typeface::new(library().chain(Some(id)).expect("fonts")).expect("a typeface");
        let missing: String = SIGNS.chars().filter(|&ch| face.glyph(ch).is_none()).collect();
        assert_eq!(missing, "", "{id}");
        assert!(face.missing().is_empty());
    }
    let mut face = Typeface::new([library().get(TECHNICAL_FONT).expect("a font")]).expect("a typeface");
    for ch in SIGNS.chars() {
        let shape = face.glyph(ch).unwrap_or_else(|| panic!("{ch}"));
        assert!(shape.width > 0.0, "{ch}");
        for p in shape.strokes.iter().inspect(|s| assert!(s.len() >= 2, "{ch}")).flatten() {
            assert!((-2.4..=0.8).contains(&p.y) && (-0.01..=3.0).contains(&p.x), "{ch} {p:?}");
        }
    }
}

#[test]
fn what_cannot_be_drawn_is_noted() {
    let mut face = Typeface::new([library().get(DEFAULT_FONT).expect("a font")]).expect("a typeface");
    assert!(face.glyph('語').is_none() && face.glyph(' ').is_none() && face.glyph('語').is_none());
    assert_eq!(face.missing().iter().collect::<String>(), " 語");
    let plain = face.glyph('е').expect("a letter");
    assert_eq!(plain.strokes.iter().flatten().map(|p| p.x).fold(f64::INFINITY, f64::min), 0.0);
}

#[test]
fn fonts_without_small_letters_are_refused() {
    let dot = || vec![stroke(&[(0.0, 0.0), (0.0, -10.0)])];
    let refused = |f: StrokeFont| Typeface::new([Arc::new(f)]).expect_err("refused");
    assert!(matches!(refused(font(&[("a", dot()), ("c", dot())])), FontError::NoSmallLetters));
    let flat = || vec![stroke(&[(0.0, 0.0), (5.0, 0.0)])];
    assert!(matches!(refused(font(&[("a", flat()), ("c", flat()), ("e", flat())])), FontError::Unmeasurable));
    assert!(matches!(Typeface::new([]), Err(FontError::NoFonts)));
    assert!(Typeface::new([Arc::new(font(&[("a", dot()), ("c", dot()), ("e", dot())]))]).is_ok());
}

#[test]
fn kerning_moves_letters_together_and_never_too_far() {
    let mut face = Typeface::new([library().get(DEFAULT_FONT).expect("a font")]).expect("a typeface");
    let letters: Vec<Arc<GlyphShape>> = RUSSIAN.chars().filter_map(|ch| face.glyph(ch)).collect();
    for a in &letters {
        for b in &letters {
            assert!((0.0..=MAX_KERN).contains(&kern(a, b)));
        }
    }
    let room = GlyphShape::room(1.5);
    assert_eq!((kern(&room, &letters[0]), kern(&letters[0], &room)), (LOOSE_KERN, LOOSE_KERN));
}

#[test]
fn some_characters_are_written_as_others() {
    assert_eq!(written_out('…'), Some("..."));
    assert_eq!(written_out('\u{ad}'), Some(""));
    assert_eq!(written_out('a'), None);
    assert_eq!((superscript('²'), superscript('2'), subscript('₊')), (Some('2'), None, Some('+')));
}

/// The shapes of the Python version, four figures of every coordinate.
#[test]
fn letters_are_those_of_the_golden_file() {
    let golden = env::var("VECSCRIBE_GOLDEN").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into());
    let text = fs::read_to_string(format!("{golden}/expected/parts/typefaces.json")).expect("the golden file");
    let data: Value = serde_json::from_str(&text).expect("JSON");
    let asked = data["case"]["text"].as_str().expect("a text");
    let round = |v: f64| format!("{v:.4}").parse::<f64>().expect("a number");
    let answers = data["answer"].as_object().expect("an object");
    assert_eq!(answers.len(), 10);
    for (id, want) in answers {
        let mut face = Typeface::new(library().chain(Some(id)).expect("fonts")).expect("a typeface");
        let got: Vec<Option<Vec<Vec<f64>>>> = asked
            .chars()
            .map(|ch| {
                let flat = |s: &Stroke| s.iter().flat_map(|p: &Point| [round(p.x), round(p.y)]).collect();
                face.glyph(ch).map(|shape| shape.strokes.iter().map(flat).collect())
            })
            .collect();
        let number = |v: &Value| v.as_f64().expect("a number");
        let list = |v: &Value| v.as_array().expect("a list").clone();
        let want: Vec<Option<Vec<Vec<f64>>>> = list(want)
            .iter()
            .map(|g| (!g.is_null()).then(|| list(g).iter().map(|s| list(s).iter().map(number).collect()).collect()))
            .collect();
        assert_eq!(got, want, "{id}");
    }
}

#[test]
fn a_ttf_of_the_user_is_traced_into_the_folder_and_removed_again() {
    let Ok(data) = fs::read("/System/Library/Fonts/Supplemental/Arial.ttf") else { return };
    let folder = Folder::new();
    let lib = folder.library();
    let info = lib.add_ttf(&data, "My Font (Bold) v2.ttf", "", "абвгде").expect("traced");
    assert_eq!((info.id.as_str(), info.glyphs, info.origin), ("my-font-bold-v2", 6, FontOrigin::User));
    assert_eq!(info.name, "Arial");
    let named = lib.add_ttf(&data, "caveat.ttf", " Моя ", "aceЖ").expect("traced");
    assert_eq!((named.id.as_str(), named.name.as_str()), ("caveat-mine", "Моя"), "a bundled name is not taken");
    let listed: Vec<String> = lib.list().into_iter().filter(|f| f.origin == FontOrigin::User).map(|f| f.id).collect();
    assert_eq!(listed, ["caveat-mine", "my-font-bold-v2"]);
    let mut face = Typeface::new(lib.chain(Some("caveat-mine")).expect("fonts")).expect("its small letters are measured");
    assert!(face.glyph('Ж').is_some());
    lib.remove("my-font-bold-v2").expect("removed");
    assert!(matches!(lib.get("my-font-bold-v2"), Err(FontError::NoSuchFont(_))));
    assert!(matches!(lib.add_ttf(b"nothing", "x.ttf", "", ""), Err(FontError::NotATtf(_))));
    assert!(matches!(lib.add_ttf(&data, "x.ttf", "", "語"), Err(FontError::NoGlyphs)));
}
