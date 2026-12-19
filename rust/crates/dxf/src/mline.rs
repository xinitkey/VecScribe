//! MLINE and its MLINESTYLE: several lines side by side, as `ezdxf.entities.mline` keeps them and
//! `ezdxf.render.mline` draws them.

use std::sync::Arc;

use vecscribe_geometry::python;

use crate::doc::{BoundaryPath, Data, Doc, Entity, Graphic, Parts, f, graphic_fast, i, key, p, s};
use crate::factory;
use crate::loader::{StructureError, Tag};
use crate::math::{Matrix44, NULLVEC, Vec3, X_AXIS, Y_AXIS, Z_AXIS, isclose};
use crate::path::Ocs;
use crate::spline::Fail;

/// One line of a style.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub offset: f64,
    pub color: i64,
    pub linetype: String,
}

/// MLINESTYLE.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineStyle {
    pub handle: String,
    pub name: String,
    pub flags: i64,
    pub fill_color: i64,
    pub start_angle: f64,
    pub end_angle: f64,
    pub elements: Vec<Element>,
}

/// The flags of MLINESTYLE.
const FILL: i64 = 1;
const MITER: i64 = 2;
const START_SQUARE: i64 = 16;
const START_INNER_ARC: i64 = 32;
const START_ROUND: i64 = 64;
const END_SQUARE: i64 = 256;
const END_INNER_ARC: i64 = 512;
const END_ROUND: i64 = 1024;

/// A corner of an MLINE.
#[derive(Debug, Clone, PartialEq)]
pub struct MLineVertex {
    pub location: Vec3,
    pub line_direction: Vec3,
    pub miter_direction: Vec3,
    /// The distance of each line along the miter, the first of its parameters.
    pub offsets: Vec<f64>,
}

/// MLINE.
#[derive(Debug, Clone, PartialEq)]
pub struct MLine {
    pub style_name: String,
    pub style_handle: Option<String>,
    pub style: Option<Arc<MLineStyle>>,
    pub scale_factor: f64,
    pub justification: i64,
    pub flags: i64,
    pub extrusion: Vec3,
    pub vertices: Vec<MLineVertex>,
}

/// `MLineVertex.load`: the tags of a corner from its group code 11.
fn vertex(tags: &[&Tag]) -> MLineVertex {
    let mut v = MLineVertex { location: NULLVEC, line_direction: X_AXIS, miter_direction: Y_AXIS, offsets: Vec::new() };
    // the parameters of one line that are still to come, and the first of them
    let mut count = 0;
    let mut first = None;
    for tag in tags {
        match tag.code {
            11 => v.location = p(tag),
            12 => v.line_direction = p(tag),
            13 => v.miter_direction = p(tag),
            74 => {
                count = i(tag);
                if count == 0 {
                    v.offsets.push(0.0);
                } else {
                    first = None;
                }
            }
            41 => {
                first.get_or_insert_with(|| f(tag));
                count -= 1;
                if count == 0 {
                    v.offsets.extend(first.take());
                }
            }
            _ => {}
        }
    }
    v
}

/// `MLine.load_dxf_attribs`.
pub(crate) fn load(parts: &Parts) -> (Graphic, MLine) {
    let mut m = MLine {
        style_name: "Standard".to_owned(),
        style_handle: None,
        style: None,
        scale_factor: 1.0,
        justification: 0,
        flags: 1,
        extrusion: Z_AXIS,
        vertices: Vec::new(),
    };
    let mut rest = Vec::new();
    for tag in parts.sub(2) {
        match tag.code {
            2 => m.style_name = s(tag),
            340 => m.style_handle = Some(s(tag)),
            40 => m.scale_factor = f(tag),
            70 => m.justification = i(tag),
            71 => m.flags = i(tag),
            72 | 73 | 10 => {}
            210 => m.extrusion = p(tag),
            _ => rest.push(tag),
        }
    }
    let starts: Vec<usize> = rest.iter().enumerate().filter(|(_, t)| t.code == 11).map(|(n, _)| n).collect();
    let ends = starts.iter().copied().skip(1).chain([rest.len()]);
    m.vertices = starts.iter().zip(ends).map(|(&start, end)| vertex(&rest[start..end])).collect();
    (graphic_fast(parts), m)
}

