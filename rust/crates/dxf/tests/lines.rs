//! Every call VecScribe for Python makes on its sheet while it reads the golden DXF files, number for number.
//!
//! `VECSCRIBE_DXF_LINES` names the folder of the recordings (made by `record_dxf.py`) and `VECSCRIBE_DXF_INPUTS`
//! the folder of the files; `VECSCRIBE_DXF_ONLY` may name the files to compare, separated by commas.

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde_json::Value;
use vecscribe_dxf::frontend::{Backend, Error, Frontend};
use vecscribe_geometry::Point;
use vecscribe_pictures::lettering::Sheet;

/// A number as its bits; the sign of a NaN says nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Num(u64);

impl Num {
    fn new(x: f64) -> Self {
        Self(if x.is_nan() { f64::NAN } else { x }.to_bits())
    }

    fn of(p: Point) -> [Self; 2] {
        [Self::new(p.x), Self::new(p.y)]
    }

    fn value(self) -> Value {
        Value::String(format!("{}", self.0))
    }
}

/// The `repr` of a float, as the recorder writes it.
impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(d)?;
        text.parse::<f64>().map(Self::new).map_err(|_| de::Error::custom(format!("not a number: {text}")))
    }
}

/// A call on the sheet, its numbers as bits: a few bytes a point, where a `Value` takes hundreds, and a file may give
/// millions of points.
#[derive(PartialEq)]
enum Op {
    Add { points: Vec<[Num; 2]>, weight: Num, dashes: Vec<Num> },
    Fill { loops: Vec<Vec<[Num; 2]>>, weight: Num, lines: u64 },
    Text { text: String, samples: Vec<[Num; 2]>, lines: u64 },
}

impl Op {
    /// As the recorder writes it, the numbers as bits: to show where two differ, and for `VECSCRIBE_DXF_DUMP`.
    fn value(&self) -> Value {
        let pts = |points: &[[Num; 2]]| points.iter().map(|[x, y]| Value::Array(vec![x.value(), y.value()])).collect::<Vec<_>>();
        match self {
            Self::Add { points, weight, dashes } => {
                serde_json::json!(["add", pts(points), weight.value(), dashes.iter().map(|d| d.value()).collect::<Vec<_>>()])
            }
            Self::Fill { loops, weight, lines } => {
                serde_json::json!(["fill", loops.iter().map(|lp| pts(lp)).collect::<Vec<_>>(), weight.value(), lines])
            }
            Self::Text { text, samples, lines } => serde_json::json!(["text", text, pts(samples), lines]),
        }
    }
}

/// `["add", points, weight, dashes]`, `["fill", loops, weight, lines]` or `["text", text, samples, lines]`.
impl<'de> Deserialize<'de> for Op {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Ops;
        impl<'de> Visitor<'de> for Ops {
            type Value = Op;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an op of the sheet")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Op, A::Error> {
                fn next<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(seq: &mut A) -> Result<T, A::Error> {
                    seq.next_element()?.ok_or_else(|| de::Error::custom("an op too short"))
                }
                let kind: String = next(&mut seq)?;
                Ok(match kind.as_str() {
                    "add" => Op::Add { points: next(&mut seq)?, weight: next(&mut seq)?, dashes: next(&mut seq)? },
                    "fill" => Op::Fill { loops: next(&mut seq)?, weight: next(&mut seq)?, lines: next(&mut seq)? },
                    "text" => Op::Text { text: next(&mut seq)?, samples: next(&mut seq)?, lines: next(&mut seq)? },
                    other => return Err(de::Error::custom(format!("no op {other}"))),
                })
            }
        }
        d.deserialize_seq(Ops)
    }
}

/// What `record_dxf.py` wrote of a file; the lines of the sheet it writes too are not read.
#[derive(Deserialize)]
struct Recording {
    ops: Vec<Op>,
    error: Option<String>,
}

/// Records the calls and passes them on to a sheet.
struct Recorder {
    sheet: Sheet,
    ops: Vec<Op>,
}

impl Backend for Recorder {
    fn add(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>) -> Result<(), Error> {
        self.ops.push(Op::Add {
            points: points.iter().map(|p| Num::of(*p)).collect(),
            weight: Num::new(weight),
            dashes: dashes.iter().map(|d| Num::new(*d)).collect(),
        });
        self.sheet.add(points, weight, dashes).map_err(Error::Sheet)
    }

    fn fill(&mut self, loops: Vec<Vec<Point>>) -> Result<(), Error> {
        self.ops.push(Op::Fill {
            loops: loops.iter().map(|lp| lp.iter().map(|p| Num::of(*p)).collect()).collect(),
            weight: Num::new(0.0),
            lines: self.sheet.lines.len() as u64,
        });
        self.sheet.fill(loops, 0.0).map_err(Error::Sheet)
    }

    fn text_width(&mut self, text: &str) -> f64 {
        self.sheet.text_width(text)
    }

