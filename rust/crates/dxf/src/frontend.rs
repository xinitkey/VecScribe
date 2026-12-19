//! The drawing frontend of ezdxf (`UniversalFrontend` with `RenderPipeline2d`) as VecScribe configures it, and the
//! collector of VecScribe at its end: lines with their weight and dashes, filled shapes and lettering on the sheet.

use std::collections::HashMap;

use vecscribe_geometry::Point;

use vecscribe_geometry::python;
use vecscribe_parts::random::PythonRandom;

use crate::composite::{not_copied, proxy_errors_passed};
use crate::doc::{
    Data, Dimension, Doc, Entity, Hatch, Insert, LINEWEIGHT_BYBLOCK, LINEWEIGHT_BYLAYER, LINEWEIGHT_DEFAULT, Leader, MText,
    Style, Text, Wipeout, key, python_type,
};
use crate::hatch::{self, Stop};
use crate::leader;
use crate::loader::Value;
use crate::math::{FlatteningError, Matrix44, Vec2, Vec3};
use crate::mtext;
use crate::path::{ConstructionEllipse, Ocs, Path, add_2d_polyline, add_ellipse, from_vertices};
use crate::rare::ole_frame_corners;
use crate::spline;
use crate::text;
use crate::text_layout::Draw;
use crate::trace;
use crate::transform::{self, TransformError};

/// How flat a curve is drawn, in millimetres: what a chord may stray from it.
pub const FLAT: f64 = 0.04;
/// The room after a line of lettering, in heights of small letters.
const GAP: f64 = 0.36;

/// What the frontend draws on: the sheet of VecScribe.
pub trait Backend {
    /// A line of points, its weight and dashes.
    ///
    /// # Errors
    /// When the sheet is full.
    fn add(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>) -> Result<(), Error>;
    /// Filled shapes.
    ///
    /// # Errors
    /// When the sheet is full.
    fn fill(&mut self, loops: Vec<Vec<Point>>) -> Result<(), Error>;
    /// The width of a text, in heights of capitals.
    fn text_width(&mut self, text: &str) -> f64;
    /// The height of capitals, in heights of small letters.
    fn cap(&self) -> f64;
    /// A text: `place` gives drawing coordinates of points along the baseline and up from it.
    ///
    /// # Errors
    /// When the sheet is full.
    fn text(&mut self, text: &str, place: &dyn Fn(f64, f64) -> Point) -> Result<(), Error>;
}

/// What stops a drawing.
#[derive(Debug)]
pub enum Error {
    /// The sheet refused a line.
    Sheet(vecscribe_pictures::DrawError),
    /// What ezdxf raises while it draws: the name of the exception and its message.
    Draw(String, String),
}

/// An exception of ezdxf, by its name and message.
fn raised((name, message): (String, String)) -> Error {
    Error::Draw(name, message)
}

fn flattening_error(e: FlatteningError) -> Error {
    let (name, message) = e.raised();
    Error::Draw(name, message)
}

fn not_ported(what: &str) -> Error {
    Error::Draw("NotImplementedError".to_owned(), format!("{what} is not drawn by this version yet"))
}

/// The properties of an entity as the frontend resolves them.
#[derive(Debug, Clone, PartialEq)]
pub struct Properties {
    pub layer: String,
    pub linetype_name: String,
    pub linetype_pattern: Vec<f64>,
    pub linetype_scale: f64,
    pub lineweight: f64,
    pub is_visible: bool,
    /// `Some(true)` for a pattern, `Some(false)` for a solid filling.
    pub filling: Option<bool>,
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            layer: "0".to_owned(),
            linetype_name: "CONTINUOUS".to_owned(),
            linetype_pattern: Vec::new(),
            linetype_scale: 1.0,
            lineweight: 0.25,
            is_visible: true,
            filling: None,
        }
    }
}

#[derive(Debug, Clone)]
struct LayerProperties {
    linetype_name: String,
    linetype_pattern: Vec<f64>,
    lineweight: f64,
    is_visible: bool,
}

impl Default for LayerProperties {
    fn default() -> Self {
        Self { linetype_name: "CONTINUOUS".to_owned(), linetype_pattern: Vec::new(), lineweight: 0.25, is_visible: true }
    }
}

/// `RenderContext`.
struct Context {
    layers: HashMap<String, LayerProperties>,
    line_pattern: HashMap<String, Vec<f64>>,
    /// `$LTSCALE`; none for a sequence, which a float does not multiply.
    linetype_scale: Option<f64>,
    /// `$PDSIZE`, or the type of one that is not a number.
    pdsize: Result<f64, &'static str>,
    /// `$PDMODE`, or the type of one `&` does not take: a float that is not 0, or one not a number.
    pdmode: Result<i64, &'static str>,
    /// The properties of the block references drawn, the innermost last.
    block_references: Vec<Properties>,
}

impl Context {
    fn new(doc: &Doc) -> Self {
        let line_pattern: HashMap<String, Vec<f64>> =
            doc.linetypes.iter().map(|l| (l.name.to_uppercase(), l.pattern.clone())).collect();
        let mut layers = HashMap::new();
        for layer in &doc.layers {
            let linetype_name = layer.linetype.to_uppercase();
            let linetype_pattern = line_pattern.get(&linetype_name).cloned().unwrap_or_default();
            let lineweight = if layer.lineweight < 0 { 0.25 } else { layer.lineweight as f64 / 100.0 };
            let is_visible = layer.color >= 0 && layer.flags & 1 == 0;
            layers.insert(key(&layer.name), LayerProperties { linetype_name, linetype_pattern, lineweight, is_visible });
        }
        // the header variables as ezdxf takes them: of the types their group codes give
        let pdmode = match doc.header.get("$PDMODE") {
            None => Ok(0),
            Some(Value::Int(v)) => Ok(*v),
            Some(Value::Float(v)) if *v == 0.0 => Ok(0),
            Some(other) => Err(python_type(other)),
        };
        Self {
            layers,
            line_pattern,
            linetype_scale: doc.header_number("$LTSCALE", 1.0).ok(),
            pdsize: doc.header_number("$PDSIZE", 1.0).map(|s| if s <= 0.0 { 1.0 } else { s }),
            pdmode,
            block_references: Vec::new(),
        }
    }