/// `MLineStyle.load_dxf_attribs`.
fn load_style(parts: &Parts) -> Result<MLineStyle, StructureError> {
    let handle = parts.handle();
    if parts.subclasses.len() < 2 {
        return Err(StructureError(format!("missing 'AcDbMLine' subclass in MLINE(#{handle})")));
    }
    let mut style = MLineStyle {
        handle,
        name: "Standard".to_owned(),
        flags: 0,
        fill_color: 256,
        start_angle: 90.0,
        end_angle: 90.0,
        elements: Vec::new(),
    };
    let tags = parts.sub(1);
    let split = tags.iter().position(|t| t.code == 71).unwrap_or(tags.len());
    for tag in &tags[..split] {
        match tag.code {
            2 => style.name = s(tag),
            70 => style.flags = i(tag),
            62 => style.fill_color = i(tag),
            51 => style.start_angle = f(tag),
            52 => style.end_angle = f(tag),
            _ => {}
        }
    }
    for tag in &tags[split..] {
        match (tag.code, style.elements.last_mut()) {
            (49, _) => style.elements.push(Element { offset: f(tag), color: 0, linetype: "BYLAYER".to_owned() }),
            (62, Some(e)) => e.color = i(tag),
            (6, Some(e)) => e.linetype = s(tag),
            (6 | 62, None) => {
                return Err(StructureError("'NoneType' object does not support item assignment".to_owned()));
            }
            _ => {}
        }
    }
    Ok(style)
}

/// The style ezdxf makes where a file has no "Standard".
fn standard() -> MLineStyle {
    let element = |offset| Element { offset, color: 256, linetype: "BYLAYER".to_owned() };
    MLineStyle {
        handle: "0".to_owned(),
        name: "Standard".to_owned(),
        flags: 0,
        fill_color: 256,
        start_angle: 90.0,
        end_angle: 90.0,
        elements: vec![element(0.5), element(-0.5)],
    }
}

/// `doc.mline_styles`: all styles of a file, and the names of those in its dictionary.
pub(crate) struct Styles {
    all: Vec<Arc<MLineStyle>>,
    named: Vec<(String, Arc<MLineStyle>)>,
}

impl Styles {
    /// # Errors
    /// What ezdxf raises for a broken style.
    pub(crate) fn load(doc: &Doc) -> Result<Self, StructureError> {
        let all = doc
            .objects
            .all("MLINESTYLE")
            .into_iter()
            .map(|parts| load_style(parts).map(Arc::new))
            .collect::<Result<Vec<_>, _>>()?;
        let mut named: Vec<(String, Arc<MLineStyle>)> = Vec::new();
        for (name, handle) in doc.objects.collection("ACAD_MLINESTYLE") {
            let name = key(&name);
            if let Some(style) = all.iter().find(|s| s.handle == handle)
                && !named.iter().any(|(n, _)| *n == name)
            {
                named.push((name, Arc::clone(style)));
            }
        }
        if !named.iter().any(|(n, _)| n == "standard") {
            named.push(("standard".to_owned(), Arc::new(standard())));
        }
        Ok(Self { all, named })
    }

    fn named(&self, name: &str) -> Option<Arc<MLineStyle>> {
        let name = key(name);
        self.named.iter().find(|(n, _)| *n == name).map(|(_, s)| Arc::clone(s))
    }
}

/// The unit vector; `Vec3.normalize` cannot divide by nothing.
fn unit(v: Vec3) -> Result<Vec3, Fail> {
    if v.magnitude() == 0.0 {
        return Err(("ZeroDivisionError".to_owned(), "float division".to_owned()));
    }
    Ok(v.normalize(1.0))
}

