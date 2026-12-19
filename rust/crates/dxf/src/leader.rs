//! LEADER: the lines and the arrowhead ezdxf makes of it (`ezdxf.render.leader`), with the overrides of its
//! dimension style, and the standard arrows of `ezdxf.render.arrows`.

use crate::doc::{Data, DimStyle, Doc, DxfName, Entity, Graphic, Insert, Leader, fix_lineweight};
use crate::factory;
use crate::loader::{Tag, Value};
use crate::math::{DEG2RAD, Matrix44, Vec2, Vec3, Z_AXIS, isclose};
use crate::spline::{self, Fail};

/// `DEFAULT_ARROW_ANGLE`.
const DEFAULT_ARROW_ANGLE: f64 = 18.924_644;
/// The arrows AutoCAD knows, `_Arrows.__acad__`.
const ACAD_ARROWS: [&str; 20] = [
    "",
    "DOT",
    "DOTSMALL",
    "DOTBLANK",
    "ORIGIN",
    "ORIGIN2",
    "OPEN",
    "OPEN90",
    "OPEN30",
    "CLOSED",
    "SMALL",
    "NONE",
    "OBLIQUE",
    "BOXFILLED",
    "BOXBLANK",
    "CLOSEDBLANK",
    "DATUMFILLED",
    "DATUMBLANK",
    "INTEGRAL",
    "ARCHTICK",
];
/// The arrows of ezdxf only.
const EZDXF_ARROWS: [&str; 3] = ["EZ_ARROW", "EZ_ARROW_BLANK", "EZ_ARROW_FILLED"];

fn fail(kind: &str, message: impl Into<String>) -> Fail {
    (kind.to_owned(), message.into())
}

/// What a LEADER is drawn as.
pub enum Part {
    /// An entity drawn as it is.
    Entity(Box<Entity>),
    /// A block reference, of which the block content is drawn.
    Insert(Insert),
}

/// A value of an attribute of a dimension style.
fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn text(v: &Value) -> Option<&str> {
    match v {
        Value::Text(s) => Some(s),
        _ => None,
    }
}

/// `DimStyleOverride.get` of the few attributes a LEADER asks for: the `ACAD` `DSTYLE` XDATA of the entity first,
/// then its dimension style.
struct DimOverride<'d> {
    style: Option<&'d DimStyle>,
    /// Group code → value, from the XDATA.
    data: Vec<(i64, Value)>,
    /// `dimldrblk` and `dimltype` of the XDATA, their handles turned into names.
    leader_block: Option<String>,
    linetype: Option<String>,
}

impl<'d> DimOverride<'d> {
    fn new(doc: &'d Doc, e: &Entity, l: &Leader) -> Result<Self, Fail> {
        // `doc.dimstyles.get`: the audit of ezdxf leaves an unknown name as it is
        let Some(style) = doc.dimstyle(&l.dimstyle) else { return Err(fail("DXFTableEntryError", l.dimstyle.clone())) };
        let style = Some(style);
        let mut data = Vec::new();
        // `get_acad_dstyle`: nothing without the XDATA, of a later group of the same application if there are two
        if let Some(acad) = e.xdata.iter().rev().find(|g| g.first().is_some_and(|t| t.text() == "ACAD"))
            && let Some(list) = named_list(acad, "DSTYLE")?
        {
            for [key, value] in list.as_chunks::<2>().0 {
                if let Value::Int(code) = key.value
                    && matches!(code, 40 | 41 | 77 | 147 | 176 | 371 | 341 | 345)
                {
                    // a later pair of the same code wins, as in a dict
                    data.retain(|(c, _)| *c != code);
                    data.push((code, value.value.clone()));
                }
            }
        }
        // `dim_style_attr_handles_to_names`
        let handle = |code: i64| {
            data.iter().find(|(c, _)| *c == code).and_then(|(_, v)| text(v)).filter(|h| !h.is_empty()).map(str::to_owned)
        };
        // `db[handle].dxf.name`: a handle nothing has leaves the attribute out
        let name = |h: &str| match doc.handle_name(h) {
            None => Ok(None),
            Some(DxfName::Text(name)) => Ok(Some(name.clone())),
            Some(DxfName::Missing) => Ok(None),
            Some(DxfName::Unsupported(kind)) => Err(fail("DXFAttributeError", DxfName::unsupported(kind))),
        };
        let leader_block = match handle(341) {
            None => None,
            Some(h) if h == "0" => Some(String::new()),
            Some(h) => {
                if matches!(doc.handle_name(&h), Some(DxfName::Missing)) {
                    return Err(fail("AttributeError", "'NoneType' object has no attribute 'startswith'"));
                }
                name(&h)?.map(|name| match name.strip_prefix('_') {
                    Some(acad) if is_acad_arrow(acad) => acad.to_owned(),
                    _ => name,
                })
            }
        };
        let linetype = match handle(345) {
            Some(h) => name(&h)?,
            None => None,
        };
        Ok(Self { style, data, leader_block, linetype })
    }