    fn resolve_layer(&self, e: &Entity) -> String {
        match self.block_references.last() {
            Some(b) if e.graphic.layer == "0" => b.layer.clone(),
            _ => e.graphic.layer.clone(),
        }
    }

    fn layer(&self, resolved: &str) -> LayerProperties {
        self.layers.get(resolved).cloned().unwrap_or_default()
    }

    /// # Errors
    /// For a `$LTSCALE` that is not a number.
    fn resolve_all(&self, e: &Entity) -> Result<Properties, Error> {
        let layer = self.resolve_layer(e);
        let resolved = key(&layer);
        let name = e.graphic.linetype().to_uppercase();
        let (linetype_name, linetype_pattern) = match name.as_str() {
            "BYLAYER" => {
                let l = self.layer(&resolved);
                (l.linetype_name, l.linetype_pattern)
            }
            "BYBLOCK" => match self.block_references.last() {
                Some(b) => (b.linetype_name.clone(), b.linetype_pattern.clone()),
                None => ("STANDARD".to_owned(), Vec::new()),
            },
            _ => {
                let pattern = self.line_pattern.get(&name).cloned().unwrap_or_default();
                (name, pattern)
            }
        };
        let lineweight = match e.graphic.lineweight() {
            LINEWEIGHT_BYLAYER => self.layer(&resolved).lineweight,
            LINEWEIGHT_BYBLOCK => self.block_references.last().map_or(0.25, |b| b.lineweight),
            LINEWEIGHT_DEFAULT => 0.25,
            w => w as f64 / 100.0,
        };
        let lineweight = vecscribe_geometry::python::max(0.01, lineweight);
        let Some(scale) = self.linetype_scale else {
            return Err(Error::Draw("TypeError".to_owned(), "can't multiply sequence by non-int of type 'float'".to_owned()));
        };
        let linetype_scale = e.graphic.ltscale() * scale;
        let invisible = e.graphic.invisible() != 0;
        let is_visible = match &e.data {
            Data::Insert(_) => !invisible,
            Data::Solid { invisible_edges, .. } if e.kind == "3DFACE" => (0..4).any(|i| invisible_edges & (1 << i) == 0),
            _ => {
                if self.layers.get(&resolved).is_some_and(|l| !l.is_visible) {
                    false
                } else if e.kind == "ATTRIB" {
                    let flags = if let Data::Text(t) = &e.data { t.flags } else { 0 };
                    !invisible && flags & 1 == 0
                } else {
                    !invisible
                }
            }
        };
        let filling = match &e.data {
            Data::Hatch(h) => Some(h.solid_fill == 0),
            _ => None,
        };
        Ok(Properties { layer, linetype_name, linetype_pattern, linetype_scale, lineweight, is_visible, filling })
    }
}

/// Draws a document on a backend.
pub struct Frontend<'a, B: Backend> {
    pub(crate) doc: &'a Doc,
    ctx: Context,
    backend: &'a mut B,
    /// Millimetres in a unit of the drawing.
    k: f64,
    /// The dashes of the line being drawn, in millimetres.
    dashes: Vec<f64>,
    /// The `random` of Python, which moves the lines of hatch patterns a little.
    random: PythonRandom,
    /// How many blocks the entity being drawn is inside.
    depth: usize,
}

/// The blocks one inside another Python draws before its `RecursionError`.
const DEPTH: usize = 197;

impl<'a, B: Backend> Frontend<'a, B> {
    /// A frontend whose `random` is seeded with 0.
    pub fn new(doc: &'a Doc, backend: &'a mut B, k: f64) -> Self {
        Self { doc, ctx: Context::new(doc), backend, k, dashes: Vec::new(), random: PythonRandom::new(0), depth: 0 }
    }

    /// The frontend with the state of `random` Python has when it draws.
    #[must_use]
    pub fn with_random(mut self, random: PythonRandom) -> Self {
        self.random = random;
        self
    }

    /// The state of `random` after the drawing.
    #[must_use]
    pub fn random(&self) -> &PythonRandom {
        &self.random
    }

    fn at(&self, p: Vec3) -> Point {
        Point::new(p.x * self.k, -p.y * self.k)
    }

    /// `draw_layout`: the entities of the layout VecScribe draws (the model, or else the first layout on paper with
    /// entities).
    ///
    /// # Errors
    /// What stops the drawing.
    pub fn draw(&mut self) -> Result<(), Error> {
        // `UniversalFrontend.__init__`: `config.pdsize <= 0`
        if let Err(kind) = self.ctx.pdsize {
            return Err(Error::Draw(
                "TypeError".to_owned(),
                format!("'<=' not supported between instances of '{kind}' and 'int'"),
            ));
        }
        let doc = self.doc;
        let mut entities: &[Entity] = &doc.modelspace;
        if entities.is_empty() {
            let mut layouts: Vec<&[Entity]> = Vec::new();
            for name in &doc.layouts {
                if key(name) == "*paper_space" {
                    layouts.push(&doc.paperspace);
                } else if let Some(b) = doc.block(name) {
                    layouts.push(&b.entities);
                }
            }
            if doc.layouts.is_empty() {
                layouts.push(&doc.paperspace);
            }
            if let Some(found) = layouts.into_iter().find(|l| !l.is_empty()) {
                entities = found;
            }
        }
        self.draw_entities(entities)
    }

    fn draw_entities(&mut self, entities: &[Entity]) -> Result<(), Error> {
        for e in entities {
            self.draw_one(e)?;
        }
        Ok(())
    }

    /// An entity of `_draw_entities`: its properties resolved, drawn if it is seen.
    pub(crate) fn draw_one(&mut self, e: &Entity) -> Result<(), Error> {
        if e.kind == "VIEWPORT" {
            // viewports show the model, and a layout on paper is drawn only when the model is empty
            return Ok(());
        }
        let properties = self.ctx.resolve_all(e)?;
        if properties.is_visible { self.draw_entity(e, properties) } else { Ok(()) }
    }

    /// `draw_composite_entity` of an INSERT: its block where it is placed, then its attributes.
    fn draw_insert_entity(&mut self, ins: &Insert, properties: Properties) -> Result<(), Error> {
        self.ctx.block_references.push(properties);
        let result = if transform::mcount(ins) > 1 {
            transform::multi_insert(ins).iter().try_for_each(|v| self.draw_insert(v))
        } else {
            self.draw_insert(ins)
        };
        // an exception leaves the state as it is
        result?;
        self.ctx.block_references.pop();
        Ok(())
    }