    fn cap(&self) -> f64 {
        self.sheet.cap()
    }

    fn text(&mut self, text: &str, place: &dyn Fn(f64, f64) -> Point) -> Result<(), Error> {
        self.ops.push(Op::Text {
            text: text.to_owned(),
            samples: [place(0.0, 0.0), place(1.0, 0.0), place(0.0, 1.0)].into_iter().map(Num::of).collect(),
            lines: self.sheet.lines.len() as u64,
        });
        self.sheet.text(text, place, 0.0).map_err(Error::Sheet)
    }
}

fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_difference(&format!("{path}[{i}]"), p, q) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| format!("{path}: {} items against {}", x.len(), y.len()))
        }
        _ => (a != b).then(|| {
            let show = |v: &Value| match v.as_str().and_then(|s| s.parse::<u64>().ok()) {
                Some(bits) => format!("{:?}", f64::from_bits(bits)),
                None => v.to_string(),
            };
            format!("{path}: {} against {}", show(a), show(b))
        }),
    }
}

#[test]
fn the_sheet_gets_what_python_gives_it() {
    let (Ok(lines), Ok(inputs)) = (std::env::var("VECSCRIBE_DXF_LINES"), std::env::var("VECSCRIBE_DXF_INPUTS")) else {
        return;
    };
    let only: Option<Vec<String>> = std::env::var("VECSCRIBE_DXF_ONLY").ok().map(|s| s.split(',').map(str::to_owned).collect());
    let library = vecscribe_fonts::FontLibrary::new(std::env::temp_dir().join("vecscribe-dxf-test-fonts"));
    let fonts = library.chain(Some(vecscribe_fonts::TECHNICAL_FONT)).expect("fonts");
    let mut report = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(&lines).expect("recordings").flatten().map(|e| e.file_name()).collect();
    names.sort();
    for name in names {
        let name = name.to_string_lossy().trim_end_matches(".json").to_owned();
        if only.as_ref().is_some_and(|o| !o.contains(&name)) {
            continue;
        }
        let want: Recording =
            serde_json::from_slice(&std::fs::read(format!("{lines}/{name}.json")).expect("recording")).expect("JSON");
        let bytes = std::fs::read(format!("{inputs}/{name}")).expect("the file");
        let mut rec = Recorder { sheet: Sheet::new(fonts.iter().cloned()).expect("sheet"), ops: Vec::new() };
        let result = match vecscribe_dxf::loader::load(&bytes).and_then(vecscribe_dxf::doc::load) {
            Ok(doc) => {
                let k = match doc.units() {
                    1 => 25.4,
                    2 => 304.8,
                    5 => 10.0,
                    6 => 1000.0,
                    14 => 100.0,
                    _ => 1.0,
                };
                Frontend::new(&doc, &mut rec, k).draw().map_err(|e| match e {
                    Error::Draw(kind, message) => format!("DocumentError: cannot draw the DXF: {kind}: {message}"),
                    Error::Sheet(refused) => format!("DocumentError: {refused}"),
                })
            }
            Err(e) => Err(format!("DocumentError: cannot read the DXF: {e}")),
        };
        let want_ops = want.ops;
        // for a closer look: the operations here and those of Python, as the test compares them
        if let Ok(dir) = std::env::var("VECSCRIBE_DXF_DUMP") {
            let ops = |ops: &[Op]| ops.iter().map(Op::value).collect::<Vec<_>>();
            let dump = serde_json::json!({"rust": ops(&rec.ops), "python": ops(&want_ops)});
            std::fs::write(format!("{dir}/{name}.json"), dump.to_string()).expect("dump");
        }
        let mut line = format!("{name}: {} of {} ops", rec.ops.len(), want_ops.len());
        let same = rec.ops.iter().zip(&want_ops).take_while(|(a, b)| a == b).count();
        line += &format!(", {same} the same");
        if let Some(d) = rec
            .ops
            .get(same)
            .zip(want_ops.get(same))
            .and_then(|(a, b)| first_difference(&format!("op {same}"), &a.value(), &b.value()))
        {
            line += &format!("; {d}");
        }
        // the error of Python, as `record_dxf.py` writes it, against the one here
        let want_error = want.error;
        let got_error = result.err();
        if let Some(e) = &got_error {
            line += &format!("; stopped: {e}");
        }
        if got_error != want_error {
            line += &format!("; Python: {want_error:?}");
        }
        // an error VecScribe for Python does not catch: there is nothing to compare
        let crashed = want_error.as_deref().is_some_and(|e| !e.starts_with("DocumentError"));
        if crashed {
            line += "; it crashes there";
        }
        let ok = crashed || same == want_ops.len() && rec.ops.len() == want_ops.len() && got_error == want_error;
        report.push((ok, line));
    }
    for (ok, line) in &report {
        println!("{} {line}", if *ok { "ok  " } else { "FAIL" });
    }
    assert!(report.iter().all(|(ok, _)| *ok), "some files differ");
}