    /// The attribute of a group code in the dimension style, the last tag of it.
    fn style_value(&self, code: i32) -> Option<&Value> {
        self.style.and_then(|s| s.tags.iter().rev().find(|t: &&Tag| t.code == code)).map(|t| &t.value)
    }

    fn number(&self, code: i64, default: f64) -> f64 {
        if let Some((_, v)) = self.data.iter().find(|(c, _)| *c == code) {
            return number(v).unwrap_or(default);
        }
        self.style_value(code as i32).and_then(number).unwrap_or(default)
    }

    /// `dimldrblk`: the dimension style always has one after loading, the default arrow `""` if nothing else; nothing
    /// where its handle names something without a name.
    fn leader_block(&self) -> Option<String> {
        if let Some(name) = &self.leader_block {
            return Some(name.clone());
        }
        self.style.map_or_else(|| Some(String::new()), |s| s.leader_block.clone())
    }

    /// `dimltype`, when the dimension style or the XDATA names a line type that exists.
    fn linetype(&self) -> Option<String> {
        if let Some(name) = &self.linetype {
            return Some(name.clone());
        }
        self.style.and_then(|s| s.linetype.clone())
    }
}

/// `get_named_list_from_xdata(name, tags)`: from the tag `(1000, name)` to its closing brace.
fn named_list<'t>(tags: &'t [Tag], name: &str) -> Result<Option<&'t [Tag]>, Fail> {
    let brace = |t: &Tag, b: &str| t.code == 1002 && text(&t.value) == Some(b);
    let mut start = None;
    let mut level = 0;
    for (index, tag) in tags.iter().enumerate() {
        if start.is_none() && tag.code == 1000 && text(&tag.value) == Some(name) {
            let Some(next) = tags.get(index + 1) else { return Err(fail("IndexError", "list index out of range")) };
            if brace(next, "{") {
                start = Some(index);
                continue;
            }
        }
        if let Some(s) = start {
            if brace(tag, "{") {
                level += 1;
            } else if brace(tag, "}") {
                level -= 1;
            }
            if level == 0 {
                return Ok(Some(&tags[s..=index]));
            }
        }
    }
    if start.is_none() {
        return Ok(None);
    }
    Err(fail("DXFStructureError", "Invalid XDATA structure: missing  (1002, \"}\")."))
}

fn is_acad_arrow(name: &str) -> bool {
    ACAD_ARROWS.contains(&name.to_uppercase().as_str())
}

/// `Shape2d(vertices)` placed by `place(insert, angle)`: rotated about the origin, then moved.
fn place(points: &[(f64, f64)], insert: Vec3, angle: f64) -> Vec<Vec2> {
    let rotate = Matrix44::z_rotate(angle * DEG2RAD);
    let shift = Matrix44::translate(insert.x, insert.y, 0.0);
    points.iter().map(|&(x, y)| shift.transform_2d(rotate.transform_2d(Vec2::new(x, y)))).collect()
}

/// `open_arrow(size, angle)`.
fn open_arrow(size: f64, angle: f64) -> Vec<(f64, f64)> {
    let h = (angle / 2.0 * DEG2RAD).sin() * size;
    vec![(-size, h), (0.0, 0.0), (-size, -h)]
}