impl MLine {
    /// `MLine.audit`: its style found, its geometry made anew where the file has it broken.
    ///
    /// # Errors
    /// What ezdxf raises while it makes the geometry.
    pub(crate) fn audit(&mut self, styles: &Styles) -> Result<(), StructureError> {
        if self.extrusion.near(NULLVEC) {
            self.extrusion = Z_AXIS;
        }
        let by_handle = self.style_handle.as_ref().and_then(|h| styles.all.iter().find(|s| s.handle == *h)).cloned();
        let Some(style) = by_handle.or_else(|| styles.named(&self.style_name)).or_else(|| styles.named("Standard")) else {
            return Ok(());
        };
        let count = style.elements.len();
        self.style = Some(style);
        let sound =
            |v: &MLineVertex| !v.line_direction.near(NULLVEC) && !v.miter_direction.near(NULLVEC) && v.offsets.len() == count;
        if !self.vertices.iter().all(sound) {
            self.update_geometry().map_err(|(_, message)| StructureError(message))?;
        }
        Ok(())
    }

    const fn is_closed(&self) -> bool {
        self.flags & 2 != 0
    }

    /// `update_geometry`: the directions and the distances of the lines at each corner, from the places of the corners.
    fn update_geometry(&mut self) -> Result<(), Fail> {
        let mut places: Vec<Vec3> = Vec::new();
        for v in &self.vertices {
            if !places.last().is_some_and(|last| v.location.isclose(*last, 1e-9, 1e-6)) {
                places.push(v.location);
            }
        }
        match places[..] {
            [] => {
                self.vertices.clear();
                return Ok(());
            }
            [location] => {
                let (line_direction, miter_direction) = (X_AXIS, Y_AXIS);
                self.vertices = vec![MLineVertex { location, line_direction, miter_direction, offsets: Vec::new() }];
                return Ok(());
            }
            _ => {}
        }
        let Some(style) = self.style.clone() else {
            return Err(("AssertionError".to_owned(), "valid MLINE style required".to_owned()));
        };
        if style.elements.is_empty() {
            let message = format!("No line elements defined in MLINESTYLE(#{}).", style.handle);
            return Err(("DXFStructureError".to_owned(), message));
        }
        // `UCS.from_z_axis_and_point_in_xz`
        let (origin, z) = (places[0], self.extrusion);
        let y = z.cross(places[1] - origin);
        let (uy, uz) = (unit(y)?, unit(z)?);
        let ucs = Matrix44::ucs(unit(y.cross(z))?, uy, uz, origin);
        let places: Vec<Vec3> = places.iter().map(|v| ucs.ucs_direction_from_wcs(*v - origin).with_z(0.0)).collect();
        let miter = |a: Vec3, b: Vec3| unit((a + b) * 0.5).map(|v| v.orthogonal(true));
        let mut lines = places.windows(2).map(|w| unit(w[1] - w[0])).collect::<Result<Vec<_>, _>>()?;
        let mut miters = Vec::new();
        let last = lines.len() - 1;
        if self.is_closed() {
            lines.push(unit(places[0] - places[places.len() - 1])?);
            miters.push(miter(lines[0], lines[lines.len() - 1])?);
        } else {
            lines.push(lines[last]);
            miters.push(lines[0].rotate_deg(style.start_angle));
        }
        for w in lines.windows(2) {
            miters.push(miter(w[0], w[1])?);
        }
        if self.is_closed() {
            miters.push(miters[0]);
        } else {
            miters.pop();
            miters.push(lines[lines.len() - 1].rotate_deg(style.end_angle));
        }
        // `_update_parametrization`
        let offsets: Vec<f64> = style.elements.iter().map(|e| e.offset).collect();
        let shift = match self.justification {
            0 => -offsets.iter().copied().reduce(python::max).unwrap_or(0.0),
            2 => -offsets.iter().copied().reduce(python::min).unwrap_or(0.0),
            _ => 0.0,
        };
        self.vertices = places
            .iter()
            .zip(&lines)
            .zip(&miters)
            .map(|((v, d), m)| {
                let sin = d.angle_between(*m).sin();
                let stretch = if sin == 0.0 { 1.0 } else { self.scale_factor / sin };
                MLineVertex {
                    location: ucs.transform(*v),
                    line_direction: ucs.transform_direction(*d),
                    miter_direction: ucs.transform_direction(*m),
                    offsets: offsets.iter().map(|offset| (offset + shift) * stretch).collect(),
                }
            })
            .collect();
        Ok(())
    }