    fn draw_insert(&mut self, ins: &Insert) -> Result<(), Error> {
        self.block_reference(ins, &[])?;
        // the attributes are placed already, and drawn last
        self.draw_entities(&ins.attribs)
    }

    /// Draws the content of a block, unless it is too deep: a block may be in itself.
    pub(crate) fn inside(&mut self, draw: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        if self.depth == DEPTH {
            return Err(Error::Draw("RecursionError".to_owned(), "maximum recursion depth exceeded".to_owned()));
        }
        self.depth += 1;
        let result = draw(self);
        self.depth -= 1;
        result
    }

    /// `virtual_block_reference_entities`: the content of the block of `ins`, each entity placed by the INSERT and then
    /// by the `outer` transformations, as it comes.
    fn block_reference(&mut self, ins: &Insert, outer: &[Matrix44]) -> Result<(), Error> {
        let doc = self.doc;
        // `Insert.matrix44`: `block_layout.block.dxf.base_point` of a `BLOCK` the auditor destroyed
        if doc.block(&ins.name).is_some_and(|b| b.headless) {
            return Err(Error::Draw("AttributeError".to_owned(), "'Block' object has no attribute 'dxf'".to_owned()));
        }
        let m = transform::insert_matrix(doc, ins);
        let Some(block) = doc.block(&ins.name) else {
            return Err(Error::Draw(
                "DXFStructureError".to_owned(),
                format!("Required block definition for \"{}\" does not exist.", ins.name),
            ));
        };
        let mut ms = Vec::with_capacity(outer.len() + 1);
        ms.push(m);
        ms.extend_from_slice(outer);
        self.inside(|this| {
            for e in block.entities.iter().filter(|e| e.kind != "ATTDEF") {
                if not_copied(e).is_some() {
                    this.emit_uncopied(e, &ms)?;
                    continue;
                }
                let copy = this.copy_entity(e)?;
                this.emit(copy, &ms)?;
            }
            Ok(())
        })
    }

    /// An entity of a block through the transformations of the generators of ezdxf, then drawn.
    pub(crate) fn emit(&mut self, mut e: Entity, ms: &[Matrix44]) -> Result<(), Error> {
        let Some((m, rest)) = ms.split_first() else {
            return self.draw_one(&e);
        };
        match transform::transform(&mut e, m) {
            Ok(()) => self.emit(e, rest),
            Err(TransformError::NotImplemented) => Ok(()),
            Err(TransformError::NonUniformScaling) => match &e.data {
                Data::Circle { radius, .. } | Data::Arc { radius, .. } if radius.abs() <= 1e-12 => Ok(()),
                Data::Circle { .. } | Data::Arc { .. } => {
                    // `Ellipse.from_arc(entity).transform(m)`
                    let mut ellipse = e.clone();
                    ellipse.kind = "ELLIPSE".to_owned();
                    ellipse.data = transform::ellipse_of_arc(&e.data).map_err(transform_error)?;
                    transform::transform(&mut ellipse, m).map_err(transform_error)?;
                    self.emit(ellipse, rest)
                }
                Data::LwPolyline { .. } | Data::Polyline { .. } => {
                    // `transform(entity.virtual_entities())`: its lines and arcs, each through the same transformations
                    for part in transform::virtual_polyline_entities(&e).map_err(transform_error)? {
                        self.emit(part, ms)?;
                    }
                    Ok(())
                }
                _ => Ok(()),
            },
            Err(TransformError::InsertTransformation) => match &e.data {
                Data::Insert(ins) => self.block_reference(ins, ms),
                _ => Ok(()),
            },
            Err(TransformError::Fail(name, message)) => Err(Error::Draw(name, message)),
        }
    }

    /// `draw_hatch_entity`: the lines of its pattern, or the filling of its loops for a solid hatch and for a pattern
    /// of lines too narrow.
    fn draw_hatch_entity(&mut self, h: &Hatch, properties: &Properties) -> Result<(), Error> {
        let Some(pattern) = properties.filling else { return Ok(()) };
        let fail = |(name, message): (String, String)| Error::Draw(name, message);
        let ocs = Ocs::new(h.extrusion);
        if pattern {
            let loops = hatch::loops(h, None, true).map_err(fail)?;
            if self.draw_hatch_pattern(h, &loops, properties)? {
                return Ok(());
            }
            // the loops just made fill it, as they are in its OCS: ezdxf takes them for those of an MPOLYGON
            return self.draw_filled_paths(&loops);
        }
        let loops = hatch::loops(h, Some(&ocs), false).map_err(fail)?;
        // `ignore_text_boxes`
        let loops: Vec<Path> = loops.into_iter().filter(|p| !p.user_data.is_some_and(|u| u.textbox)).collect();
        self.draw_filled_paths(&loops)
    }

    /// `draw_hatch_pattern`: the lines of the pattern inside the loops; `false` when they are too narrow to be drawn.
    pub(crate) fn draw_hatch_pattern(&mut self, h: &Hatch, loops: &[Path], properties: &Properties) -> Result<bool, Error> {
        let Some(jiggle) = hatch::jiggle(h, &mut self.random) else { return Ok(true) };
        let ocs = Ocs::new(h.extrusion);
        // `draw_solid_lines`: no dashes of a line type
        let elevation = h.elevation.z;
        let wcs = |v: Vec2| if ocs.transform { ocs.to_wcs(Vec3::new(v.x, v.y, elevation)) } else { v.vec3() };
        let lineweight = properties.lineweight;
        let drawn = hatch::pattern_lines(h, loops, jiggle, |s, e| {
            let points = vec![self.at(wcs(s)), self.at(wcs(e))];
            self.backend.add(points, lineweight, Vec::new())
        });
        match drawn {
            Ok(()) => Ok(true),
            Err(Stop::Dense) => Ok(false),
            Err(Stop::Fail((name, message))) => Err(Error::Draw(name, message)),
            Err(Stop::Emit(e)) => Err(e),
        }
    }

