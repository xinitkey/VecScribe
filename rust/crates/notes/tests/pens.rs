//! From what a stroke belongs to, to the pen that writes it.

use serde_json::Map;
use vecscribe_drawings::DrawingOptions;
use vecscribe_fonts::{FontLibrary, TECHNICAL_FONT};
use vecscribe_layout::{Part, Pens};
use vecscribe_machine::profile::MachineProfile;
use vecscribe_notes::{NoteOptions, note_from_drawing, note_from_text, pens_of};
use vecscribe_text::Format;

fn options() -> NoteOptions {
    let library = FontLibrary::new("no such folder");
    let fonts = library.chain(None).expect("the fonts of the program");
    let technical = library.chain(Some(TECHNICAL_FONT)).expect("the technical font");
    NoteOptions::build("notebook", &Map::new(), &Map::new(), fonts, &MachineProfile::default(), technical).expect("options")
}

#[test]
fn a_part_is_written_with_the_pen_that_was_chosen_for_it() {
    let note = note_from_text("# Опыт\n\nТекст и $x^2$.", Format::Markdown, &options(), &|_| None).expect("a note");
    let mut pens = Pens::default();
    assert!(pens_of(&note.parts[0], &pens).list().is_empty(), "as if there were no pens at all");
    assert!(pens.give(Part::Heading, 2) && pens.give(Part::Formula, 4));
    pens.looks[1].name = "blue".to_owned();
    let of = pens_of(&note.parts[0], &pens);
    for (n, part) in note.parts[0].iter().enumerate() {
        let want = match part {
            Part::Heading => 2,
            Part::Formula => 4,
            _ => 1,
        };
        assert_eq!(of.of(n), want);
    }
    assert_eq!((of.order(&note.sheets[0], None), of.name(2)), (vec![1, 2, 4], "blue"));
}

#[test]
fn a_drawing_on_a_sheet_of_its_own_is_a_picture() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="40mm"><path d="M0 0L30 0M0 9L30 9"/></svg>"#;
    let drawing = DrawingOptions::build(&Map::new()).expect("options");
    let note = note_from_drawing(svg, "x.svg", &drawing, &options(), 1).expect("a note");
    assert!(!note.sheets[0].is_empty());
    assert_eq!(note.parts, [vec![Part::Picture; note.sheets[0].len()]]);
}