    /// `MLine.transform`.
    ///
    /// # Errors
    /// What ezdxf raises while it makes the geometry anew.
    pub(crate) fn transform(&mut self, m: &Matrix44) -> Result<(), Fail> {
        for v in &mut self.vertices {
            v.location = m.transform(v.location);
            v.line_direction = m.transform_direction(v.line_direction);
            v.miter_direction = m.transform_direction(v.miter_direction);
        }
        self.extrusion = m.transform_direction(self.extrusion);
        let s = self.scale_factor;
        let v = m.transform_direction(Vec3::new(s, s, s));
        if isclose(v.x, v.y, 1e-9, 1e-6) && isclose(v.y, v.z, 1e-9, 1e-6) {
            self.scale_factor = python::sum([v.x, v.y, v.z]) / 3.0;
        }
        self.update_geometry()
    }

    /// `render.mline.virtual_entities`: the filling, the caps and the lines of an MLINE with the graphic attributes `g`.
    ///
    /// # Errors
    /// What ezdxf raises for a style without lines, or while it makes an entity.
    pub(crate) fn virtual_entities(&self, doc: &Doc, g: &Graphic) -> Result<Vec<Entity>, Fail> {
        let Some(style) = self.style.as_deref().filter(|_| self.vertices.len() >= 2) else { return Ok(Vec::new()) };
        if self.extrusion.magnitude() == 0.0 {
            return Err(("ZeroDivisionError".to_owned(), "float division".to_owned()));
        }
        // `ordered_indices`: the lines from the lowest to the highest
        let mut sorted: Vec<f64> = style.elements.iter().map(|e| e.offset).collect();
        sorted.sort_by(f64::total_cmp);
        let order: Vec<usize> = sorted.iter().map(|v| style.elements.iter().position(|e| e.offset == *v).unwrap_or(0)).collect();
        let [bottom, .., top] = order[..] else {
            if let [one] = order[..] {
                return Drawing { doc, g, style, ocs: Ocs::new(self.extrusion), mline: self, order, bottom: one, top: one }
                    .entities();
            }
            return Err(("IndexError".to_owned(), "list index out of range".to_owned()));
        };
        Drawing { doc, g, style, ocs: Ocs::new(self.extrusion), mline: self, order, bottom, top }.entities()
    }
}

/// An MLINE being broken into entities.
struct Drawing<'a> {
    doc: &'a Doc,
    g: &'a Graphic,
    style: &'a MLineStyle,
    ocs: Ocs,
    mline: &'a MLine,
    order: Vec<usize>,
    bottom: usize,
    top: usize,
}