    /// `draw_wipeout_entity`: its area filled, in the colour of the background, which the sheet does not keep.
    fn draw_wipeout_entity(&mut self, w: &Wipeout) -> Result<(), Error> {
        let points = wipeout_boundary(w).map_err(|(name, message)| Error::Draw(name, message))?;
        self.draw_filled_polygon(&points)
    }

    /// `draw_composite_entity` of a LEADER: the entities of `ezdxf.render.leader`, each drawn as it comes, an arrow of
    /// a block as the content of that block in its place.
    fn draw_leader(&mut self, e: &Entity, l: &Leader) -> Result<(), Error> {
        let parts = leader::virtual_entities(self.doc, e, l).map_err(|(name, message)| Error::Draw(name, message))?;
        for part in parts {
            match part {
                leader::Part::Entity(v) => self.draw_one(&v)?,
                leader::Part::Insert(ins) => self.block_reference(&ins, &[])?,
            }
        }
        Ok(())
    }

    /// What `Dimension.__virtual_entities__` draws: the OCS of the dimension, the height of its text, the move to its
    /// insertion point, and the entities of its block, or those a copy of it took along.
    fn dimension_source(&self, d: &Dimension) -> Result<(Ocs, f64, Option<Matrix44>, Vec<Entity>), Error> {
        let ocs = Ocs::new(d.extrusion);
        let elevation = d
            .text_midpoint
            .ok_or_else(|| Error::Draw("AttributeError".to_owned(), "'NoneType' object has no attribute 'z'".to_owned()))?
            .z;
        let m = d.insert.filter(|i| !i.is_null()).map(|i| {
            let i = ocs.to_wcs(i);
            Matrix44::translate(i.x, i.y, i.z)
        });
        let mut source = match &d.content {
            Some(content) => content.clone(),
            None => self.doc.block(d.geometry.as_deref().unwrap_or("*")).map(|b| b.entities.clone()).unwrap_or_default(),
        };
        // what ezdxf only stores it cannot copy
        source.retain(|e| not_copied(e).is_none());
        Ok((ocs, elevation, m, source))
    }

    /// An entity of a dimension in its place: a copy moved out of the OCS of the dimension and to its insertion point.
    fn dimension_part(e: &Entity, ocs: &Ocs, elevation: f64, m: Option<&Matrix44>) -> Result<Entity, Error> {
        let mut copy = e.clone();
        if ocs.transform {
            dimension_ocs_to_wcs(&mut copy, ocs, elevation)?;
        }
        if let Some(m) = m {
            match transform::transform(&mut copy, m) {
                Ok(()) => {}
                Err(TransformError::Fail(name, message)) => return Err(Error::Draw(name, message)),
                Err(_) => return Err(not_ported("a dimension of this kind")),
            }
        }
        Ok(copy)
    }

    /// `Dimension.__virtual_entities__`: the content of its block, in its place, each drawn as it comes.
    fn draw_dimension(&mut self, d: &Dimension) -> Result<(), Error> {
        let (ocs, elevation, m, source) = self.dimension_source(d)?;
        self.inside(|this| {
            for e in &source {
                let part = Self::dimension_part(e, &ocs, elevation, m.as_ref())?;
                this.draw_one(&part)?;
            }
            Ok(())
        })
    }

    /// `entity.copy()` of an entity of a block: a DIMENSION takes its entities along, in place, for it cannot share
    /// its block (`Dimension.copy_data`).
    pub(crate) fn copy_entity(&self, e: &Entity) -> Result<Entity, Error> {
        let mut copy = e.clone();
        if let Data::Dimension(d) = &e.data {
            let taken = d.content.as_ref().is_some_and(|c| !c.is_empty());
            let content = if taken {
                d.content.clone().unwrap_or_default()
            } else {
                let (ocs, elevation, m, source) = self.dimension_source(d)?;
                source.iter().map(|x| Self::dimension_part(x, &ocs, elevation, m.as_ref())).collect::<Result<Vec<_>, _>>()?
            };
            if let Data::Dimension(c) = &mut copy.data {
                if !taken {
                    // the entities are already at the insertion point
                    c.insert = None;
                }
                c.content = Some(content);
                c.geometry = None;
            }
        }
        Ok(copy)
    }

    fn draw_entity(&mut self, e: &Entity, properties: Properties) -> Result<(), Error> {
        match &e.data {
            Data::Line { start, end, .. } => self.draw_line(*start, *end, &properties),
            Data::Circle { .. } | Data::Arc { .. } | Data::Ellipse { .. } | Data::Spline(_) => {
                let path = self.curve_path(e)?;
                self.draw_path(&path, &properties)
            }
            Data::Point { location, .. } => self.draw_point_entity(e, *location, &properties),
            Data::Solid { vtx, extrusion, invisible_edges, .. } => {
                if e.kind == "3DFACE" {
                    let points = [vtx[0], vtx[1], vtx[2], vtx[3], vtx[0]];
                    let visible: Vec<bool> = (0..4).map(|i| invisible_edges & (1 << i) == 0).collect();
                    if visible.iter().all(|v| *v) {
                        return self.draw_path(&from_vertices(&points, false), &properties);
                    }
                    for i in 0..4 {
                        if visible[i] {
                            self.draw_line(points[i], points[i + 1], &properties)?;
                        }
                    }
                    Ok(())
                } else {
                    let ocs = Ocs::new(*extrusion);
                    let points: Vec<Vec3> = solid_vertices(vtx).into_iter().map(|v| ocs.to_wcs(v)).collect();
                    self.draw_filled_polygon(&points)
                }
            }
            Data::LwPolyline { .. } | Data::Polyline { .. } => self.draw_polyline_entity(e, &properties),
            Data::XLine { start, unit_vector } => {
                // `infinite_line_length` of the configuration: 20 units
                let delta = *unit_vector * 20.0;
                if e.kind == "XLINE" {
                    let half = delta * 0.5;
                    self.draw_line(*start - half, *start + half, &properties)
                } else {
                    self.draw_line(*start, *start + delta, &properties)
                }
            }
            Data::Viewport | Data::Undrawn(_) | Data::Other => Ok(()),
            Data::Mesh(mesh) => self.draw_mesh(mesh, &properties),
            Data::MLine(mline) => self.draw_composite(mline.virtual_entities(self.doc, &e.graphic)),
            Data::Ole2Frame(corners) => self.draw_filled_polygon(&ole_frame_corners(*corners)),
            Data::Table { geometry, insert, .. } => proxy_errors_passed(self.draw_table(geometry, *insert)),
            Data::Proxy { graphic, .. } => proxy_errors_passed(self.draw_proxy(graphic)),
            Data::Text(t) => self.draw_text_entity(e, t, &properties),
            Data::MText(m) => self.draw_mtext_entity(m, e.graphic.color(), false, &properties),
            Data::Hatch(h) if e.kind == "MPOLYGON" => self.draw_mpolygon(h, &properties),
            Data::Hatch(h) => self.draw_hatch_entity(h, &properties),
            Data::Insert(ins) => self.draw_insert_entity(ins, properties),
            Data::Dimension(d) => proxy_errors_passed(self.draw_dimension(d)),
            Data::Leader(l) => proxy_errors_passed(self.draw_leader(e, l)),
            Data::Wipeout(w) => self.draw_wipeout_entity(w),
        }
    }

