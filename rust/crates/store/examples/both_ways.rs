//! Reads what the Python version left in a folder and writes its own beside it, for tools/both_ways.py.
//!
//!     both_ways FOLDER read | write

use std::env;
use std::path::Path;

use serde_json::{Value, json};
use vecscribe_geometry::Point;
use vecscribe_store::notes::{Format, NoteStore, Place, Save};
use vecscribe_store::{Keep, Preferences, SheetPlan, Unfinished};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    let folder = Path::new(&args[1]);
    let notes = NoteStore::new(folder.join("notes"));
    if args[2] == "write" {
        let made = notes.save(
            None,
            "# Из Rust\n\n![](r.png)",
            Format::Markdown,
            Save { title: Some("Мой".into()), ..Save::default() },
        )?;
        notes.save(Some(&made.id), "второй текст", Format::Plain, Save { snapshot: true, ..Save::default() })?;
        let gone = notes.save(None, "в корзину", Format::Markdown, Save::default())?;
        notes.remove(&gone.id)?;
        Preferences::new(folder).update(json!({"font": "neucha", "числа": [1, 2.5]}).as_object().cloned().unwrap_or_default())?;
        Preferences::draft(folder)
            .update(json!({"text": "черновик", "format": "plain"}).as_object().cloned().unwrap_or_default())?;
        let strokes = vec![vec![Point::new(1.23456, 2.0), Point::new(3.0, 4.0)], vec![Point::new(5.0, 6.0)]];
        Unfinished::new(folder).begin(SheetPlan { strokes, width: 148.0, height: 210.0, label: "Rust".into() }, 1, Keep::OnDisk);
        return Ok(());
    }
    let list = |place| -> Vec<Value> {
        notes
            .list(place)
            .into_iter()
            .map(|n| json!([n.id, n.title, n.custom, n.size, n.rev, n.format.name(), n.versions]))
            .collect()
    };
    let mut full = Vec::new();
    for n in notes.list(Place::Notes) {
        let versions: Vec<Value> =
            notes.versions(&n.id)?.into_iter().map(|v| json!([v.n, v.at, v.size, v.start, v.format.name()])).collect();
        full.push(json!([n.id, notes.get(&n.id)?.text, versions]));
    }
    let unfinished = Unfinished::new(folder).found().map(|(plan, drawn)| {
        let strokes: Vec<Vec<f64>> = plan.strokes.iter().map(|s| s.iter().flat_map(|p| [p.x, p.y]).collect()).collect();
        json!([plan.label, plan.width, plan.height, strokes, drawn])
    });
    let found = json!({"notes": list(Place::Notes), "trash": list(Place::Trash), "full": full, "pictures": notes.pictures(),
        "preferences": Preferences::new(folder).get(), "draft": Preferences::draft(folder).get(), "unfinished": unfinished});
    println!("{found}");
    Ok(())
}