impl Drawing<'_> {
    fn entity(&self, kind: &str, color: i64, linetype: Option<&str>, data: Data) -> Result<Entity, Fail> {
        let mut g = Graphic { color: Some(color), true_color: None, invisible: None, paperspace: None, ..self.g.clone() };
        if let Some(name) = linetype {
            g.linetype = Some(name.to_owned());
        }
        factory::new_in(self.doc, kind, &g, data)
    }

    fn line(&self, start: Vec3, end: Vec3, element: usize) -> Result<Entity, Fail> {
        let e = &self.style.elements[element];
        self.entity("LINE", e.color, Some(&e.linetype), Data::Line { start, end, extrusion: Z_AXIS })
    }

    /// `create_miter`: the line across at a corner, its halves as the outer lines.
    fn miter(&self, points: &[Vec3], out: &mut Vec<Entity>) -> Result<(), Fail> {
        let (top, bottom) = (points[self.top], points[self.bottom]);
        let zero = bottom.lerp(top, 0.5);
        out.push(self.line(top, zero, self.top)?);
        out.push(self.line(bottom, zero, self.bottom)?);
        Ok(())
    }

    /// `round_caps`: the arc from one line to another, in two halves where their colours differ.
    fn round(&self, points: &[Vec3], start: usize, end: usize, out: &mut Vec<Entity>) -> Result<(), Fail> {
        let (color1, color2) = (self.style.elements[start].color, self.style.elements[end].color);
        let (start, end) = (self.ocs.from_wcs(points[start]), self.ocs.from_wcs(points[end]));
        let center = start.lerp(end, 0.5);
        let radius = (end - start).magnitude() / 2.0;
        let angle = (start - center).angle_deg();
        let mut arc = |color: i64, start_angle: f64, end_angle: f64| {
            self.entity("ARC", color, None, Data::Arc { center, radius, start_angle, end_angle, extrusion: Z_AXIS })
                .map(|e| out.push(e))
        };
        if color1 == color2 {
            return arc(color1, angle, angle + 180.0);
        }
        arc(color1, angle, angle + 90.0)?;
        arc(color2, angle + 90.0, angle + 180.0)
    }

    /// `start_cap` and `end_cap`.
    fn cap(&self, points: &[Vec3], at_start: bool, out: &mut Vec<Entity>) -> Result<(), Fail> {
        let (square, round, inner) =
            if at_start { (START_SQUARE, START_ROUND, START_INNER_ARC) } else { (END_SQUARE, END_ROUND, END_INNER_ARC) };
        // the arcs run round the outside of the line
        let arc = |low: usize, high: usize, out: &mut Vec<Entity>| {
            if at_start { self.round(points, high, low, out) } else { self.round(points, low, high, out) }
        };
        if self.style.flags & square != 0 {
            self.miter(points, out)?;
        }
        if self.style.flags & round != 0 {
            arc(self.bottom, self.top, out)?;
        }
        if self.style.flags & inner != 0 && self.order.len() > 3 {
            arc(self.order[1], self.order[self.order.len() - 2], out)?;
        }
        Ok(())
    }

    /// `filling`: a HATCH between the outer lines.
    fn filling(&self, points: &[Vec<Vec3>], closed: bool) -> Result<Entity, Fail> {
        let bottom: Vec<Vec3> = points.iter().map(|m| self.ocs.from_wcs(m[self.bottom])).collect();
        let top = points.iter().rev().map(|m| self.ocs.from_wcs(m[self.top]));
        let mut vertices: Vec<(f64, f64, f64)> = bottom.iter().copied().chain(top).map(|v| (v.x, v.y, 0.0)).collect();
        if !closed {
            if self.style.flags & END_ROUND != 0 {
                vertices[bottom.len() - 1].2 = 1.0;
            }
            if self.style.flags & START_ROUND != 0
                && let Some(last) = vertices.last_mut()
            {
                last.2 = 1.0;
            }
        }
        let path = BoundaryPath::Polyline { flags: 3, closed: true, vertices };
        let hatch = factory::solid_hatch(bottom[0].z, self.mline.extrusion, path);
        self.entity("HATCH", self.style.fill_color, None, Data::Hatch(hatch))
    }

    fn entities(&self) -> Result<Vec<Entity>, Fail> {
        let closed = self.mline.is_closed();
        let count = self.style.elements.len();
        let mut points: Vec<Vec<Vec3>> = Vec::new();
        for v in &self.mline.vertices {
            if v.offsets.len() != count {
                return Ok(Vec::new());
            }
            points.push(v.offsets.iter().map(|length| v.location + v.miter_direction * *length).collect());
        }
        if closed {
            points.push(points[0].clone());
        }
        let last = points.len() - 1;
        let mut out = Vec::new();
        if !closed {
            self.cap(&points[0], true, &mut out)?;
        }
        for w in points.windows(2) {
            for index in 0..count {
                out.push(self.line(w[0][index], w[1][index], index)?);
            }
        }
        if self.style.flags & MITER != 0 {
            for miter in &points[usize::from(!closed)..last] {
                self.miter(miter, &mut out)?;
            }
        }
        if !closed {
            self.cap(&points[last], false, &mut out)?;
        }
        if self.style.flags & FILL != 0 {
            out.insert(0, self.filling(&points, closed)?);
        }
        Ok(out)
    }
}