    /// `make_path` of a curve.
    fn curve_path(&self, e: &Entity) -> Result<Path, Error> {
        let mut path = Path::default();
        match &e.data {
            Data::Circle { center, radius, extrusion } => {
                let radius = radius.abs();
                if radius > 1e-12
                    && let Some(el) = ConstructionEllipse::from_arc(*center, radius, *extrusion, 0.0, 360.0)
                {
                    add_ellipse(&mut path, &el, 1).map_err(raised)?;
                }
            }
            Data::Arc { center, radius, start_angle, end_angle, extrusion } => {
                let radius = radius.abs();
                if radius > 1e-12
                    && let Some(el) = ConstructionEllipse::from_arc(*center, radius, *extrusion, *start_angle, *end_angle)
                {
                    add_ellipse(&mut path, &el, 1).map_err(raised)?;
                }
            }
            Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion } => {
                let Some(el) = ConstructionEllipse::new(*center, *major_axis, *extrusion, *ratio, *start_param, *end_param, true)
                else {
                    return Err(Error::Draw("ValueError".to_owned(), "Invalid major axis (null vector).".to_owned()));
                };
                add_ellipse(&mut path, &el, 1).map_err(raised)?;
            }
            Data::Spline(sp) => return spline::spline_path(sp).map_err(|(name, message)| Error::Draw(name, message)),
            _ => return Err(not_ported(&e.kind)),
        }
        Ok(path)
    }

    fn draw_point_entity(&mut self, e: &Entity, location: Vec3, properties: &Properties) -> Result<(), Error> {
        if properties.layer.to_lowercase() == "defpoints" {
            // show_defpoints is off
            return Ok(());
        }
        let pdmode = match self.ctx.pdmode {
            Ok(0) => return self.draw_point(location),
            Ok(pdmode) => pdmode,
            // `pdmode & 32`, before anything that can fail
            Err(kind) => {
                return Err(Error::Draw(
                    "TypeError".to_owned(),
                    format!("unsupported operand type(s) for &: '{kind}' and 'int'"),
                ));
            }
        };
        let pdsize = self.ctx.pdsize.unwrap_or(1.0);
        let Data::Point { angle, .. } = e.data else { return Ok(()) };
        // `Point.virtual_entities(pdsize, pdmode)`: all made before any is drawn
        let parts = point_entities(e, location, angle, pdsize, pdmode)?;
        for part in parts {
            match part.data {
                Data::Line { start, end, .. } => {
                    if start.isclose(end, 1e-9, 1e-12) {
                        self.draw_point(start)?;
                    } else {
                        self.draw_line(start, end, properties)?;
                    }
                }
                _ => {
                    let path = self.curve_path(&part)?;
                    self.draw_path(&path, properties)?;
                }
            }
        }
        Ok(())
    }

    fn draw_polyline_entity(&mut self, e: &Entity, properties: &Properties) -> Result<(), Error> {
        let mut path = Path::default();
        match &e.data {
            Data::LwPolyline { points, flags, const_width, elevation, extrusion } => {
                let has_width = match const_width {
                    Some(w) => *w != 0.0,
                    None => points.iter().any(|p| p[2] != 0.0 || p[3] != 0.0),
                };
                if has_width {
                    let width = const_width.unwrap_or(0.0);
                    let points = points
                        .iter()
                        .map(|p| {
                            let (sw, ew) = if width == 0.0 { (p[2], p[3]) } else { (width, width) };
                            (Vec2::new(p[0], p[1]), sw, ew, p[4])
                        })
                        .collect();
                    return self.draw_trace(points, flags & 1 != 0, *extrusion, *elevation);
                }
                let xyb: Vec<(f64, f64, f64)> = points.iter().map(|p| (p[0], p[1], p[4])).collect();
                add_2d_polyline(&mut path, &xyb, flags & 1 != 0, &Ocs::new(*extrusion), *elevation, 1).map_err(raised)?;
            }
            Data::Polyline { flags, elevation, extrusion, vertices, m_count, n_count, .. } => {
                if flags & (16 | 64) != 0 {
                    // `MeshBuilder.from_polyface`, all faces made before any is drawn
                    let faces = mesh_faces(*flags, vertices, *m_count, *n_count)?;
                    for face in faces {
                        self.draw_path(&from_vertices(&face, true), properties)?;
                    }
                    return Ok(());
                }
                let drawn = |v: &&crate::doc::Vertex| flags & 8 != 0 || !polyline_has_width(e) || v.flags & (1 | 16) == 0;
                if let Some(v) = vertices.iter().filter(drawn).find(|v| !v.placed) {
                    place(v)?;
                }
                if flags & 8 == 0 && polyline_has_width(e) {
                    let Data::Polyline { start_width, end_width, .. } = &e.data else { return Ok(()) };
                    let points = vertices
                        .iter()
                        .filter(|v| v.flags & (1 | 16) == 0)
                        .map(|v| {
                            let sw = if v.start_width_set { v.start_width } else { *start_width };
                            let ew = if v.end_width_set { v.end_width } else { *end_width };
                            (Vec2::new(v.location.x, v.location.y), sw, ew, v.bulge)
                        })
                        .collect();
                    let elevation = elevation.map_or(0.0, |e| e.z);
                    return self.draw_trace(points, flags & 1 != 0, *extrusion, elevation);
                }
                if !vertices.is_empty() {
                    let closed = flags & 1 != 0;
                    if flags & 8 != 0 {
                        let points: Vec<Vec3> = vertices.iter().map(|v| v.location).collect();
                        path = from_vertices(&points, closed);
                    } else {
                        let xyb: Vec<(f64, f64, f64)> = vertices.iter().map(|v| (v.location.x, v.location.y, v.bulge)).collect();
                        let elevation = elevation.unwrap_or(vertices[0].location).z;
                        add_2d_polyline(&mut path, &xyb, closed, &Ocs::new(*extrusion), elevation, 1).map_err(raised)?;
                    }
                }
            }
            _ => {}
        }
        if path.is_empty() {
            return Ok(());
        }
        self.draw_path(&path, properties)
    }

    /// A polyline with widths: the polygons of `TraceBuilder`, filled.
    fn draw_trace(
        &mut self,
        points: Vec<(Vec2, f64, f64, f64)>,
        closed: bool,
        extrusion: Vec3,
        elevation: f64,
    ) -> Result<(), Error> {
        let ocs = Ocs::new(extrusion);
        let polygons = trace::polygons(points, closed, 64).map_err(|m| Error::Draw("IndexError".to_owned(), m))?;
        for polygon in polygons {
            if polygon.len() < 3 {
                continue;
            }
            let points: Vec<Vec3> = polygon
                .iter()
                .map(|v| if ocs.transform { ocs.to_wcs(Vec3::new(v.x, v.y, elevation)) } else { v.vec3() })
                .collect();
            self.draw_filled_polygon(&points)?;
        }
        Ok(())
    }

    /// `draw_text_entity` of TEXT, ATTRIB and ATTDEF.
    fn draw_text_entity(&mut self, e: &Entity, t: &Text, properties: &Properties) -> Result<(), Error> {
        if t.height < 1e-9 {
            return Ok(());
        }
        if let Some(m) = &t.embedded_mtext {
            mtext::check_embedded(m).map_err(|(name, message)| Error::Draw(name, message))?;
            return self.draw_mtext_entity(m, e.graphic.color(), true, properties);
        }
        if text::is_spatial(t.extrusion) {
            return Ok(());
        }
        let (line, transform, cap_height) =
            text::text_chunks(t, e.kind == "ATTDEF").map_err(|m| Error::Draw("TypeError".to_owned(), m))?;
        self.draw_text(&line, &transform, cap_height, false, properties)
    }

    /// `draw_mtext_entity`, of one that belongs to no document, too: the MTEXT of an ATTRIB.
    fn draw_mtext_entity(&mut self, m: &MText, color: i64, virtual_one: bool, properties: &Properties) -> Result<(), Error> {
        if text::is_spatial(m.extrusion) {
            return Ok(());
        }
        let doc = self.doc;
        let style = if virtual_one { None } else { doc.style(m.style.as_deref().unwrap_or("Standard")) };
        // `is_complex_mtext`: with columns, codes of formatting, or a style that stretches or slants letters
        if m.columns.is_some() || mtext::has_codes(&m.text) || style.is_some_and(|s| s.width != 1.0 || s.oblique != 0.0) {
            return self.draw_complex_mtext(m, color, style, properties);
        }
        let (chunks, cap_height) = text::mtext_chunks(m).map_err(|k| Error::Draw("KeyError".to_owned(), k))?;
        for (line, transform) in chunks {
            self.draw_text(&line, &transform, cap_height, true, properties)?;
        }
        Ok(())
    }

    /// `draw_complex_mtext`: one that cannot be laid out is left out.
    fn draw_complex_mtext(&mut self, m: &MText, color: i64, style: Option<&Style>, properties: &Properties) -> Result<(), Error> {
        let drawn = match mtext::draw(m, color, style) {
            Ok(drawn) => drawn,
            Err(mtext::Stop::Layout) => return Ok(()),
            Err(mtext::Stop::Fail((name, message))) => return Err(Error::Draw(name, message)),
        };
        for part in drawn {
            match part {
                Draw::Text { text, .. } if text.contains('\n') => {
                    return Err(Error::Draw("AssertionError".to_owned(), "not a single line of text".to_owned()));
                }
                Draw::Text { text, transform, cap_height } => self.draw_text(&text, &transform, cap_height, false, properties)?,
                Draw::Line(start, end) => self.draw_line(start, end, properties)?,
                Draw::Fill(points) => self.draw_filled_polygon(&points)?,
            }
        }
        Ok(())
    }

    // ---- the pipeline and the collector of VecScribe ---- //

    /// `draw_text` of VecScribe: its own letters, squeezed into the room ezdxf left for them.
    fn draw_text(
        &mut self,
        line: &str,
        transform: &Matrix44,
        cap_height: f64,
        mtext: bool,
        _properties: &Properties,
    ) -> Result<(), Error> {
        let line = text::prepare_string_for_rendering(line, mtext);
        if text::is_blank(&line) {
            return Ok(());
        }
        let own = (self.backend.text_width(&line) + GAP / self.backend.cap()) * cap_height;
        let real = text::line_width(&line, cap_height).unwrap_or(0.0);
        let squeeze = if own > 0.0 && real > 0.0 { python::min(python::max(real / own, 0.6), 1.5) } else { 1.0 };
        let k = self.k;
        let place = |x: f64, y: f64| {
            let p = transform.transform(Vec3::new(x * cap_height * squeeze, y * cap_height, 0.0));
            Point::new(p.x * k, -p.y * k)
        };
        self.backend.text(&line, &place)
    }

    /// The dashes of the line type of an entity, in millimetres (only for lines and paths).
    fn linetype(&mut self, properties: &Properties) {
        let size = properties.linetype_scale * 1.0 * self.k;
        let pattern = &properties.linetype_pattern;
        self.dashes = pattern[..pattern.len() / 2 * 2].iter().map(|v| v.abs() * size).collect();
    }

    fn draw_line(&mut self, start: Vec3, end: Vec3, properties: &Properties) -> Result<(), Error> {
        self.linetype(properties);
        let points = vec![self.at(start.with_z(0.0)), self.at(end.with_z(0.0))];
        let dashes = std::mem::take(&mut self.dashes);
        self.backend.add(points, properties.lineweight, dashes)
    }

    fn draw_point(&mut self, pos: Vec3) -> Result<(), Error> {
        let p = self.at(pos);
        self.backend.add(vec![p], 0.0, Vec::new())
    }

    pub(crate) fn draw_path(&mut self, path: &Path, properties: &Properties) -> Result<(), Error> {
        self.linetype(properties);
        let flat = path.flat().flattening(FLAT / self.k, 4).map_err(flattening_error)?;
        let points: Vec<Point> = flat.into_iter().map(|p| self.at(p)).collect();
        let dashes = std::mem::take(&mut self.dashes);
        self.backend.add(points, properties.lineweight, dashes)
    }

    /// `draw_filled_paths`: one filling of all the loops, nothing for none.
    pub(crate) fn draw_filled_paths(&mut self, paths: &[Path]) -> Result<(), Error> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut loops: Vec<Vec<Point>> = Vec::with_capacity(paths.len());
        for p in paths {
            let flat = p.flat().flattening(FLAT / self.k, 4).map_err(flattening_error)?;
            loops.push(flat.into_iter().map(|v| self.at(v)).collect());
        }
        self.backend.fill(loops)
    }

    pub(crate) fn draw_filled_polygon(&mut self, points: &[Vec3]) -> Result<(), Error> {
        if points.is_empty() {
            return Ok(());
        }
        let points: Vec<Point> = points.iter().map(|p| self.at(*p)).collect();
        self.backend.fill(vec![points])
    }
}