/// `arrow2(size, angle, beta=45)`.
fn arrow2(size: f64, angle: f64) -> Vec<(f64, f64)> {
    let h = (angle / 2.0 * DEG2RAD).sin() * size;
    let back_step = (45.0 * DEG2RAD).tan() * h;
    vec![(-size, h), (0.0, 0.0), (-size, -h), (-size + back_step, 0.0)]
}

fn v3(p: Vec2) -> Vec3 {
    Vec3::new(p.x, p.y, 0.0)
}

fn line(a: Vec2, b: Vec2) -> Data {
    Data::Line { start: v3(a), end: v3(b), extrusion: Z_AXIS }
}

fn lwpolyline(points: &[Vec2], closed: bool, const_width: Option<f64>, bulge: f64) -> Data {
    Data::LwPolyline {
        points: points.iter().map(|p| [p.x, p.y, 0.0, 0.0, bulge]).collect(),
        flags: i64::from(closed),
        const_width,
        elevation: 0.0,
        extrusion: Z_AXIS,
    }
}

fn solid(points: [Vec2; 4]) -> Data {
    Data::Solid { vtx: points.map(v3), extrusion: Z_AXIS, invisible_edges: 0, given: 0b1111 }
}

fn circle(center: Vec2, radius: f64) -> Data {
    Data::Circle { center: v3(center), radius, extrusion: Z_AXIS }
}

