//! DXF drawings: `_read_dxf` of VecScribe for Python on the sheet of lines.

use serde_json::{Map, Value};
use vecscribe_dxf::frontend::{Backend, Error, Frontend};
use vecscribe_dxf::{doc, loader};
use vecscribe_geometry::Point;
use vecscribe_pictures::DrawError;
use vecscribe_pictures::lettering::Sheet;

/// Millimetres of a unit of `$INSUNITS`.
fn unit(code: i64) -> f64 {
    match code {
        1 => 25.4,
        2 => 304.8,
        5 => 10.0,
        6 => 1000.0,
        14 => 100.0,
        _ => 1.0,
    }
}

/// The sheet as the frontend of ezdxf sees it.
struct Collector<'a>(&'a mut Sheet);

impl Backend for Collector<'_> {
    fn add(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>) -> Result<(), Error> {
        self.0.add(points, weight, dashes).map_err(Error::Sheet)
    }

    fn fill(&mut self, loops: Vec<Vec<Point>>) -> Result<(), Error> {
        self.0.fill(loops, 0.0).map_err(Error::Sheet)
    }

    fn text_width(&mut self, text: &str) -> f64 {
        self.0.text_width(text)
    }

    fn cap(&self) -> f64 {
        self.0.cap()
    }

    fn text(&mut self, text: &str, place: &dyn Fn(f64, f64) -> Point) -> Result<(), Error> {
        self.0.text(text, place, 0.0).map_err(Error::Sheet)
    }
}

fn unreadable(message: String, why: String) -> DrawError {
    DrawError::new("drawing_unreadable", Map::from_iter([("why".to_owned(), Value::from(why))]), message)
}

/// Puts the lines of a DXF file on the sheet, in millimetres.
pub(crate) fn read(data: &[u8], sheet: &mut Sheet) -> Result<(), DrawError> {
    let doc =
        loader::load(data).and_then(doc::load).map_err(|e| unreadable(format!("cannot read the DXF: {e}"), e.to_string()))?;
    let k = unit(doc.units());
    Frontend::new(&doc, &mut Collector(sheet), k).draw().map_err(|e| match e {
        Error::Sheet(refused) => refused,
        Error::Draw(kind, why) => unreadable(format!("cannot draw the DXF: {kind}: {why}"), why),
    })
}