/// The place of a VERTEX.
///
/// # Errors
/// The `TypeError` of `Vec3(None)` for a VERTEX without a place.
fn place(v: &crate::doc::Vertex) -> Result<Vec3, Error> {
    if v.placed {
        Ok(v.location)
    } else {
        Err(Error::Draw("TypeError".to_owned(), "object of type 'NoneType' has no len()".to_owned()))
    }
}

/// The faces of a POLYFACE or a polygon mesh, as `MeshBuilder.from_polyface` makes them: of all the faces of a
/// polyface; of the quadrilaterals between the rows and columns of a mesh, open in both directions.
///
/// # Errors
/// As ezdxf raises: a POLYLINE loaded as another class has not the methods asked; a face of a vertex it has not
/// fails at the index; a mesh of fewer vertices than its rows and columns stops the iteration.
fn mesh_faces(flags: i64, vertices: &[crate::doc::Vertex], m_count: i64, n_count: i64) -> Result<Vec<Vec<Vec3>>, Error> {
    // the class of ezdxf the POLYLINE was loaded as
    let class = if flags & 8 != 0 {
        "Polyline"
    } else if flags & 16 != 0 {
        "Polymesh"
    } else {
        "Polyface"
    };
    let missing = |name: &str| Error::Draw("AttributeError".to_owned(), format!("'{class}' object has no attribute '{name}'"));
    let mut faces = Vec::new();
    if flags & 64 != 0 {
        if class != "Polyface" {
            return Err(missing("indexed_faces"));
        }
        let (points, records): (Vec<_>, Vec<_>) = vertices.iter().partition(|v| v.flags & 192 == 192);
        for record in records {
            let face = record
                .indices
                .iter()
                .filter(|&&i| i != 0)
                .map(|&i| {
                    usize::try_from(i.unsigned_abs() - 1)
                        .ok()
                        .and_then(|i| points.get(i))
                        .ok_or_else(|| Error::Draw("IndexError".to_owned(), "list index out of range".to_owned()))
                        .and_then(|v| place(v))
                })
                .collect::<Result<Vec<_>, _>>()?;
            faces.push(face);
        }
    } else {
        if class != "Polymesh" {
            return Err(missing("get_mesh_vertex_cache"));
        }
        let (rows, columns) = (usize::try_from(m_count).unwrap_or(0), usize::try_from(n_count).unwrap_or(0));
        if rows * columns > vertices.len() {
            return Err(Error::Draw("StopIteration".to_owned(), String::new()));
        }
        let at = |m: usize, n: usize| place(&vertices[m * columns + n]);
        for m in 0..rows.saturating_sub(1) {
            for n in 0..columns.saturating_sub(1) {
                faces.push(vec![at(m, n)?, at(m, n + 1)?, at(m + 1, n + 1)?, at(m + 1, n)?]);
            }
        }
    }
    Ok(faces)
}