/// `ARROWS.virtual_entities(name, insert, size, rotation)`: the entities of a standard arrow, nothing for a name it
/// does not know.
fn arrow(name: &str, insert: Vec3, size: f64, rotation: f64) -> Vec<(&'static str, Data)> {
    let name = name.to_uppercase();
    if !ACAD_ARROWS.contains(&name.as_str()) && !EZDXF_ARROWS.contains(&name.as_str()) {
        return Vec::new();
    }
    let size = match name.as_str() {
        "DOTSMALL" => size * 0.25,
        "SMALL" => size * 0.5,
        _ => size,
    };
    let s2 = size / 2.0;
    let radius = size / 2.0;
    let circle_shape = || place(&[(0.0, 0.0), (-radius, 0.0), (-size, 0.0)], insert, rotation);
    let dot_small = |s: &[Vec2]| {
        let d = Vec2::new(radius / 2.0, 0.0);
        let (p1, p2) = (s[0] - d, s[0] + d);
        ("LWPOLYLINE", lwpolyline(&[p1, p2], true, Some(radius), 1.0))
    };
    let open = |angle: f64| {
        let mut points = open_arrow(size, angle);
        points.push((-1.0, 0.0));
        let s = place(&points, insert, rotation);
        vec![("LWPOLYLINE", lwpolyline(&s[..3], false, None, 0.0)), ("LINE", line(s[1], s[3]))]
    };
    let box_shape = || place(&[(-s2, -s2), (s2, -s2), (s2, s2), (-s2, s2), (-s2, 0.0), (-size, 0.0)], insert, rotation);
    let ez = || {
        let mut points = arrow2(size, DEFAULT_ARROW_ANGLE);
        points.push((-1.0, 0.0));
        place(&points, insert, rotation)
    };
    match name.as_str() {
        "" => {
            let s = place(&open_arrow(size, DEFAULT_ARROW_ANGLE), insert, rotation);
            vec![("SOLID", solid([s[0], s[1], s[2], s[2]]))]
        }
        "CLOSED" | "CLOSEDBLANK" => {
            let s = place(&open_arrow(size, DEFAULT_ARROW_ANGLE), insert, rotation);
            let mut out = vec![("LWPOLYLINE", lwpolyline(&s, true, None, 0.0))];
            if name == "CLOSED" {
                out.push(("LINE", line(s[1], s[0].lerp(s[2], 0.5))));
            }
            out
        }
        "DOT" => {
            let s = circle_shape();
            vec![("LINE", line(s[1], s[2])), dot_small(&s)]
        }
        "DOTSMALL" => vec![dot_small(&circle_shape())],
        "DOTBLANK" => {
            let s = circle_shape();
            vec![("CIRCLE", circle(s[0], radius)), ("LINE", line(s[1], s[2]))]
        }
        "ORIGIN" => {
            let s = circle_shape();
            vec![("CIRCLE", circle(s[0], radius)), ("LINE", line(s[0], s[2]))]
        }
        "ORIGIN2" => {
            let s = circle_shape();
            vec![("CIRCLE", circle(s[0], radius)), ("CIRCLE", circle(s[0], radius / 2.0)), ("LINE", line(s[1], s[2]))]
        }
        "SMALL" => vec![("CIRCLE", circle(circle_shape()[0], radius))],
        "OPEN" => open(DEFAULT_ARROW_ANGLE),
        "OPEN90" => open(90.0),
        "OPEN30" => open(30.0),
        "OBLIQUE" | "ARCHTICK" => {
            let s = place(&[(-s2, -s2), (s2, s2)], insert, rotation);
            if name == "OBLIQUE" {
                vec![("LINE", line(s[0], s[1]))]
            } else {
                vec![("LWPOLYLINE", lwpolyline(&s, false, Some(size * 0.15), 0.0))]
            }
        }
        "BOXFILLED" => {
            let s = box_shape();
            vec![("SOLID", solid([s[0], s[1], s[3], s[2]])), ("LINE", line(s[4], s[5]))]
        }
        "BOXBLANK" => {
            let s = box_shape();
            vec![("LWPOLYLINE", lwpolyline(&s[..4], true, None, 0.0)), ("LINE", line(s[4], s[5]))]
        }
        "DATUMFILLED" | "DATUMBLANK" => {
            let d = 0.577_350_269 * size;
            let s = place(&[(0.0, d), (0.0, -d), (-size, 0.0)], insert, rotation);
            if name == "DATUMFILLED" {
                vec![("SOLID", solid([s[0], s[1], s[2], s[2]]))]
            } else {
                vec![("LWPOLYLINE", lwpolyline(&s, true, None, 0.0))]
            }
        }
        "INTEGRAL" => {
            let r = size * 0.353_553_4;
            let s = place(&[(0.0, 0.0), (-r, 0.0), (r, 0.0)], insert, rotation);
            let arc = |c: Vec2, start: f64, end: f64| Data::Arc {
                center: v3(c),
                radius: r,
                start_angle: start,
                end_angle: end,
                extrusion: Z_AXIS,
            };
            vec![("ARC", arc(s[1], -90.0 + rotation, rotation)), ("ARC", arc(s[2], 90.0 + rotation, 180.0 + rotation))]
        }
        "EZ_ARROW" | "EZ_ARROW_BLANK" => {
            let s = ez();
            let to = if name == "EZ_ARROW" { s[1] } else { s[3] };
            vec![("LWPOLYLINE", lwpolyline(&s[..4], true, None, 0.0)), ("LINE", line(to, s[4]))]
        }
        "EZ_ARROW_FILLED" => {
            let s = ez();
            vec![("SOLID", solid([s[0], s[1], s[3], s[2]])), ("LINE", line(s[3], s[4]))]
        }
        // NONE
        _ => Vec::new(),
    }
}