/// `ezdxf.render.point.virtual_entities(point, pdsize, pdmode)`: the LINEs and the CIRCLE of a point of a style.
///
/// # Errors
/// `DXFValueError` of ezdxf for a transparency it does not take.
fn point_entities(e: &Entity, center: Vec3, angle: f64, pdsize: f64, pdmode: i64) -> Result<Vec<Entity>, Error> {
    use crate::math::{NULLVEC, X_AXIS, Y_AXIS, Z_AXIS};
    // the UCS of the point, its angle clockwise: `UCS(origin, ux, uz).rotate_local_z(radians(-angle))`
    let t = Matrix44::axis_rotate(Z_AXIS, -angle * crate::math::DEG2RAD);
    let ux = t.transform(X_AXIS).normalize(1.0);
    let uy = t.transform(Y_AXIS).normalize(1.0);
    let ucs = Matrix44::ucs(ux, uy, Z_AXIS, center);
    let g = &e.graphic;
    let graphic = crate::doc::Graphic {
        layer: g.layer.clone(),
        linetype: g.linetype.clone(),
        color: g.color,
        paperspace: None,
        lineweight: g.lineweight,
        ltscale: g.ltscale.map(|s| if s > 0.0 { s } else { 1.0 }),
        invisible: None,
        true_color: g.true_color,
        transparency: g.transparency,
    };
    let made = |kind: &str, data: Data| -> Result<Entity, Error> {
        if let Some(t) = graphic.transparency
            && t != 0x0100_0000
            && t & 0x0200_0000 == 0
        {
            return Err(Error::Draw(
                "DXFValueError".to_owned(),
                format!("Invalid value {t} for attribute \"transparency\" in entity {kind}(#None)."),
            ));
        }
        Ok(Entity {
            kind: kind.to_owned(),
            handle: String::new(),
            owner: String::new(),
            graphic: graphic.clone(),
            data,
            xdata: Vec::new(),
        })
    };
    let line = |s: Vec3, e: Vec3| made("LINE", Data::Line { start: ucs.transform(s), end: ucs.transform(e), extrusion: Z_AXIS });
    let symmetrical = |offset: Vec3| line(-offset, offset);
    let radius = pdsize * 0.5;
    let mut out = Vec::new();
    match pdmode & 7 {
        0 => out.push(symmetrical(NULLVEC)?),
        2 => {
            out.push(symmetrical(Vec3::new(pdsize, 0.0, 0.0))?);
            out.push(symmetrical(Vec3::new(0.0, pdsize, 0.0))?);
        }
        3 => {
            out.push(symmetrical(Vec3::new(pdsize, pdsize, 0.0))?);
            out.push(symmetrical(Vec3::new(pdsize, -pdsize, 0.0))?);
        }
        4 => out.push(line(NULLVEC, Vec3::new(0.0, radius, 0.0))?),
        _ => {}
    }
    if pdmode & 64 != 0 {
        let (x1, x2, y1, y2) = (-radius, radius, -radius, radius);
        out.push(line(Vec3::new(x1, y1, 0.0), Vec3::new(x2, y1, 0.0))?);
        out.push(line(Vec3::new(x2, y1, 0.0), Vec3::new(x2, y2, 0.0))?);
        out.push(line(Vec3::new(x2, y2, 0.0), Vec3::new(x1, y2, 0.0))?);
        out.push(line(Vec3::new(x1, y2, 0.0), Vec3::new(x1, y1, 0.0))?);
    }
    if pdmode & 32 != 0 {
        out.push(made("CIRCLE", Data::Circle { center, radius, extrusion: Z_AXIS })?);
    }
    Ok(out)
}

/// What stops the drawing of a transformation that should not fail.
fn transform_error(e: TransformError) -> Error {
    match e {
        TransformError::Fail(name, message) => Error::Draw(name, message),
        other => Error::Draw("RuntimeError".to_owned(), format!("{other:?}")),
    }
}

/// `Wipeout.boundary_path_wcs()`: the corners of the area, the first again at the end.
///
/// # Errors
/// The exceptions of Python for an attribute the file leaves out.
fn wipeout_boundary(w: &Wipeout) -> Result<Vec<Vec3>, (String, String)> {
    let none = || ("TypeError".to_owned(), "object of type 'NoneType' has no len()".to_owned());
    let u = w.u_pixel.ok_or_else(none)?;
    let v = w.v_pixel.ok_or_else(none)?;
    let insert = w.insert.ok_or_else(none)?;
    let origin = insert + (u * 0.5 - v * 0.5);
    let height =
        w.image_size.ok_or_else(|| ("AttributeError".to_owned(), "'NoneType' object has no attribute 'y'".to_owned()))?.y;
    // `pixel_boundary_path()`: a rectangle of two corners
    let mut path = w.boundary_path.clone().unwrap_or_default();
    if let [p0, p1] = path[..] {
        path = vec![p0, Vec3::new(p1.x, p0.y, 0.0), p1, Vec3::new(p0.x, p1.y, 0.0)];
    }
    if let (Some(&first), Some(&last)) = (path.first(), path.last())
        && !first.vec2().isclose(last.vec2(), 1e-9, 1e-12)
    {
        path.push(first);
    }
    Ok(path.iter().map(|p| origin + u * p.x + v * (height - p.y)).collect())
}

/// `Solid.vertices()`: three corners for a triangle, the last two of four swapped.
fn solid_vertices(vtx: &[Vec3; 4]) -> Vec<Vec3> {
    let mut v = vec![vtx[0], vtx[1], vtx[2]];
    if vtx[3] != vtx[2] {
        v.push(vtx[3]);
    }
    if v.len() > 3 {
        v.swap(2, 3);
    }
    v
}

/// `Polyline.has_width`.
fn polyline_has_width(e: &Entity) -> bool {
    let Data::Polyline { start_width, end_width, vertices, .. } = &e.data else { return false };
    *start_width != 0.0 || *end_width != 0.0 || vertices.iter().any(|v| v.start_width != 0.0 || v.end_width != 0.0)
}

/// `ocs_to_wcs` of `Dimension.__virtual_entities__`: the content of the block of a dimension lies in its OCS, even
/// the entities of world coordinates.
fn dimension_ocs_to_wcs(e: &mut Entity, ocs: &Ocs, elevation: f64) -> Result<(), Error> {
    match &mut e.data {
        Data::Line { start, end, .. } => {
            *start = ocs.to_wcs(start.with_z(elevation));
            *end = ocs.to_wcs(end.with_z(elevation));
        }
        Data::MText(t) => {
            transform::convert_rotation_to_text_direction(t);
            t.extrusion = ocs.uz();
            t.text_direction = Some(ocs.to_wcs(t.text_direction.unwrap_or(crate::math::X_AXIS)));
            t.insert = ocs.to_wcs(t.insert.with_z(elevation));
        }
        Data::Point { location, .. } => *location = ocs.to_wcs(location.with_z(elevation)),
        Data::Insert(ins) => {
            ins.extrusion = ocs.uz();
            ins.insert = ins.insert.with_z(elevation);
        }
        Data::Text(t) => {
            t.extrusion = ocs.uz();
            t.insert = t.insert.with_z(elevation);
        }
        Data::Circle { center, extrusion, .. } | Data::Arc { center, extrusion, .. } => {
            *extrusion = ocs.uz();
            *center = center.with_z(elevation);
        }
        Data::Solid { vtx, extrusion, given, .. } if e.kind != "3DFACE" => {
            *extrusion = ocs.uz();
            for v in vtx.iter_mut() {
                *v = v.with_z(elevation);
            }
            *given = 0b1111;
        }
        Data::LwPolyline { extrusion, .. } | Data::Spline(crate::doc::Spline { extrusion, .. }) => *extrusion = ocs.uz(),
        Data::Hatch(h) => h.extrusion = ocs.uz(),
        Data::Ellipse { center, extrusion, .. } => {
            *extrusion = ocs.uz();
            *center = center.with_z(elevation);
        }
        _ => return Err(not_ported("a dimension out of the plane")),
    }
    Ok(())
}