/// `virtual_entities(leader)` of `ezdxf.render.leader`.
///
/// # Errors
/// What ezdxf raises for the LEADER.
pub fn virtual_entities(doc: &Doc, e: &Entity, l: &Leader) -> Result<Vec<Part>, Fail> {
    let mut vertices = l.vertices.clone();
    if vertices.len() < 2 {
        return Err(fail("ValueError", "More than 1 vertex required."));
    }
    let measurement = doc.header_truth("$MEASUREMENT");
    let over = DimOverride::new(doc, e, l)?;
    let dimtad = over.number(77, 1.0);
    let dimgap = over.number(147, if measurement { 0.625 } else { 0.0625 });
    let mut dimscale = over.number(40, 1.0);
    if dimscale == 0.0 {
        dimscale = 1.0;
    }
    let dimclrd = over.number(176, e.graphic.color.unwrap_or(256) as f64) as i64;
    let dimltype = over.linetype().unwrap_or_else(|| e.graphic.linetype.clone().unwrap_or_else(|| "BYLAYER".to_owned()));
    let dimlwd = over.number(371, e.graphic.lineweight.unwrap_or(-1) as f64) as i64;

    let mut hook_line_vector = l.horizontal_direction;
    if l.annotation_type == 0 && l.has_hookline != 0 {
        if l.hookline_direction == 1 {
            hook_line_vector = -hook_line_vector;
        }
        if dimtad != 0.0 && l.text_width > 0.0 {
            let hook_line = hook_line_vector * (dimgap * dimscale + l.text_width);
            let last = vertices[vertices.len() - 1];
            vertices.push(last + hook_line);
        }
    }
    // `factory.new` checks the attributes: a color out of the range and a line scale not above zero become their
    // defaults, a line weight the next one up, and a name or a transparency it does not know is refused
    let color = if dimclrd == 0 { l.block_color } else { dimclrd };
    let graphic = Graphic {
        layer: e.graphic.layer.clone(),
        linetype: Some(dimltype),
        color: Some(if (0..=257).contains(&color) { color } else { 256 }),
        paperspace: None,
        lineweight: Some(fix_lineweight(dimlwd)),
        ltscale: e.graphic.ltscale.map(|s| if s > 0.0 { s } else { 1.0 }),
        invisible: None,
        true_color: e.graphic.true_color,
        transparency: e.graphic.transparency,
    };
    // the parts of an arrow are made in a virtual layout, of no document: their line type need not exist
    let entity =
        |kind: &str, data: Data| -> Result<Part, Fail> { Ok(Part::Entity(Box::new(factory::new(kind, &graphic, data)?))) };
    let mut parts: Vec<Part> = if l.path_type == 1 {
        // a new SPLINE of the curve, of none of the attributes of the LEADER
        let n = vertices.len();
        let tangents = (vertices[1] - vertices[0], vertices[n - 1] - vertices[n - 2]);
        let bspline = spline::fit_points_spline(&vertices, Some(tangents))?;
        let weights = bspline.weights().to_vec();
        let curve = crate::doc::Spline {
            flags: if weights.is_empty() { 0 } else { 4 },
            degree: bspline.degree_of() as i64,
            knots: bspline.knots().to_vec(),
            weights,
            control_points: bspline.control_points().to_vec(),
            fit_points: Vec::new(),
            start_tangent: None,
            end_tangent: None,
            knot_tolerance: 1e-10,
            extrusion: Z_AXIS,
        };
        vec![Part::Entity(Box::new(Entity {
            kind: "SPLINE".to_owned(),
            handle: String::new(),
            owner: String::new(),
            graphic: Graphic::default(),
            data: Data::Spline(curve),
            xdata: Vec::new(),
        }))]
    } else {
        let line = |w: &[Vec3]| -> Result<Part, Fail> {
            let data = Data::Line { start: w[0], end: w[1], extrusion: Z_AXIS };
            Ok(Part::Entity(Box::new(factory::new_in(doc, "LINE", &graphic, data)?)))
        };
        vertices.windows(2).map(line).collect::<Result<_, _>>()?
    };
    if l.has_arrowhead != 0
        && let Some(arrow_name) = over.leader_block()
    {
        let size = over.number(41, if measurement { 2.5 } else { 0.1875 }) * dimscale;
        let rotation = (vertices[0] - vertices[1]).angle_deg();
        if doc.block(&arrow_name).is_some() {
            // a block reference of the document, with its attributes checked
            factory::graphic_in(doc, "INSERT", &graphic)?;
            // the scale of an INSERT is never zero
            let size = if isclose(size, 0.0, 1e-9, 1e-12) { 1.0 } else { size };
            parts.push(Part::Insert(Insert {
                name: arrow_name,
                insert: vertices[0],
                placed: true,
                xscale: size,
                yscale: size,
                zscale: size,
                rotation,
                column_count: 1,
                row_count: 1,
                column_spacing: 0.0,
                row_spacing: 0.0,
                extrusion: Z_AXIS,
                attribs: Vec::new(),
            }));
        } else {
            for (k, d) in arrow(&arrow_name, vertices[0], size, rotation) {
                parts.push(entity(k, d)?);
            }
        }
    }
    Ok(parts)
}
