//! A DXF document as ezdxf loads it: its header, tables, blocks and the entities of its layouts, each with the
//! attributes ezdxf reads (and the defaults it gives what a file leaves out), after the repairs of its auditor.

use std::collections::HashMap;

use crate::database::{Bound, Database, check_loading, layouts, on_no_layout};
use crate::loader::{Sections, StructureError, TABLE_ORDER, Tag, Tags, Value, header_variables};
use crate::math::{NULLVEC, Vec3, X_AXIS, Z_AXIS};
use crate::mesh::Mesh;
use crate::mline::MLine;
use crate::mtext::{self, Columns};
use crate::objects::Objects;
use crate::path::ConstructionEllipse;
use crate::rare::{self, Undrawn};
use crate::transform::clamp_axis_ratio;

/// `BYLAYER` as a colour.
pub const BYLAYER: i64 = 256;
/// `BYBLOCK` as a colour.
pub const BYBLOCK: i64 = 0;
/// `LINEWEIGHT_BYLAYER`.
pub const LINEWEIGHT_BYLAYER: i64 = -1;
/// `LINEWEIGHT_BYBLOCK`.
pub const LINEWEIGHT_BYBLOCK: i64 = -2;
/// `LINEWEIGHT_DEFAULT`.
pub const LINEWEIGHT_DEFAULT: i64 = -3;

const VALID_LINEWEIGHTS: [i64; 24] =
    [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

/// `validator.fix_lineweight`: a line weight of the DXF, the next one up for one between them.
#[must_use]
pub fn fix_lineweight(w: i64) -> i64 {
    if VALID_LINEWEIGHTS.contains(&w) || (-3..=-1).contains(&w) {
        w
    } else if w < -3 {
        LINEWEIGHT_BYLAYER
    } else if w > 211 {
        211
    } else {
        VALID_LINEWEIGHTS[VALID_LINEWEIGHTS.partition_point(|&v| v <= w).min(VALID_LINEWEIGHTS.len() - 1)]
    }
}

/// The tags of one entity as `ExtendedTags` has them: its subclasses (the first without a marker), and its
/// extended data by application.
#[derive(Debug, Clone, Default)]
pub struct Parts {
    pub subclasses: Vec<Tags>,
    pub xdata: Vec<Tags>,
    /// The embedded objects since R2018, without their marker.
    pub embedded: Vec<Tags>,
    pub r12: bool,
    /// The base class has an extension dictionary that names no one handle.
    pub broken_dictionary: bool,
}

impl Parts {
    pub(crate) fn new(tags: &Tags, r12_doc: bool) -> Self {
        let mut subclasses: Vec<Tags> = vec![Vec::new()];
        let mut xdata: Vec<Tags> = Vec::new();
        let mut embedded: Vec<Tags> = Vec::new();
        let mut in_app_data = false;
        let mut closing = String::new();
        let mut in_xdata = false;
        let mut base = true;
        let mut broken_dictionary = false;
        // the codes of an extension dictionary that is being read
        let mut dictionary: Option<Vec<i32>> = None;
        for tag in tags {
            if !embedded.is_empty() && !in_xdata {
                // the embedded object runs to the extended data
                if tag.code == 1001 {
                    in_xdata = true;
                    xdata.push(vec![tag.clone()]);
                } else if tag.code == 101 && tag.text() == "Embedded Object" {
                    embedded.push(Vec::new());
                } else if let Some(last) = embedded.last_mut() {
                    last.push(tag.clone());
                }
                continue;
            }
            if in_xdata {
                if tag.code == 1001 {
                    xdata.push(vec![tag.clone()]);
                } else if let Some(last) = xdata.last_mut() {
                    last.push(tag.clone());
                }
                continue;
            }
            if base && in_app_data {
                if tag.code == 102 && (tag.text() == "}" || tag.text() == closing) {
                    in_app_data = false;
                    broken_dictionary |= dictionary.take().is_some_and(|codes| codes != [360]);
                } else if let Some(codes) = &mut dictionary {
                    codes.push(tag.code);
                }
                continue;
            }
            if base && tag.code == 102 && tag.text().starts_with('{') {
                in_app_data = true;
                closing = format!("{}}}", &tag.text()[1..]);
                dictionary = (tag.text() == "{ACAD_XDICTIONARY").then(Vec::new);
                continue;
            }
            match tag.code {
                100 => {
                    base = false;
                    subclasses.push(vec![tag.clone()]);
                }
                101 if tag.text() == "Embedded Object" => embedded.push(Vec::new()),
                1001 => {
                    in_xdata = true;
                    xdata.push(vec![tag.clone()]);
                }
                _ => subclasses.last_mut().expect("the base class").push(tag.clone()),
            }
        }
        let r12 = r12_doc || subclasses.len() == 1;
        if r12 && subclasses.len() > 1 {
            let mut flat = subclasses[0].clone();
            for s in &subclasses[1..] {
                flat.extend(s[1..].iter().cloned());
            }
            subclasses = vec![flat];
        }
        if r12_doc {
            embedded.clear();
        }
        Self { subclasses, xdata, embedded, r12, broken_dictionary }
    }

    /// `dxftype()`.
    #[must_use]
    pub fn kind(&self) -> &str {
        self.subclasses[0].first().map_or("", Tag::text)
    }

    /// The tags of all subclasses, as `simple_dxfattribs_loader` reads them.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Tag> {
        self.subclasses.iter().flatten()
    }

    /// The tags of a subclass by its index, as `fast_load_dxfattribs` reads them: all of them in R12; the marker
    /// left out.
    pub(crate) fn sub(&self, index: usize) -> Vec<&Tag> {
        if self.r12 {
            return self.subclasses[0].iter().skip(1).collect();
        }
        match self.subclasses.get(index) {
            Some(tags) => tags.iter().skip(usize::from(tags.first().is_some_and(|t| t.code == 0 || t.code == 100))).collect(),
            None => Vec::new(),
        }
    }

    /// The handle and the owner, as `DXFNamespace` takes them from the base class: each the last one before both are
    /// known.
    pub(crate) fn handles(&self) -> (Option<&Tag>, Option<&Tag>) {
        let code = if self.kind() == "DIMSTYLE" { 105 } else { 5 };
        let (mut handle, mut owner) = (None, None);
        for tag in &self.subclasses[0] {
            if tag.code == code {
                handle = Some(tag);
            } else if tag.code == 330 {
                owner = Some(tag);
            } else {
                continue;
            }
            if handle.is_some_and(|t: &Tag| !t.text().is_empty()) && owner.is_some_and(|t: &Tag| !t.text().is_empty()) {
                break;
            }
        }
        (handle, owner)
    }

    pub(crate) fn handle(&self) -> String {
        self.handles().0.map(|t| t.text().to_owned()).unwrap_or_default()
    }

    fn owner(&self) -> String {
        self.handles().1.map(|t| t.text().to_owned()).unwrap_or_default()
    }

    /// The handle in a message: `None` of Python for none.
    pub(crate) fn shown_handle(&self) -> &str {
        self.handles().0.map_or("None", Tag::text)
    }
}

pub(crate) fn f(t: &Tag) -> f64 {
    t.float().unwrap_or(0.0)
}

pub(crate) fn i(t: &Tag) -> i64 {
    match t.value {
        Value::Int(v) => v,
        Value::Float(v) => v as i64,
        _ => 0,
    }
}

pub(crate) fn p(t: &Tag) -> Vec3 {
    match t.value {
        Value::Point([x, y, z]) => Vec3::new(x, y, z),
        Value::Float(x) => Vec3::new(x, 0.0, 0.0),
        _ => NULLVEC,
    }
}

pub(crate) fn s(t: &Tag) -> String {
    match &t.value {
        Value::Text(v) => v.clone(),
        Value::Int(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        _ => String::new(),
    }
}

/// The graphic attributes every entity has.
#[derive(Debug, Clone, PartialEq)]
pub struct Graphic {
    pub layer: String,
    pub linetype: Option<String>,
    pub color: Option<i64>,
    pub paperspace: Option<i64>,
    pub lineweight: Option<i64>,
    pub ltscale: Option<f64>,
    pub invisible: Option<i64>,
    pub true_color: Option<i64>,
    pub transparency: Option<i64>,
}

impl Default for Graphic {
    fn default() -> Self {
        Self {
            layer: "0".to_owned(),
            linetype: None,
            color: None,
            paperspace: None,
            lineweight: None,
            ltscale: None,
            invisible: None,
            true_color: None,
            transparency: None,
        }
    }
}

impl Graphic {
    /// Sets an attribute by its group code; `false` for a code that is not one of them.
    fn set(&mut self, tag: &Tag) -> bool {
        match tag.code {
            8 => self.layer = s(tag),
            6 => self.linetype = Some(s(tag)),
            62 => self.color = Some(i(tag)),
            67 => self.paperspace = Some(i(tag)),
            370 => self.lineweight = Some(i(tag)),
            48 => self.ltscale = Some(f(tag)),
            60 => self.invisible = Some(i(tag)),
            420 => self.true_color = Some(i(tag)),
            440 => self.transparency = Some(i(tag)),
            430 | 284 | 347 | 348 | 380 | 390 => {}
            _ => return false,
        }
        true
    }

    fn is_set(&self, code: i32) -> bool {
        match code {
            6 => self.linetype.is_some(),
            62 => self.color.is_some(),
            67 => self.paperspace.is_some(),
            370 => self.lineweight.is_some(),
            48 => self.ltscale.is_some(),
            60 => self.invisible.is_some(),
            420 => self.true_color.is_some(),
            440 => self.transparency.is_some(),
            // the layer always has a value: ezdxf sets it from what it finds only where it has none, and it has
            _ => true,
        }
    }

    /// `recover_graphic_attributes`: graphic attributes found among the tags of another subclass.
    pub(crate) fn recover<'a>(&mut self, tags: impl IntoIterator<Item = &'a Tag>) {
        for tag in tags {
            if matches!(tag.code, 8 | 6 | 62 | 67 | 370 | 48 | 60 | 420 | 430 | 440 | 284 | 347 | 348 | 380 | 390)
                && !self.is_set(tag.code)
            {
                self.set(tag);
            }
        }
    }

    /// `linetype`, `BYLAYER` when unset.
    #[must_use]
    pub fn linetype(&self) -> &str {
        self.linetype.as_deref().unwrap_or("BYLAYER")
    }

    /// `color`, `BYLAYER` when unset.
    #[must_use]
    pub fn color(&self) -> i64 {
        self.color.unwrap_or(BYLAYER)
    }

    /// `lineweight`, `BYLAYER` when unset.
    #[must_use]
    pub fn lineweight(&self) -> i64 {
        self.lineweight.unwrap_or(LINEWEIGHT_BYLAYER)
    }

    /// `ltscale`, 1 when unset.
    #[must_use]
    pub fn ltscale(&self) -> f64 {
        self.ltscale.unwrap_or(1.0)
    }

    /// `invisible`, 0 when unset.
    #[must_use]
    pub fn invisible(&self) -> i64 {
        self.invisible.unwrap_or(0)
    }
}

/// The attributes of TEXT, ATTRIB and ATTDEF.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub insert: Vec3,
    pub height: f64,
    pub text: String,
    pub rotation: f64,
    pub oblique: f64,
    pub style: Option<String>,
    pub width: f64,
    pub text_generation_flag: i64,
    pub halign: i64,
    pub valign: i64,
    pub align_point: Option<Vec3>,
    pub thickness: f64,
    pub extrusion: Vec3,
    /// ATTRIB and ATTDEF: `flags` (1: invisible).
    pub flags: i64,
    /// ATTRIB and ATTDEF: `tag`.
    pub tag: String,
    /// Whether there is a `tag`.
    pub tagged: bool,
    /// ATTRIB and ATTDEF: an MTEXT of its own, which is drawn instead.
    pub embedded_mtext: Option<Box<MText>>,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            insert: NULLVEC,
            height: 2.5,
            text: String::new(),
            rotation: 0.0,
            oblique: 0.0,
            style: None,
            width: 1.0,
            text_generation_flag: 0,
            halign: 0,
            valign: 0,
            align_point: None,
            thickness: 0.0,
            extrusion: Z_AXIS,
            flags: 0,
            tag: String::new(),
            tagged: false,
            embedded_mtext: None,
        }
    }
}

/// The attributes of MTEXT.
#[derive(Debug, Clone, PartialEq)]
pub struct MText {
    pub text: String,
    pub insert: Vec3,
    pub char_height: f64,
    pub width: Option<f64>,
    pub defined_height: Option<f64>,
    pub attachment_point: i64,
    pub flow_direction: i64,
    pub style: Option<String>,
    pub extrusion: Vec3,
    pub text_direction: Option<Vec3>,
    pub rotation: Option<f64>,
    pub line_spacing_style: i64,
    pub line_spacing_factor: f64,
    pub box_fill_scale: Option<f64>,
    pub bg_fill: i64,
    pub bg_fill_color: Option<i64>,
    pub columns: Option<Box<Columns>>,
}

impl Default for MText {
    fn default() -> Self {
        Self {
            text: String::new(),
            insert: NULLVEC,
            char_height: 2.5,
            width: None,
            defined_height: None,
            attachment_point: 1,
            flow_direction: 1,
            style: None,
            extrusion: Z_AXIS,
            text_direction: None,
            rotation: None,
            line_spacing_style: 1,
            line_spacing_factor: 1.0,
            box_fill_scale: None,
            bg_fill: 0,
            bg_fill_color: None,
            columns: None,
        }
    }
}

/// A vertex of a POLYLINE.
#[derive(Debug, Clone, PartialEq)]
pub struct Vertex {
    pub location: Vec3,
    /// Whether there is a `location`.
    pub placed: bool,
    pub start_width: f64,
    pub end_width: f64,
    pub bulge: f64,
    pub flags: i64,
    pub start_width_set: bool,
    pub end_width_set: bool,
    /// `vtx0` to `vtx3` of a face record: 1-based, negative before an invisible edge, 0 for none.
    pub indices: [i64; 4],
}

/// An edge of a boundary path of a HATCH.
#[derive(Debug, Clone, PartialEq)]
pub enum Edge {
    Line {
        start: Vec3,
        end: Vec3,
    },
    Arc {
        center: Vec3,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
        ccw: bool,
    },
    Ellipse {
        center: Vec3,
        major_axis: Vec3,
        ratio: f64,
        start_angle: f64,
        end_angle: f64,
        ccw: bool,
    },
    Spline {
        degree: i64,
        rational: i64,
        periodic: i64,
        knots: Vec<f64>,
        control_points: Vec<Vec3>,
        fit_points: Vec<Vec3>,
        weights: Vec<f64>,
        start_tangent: Option<Vec3>,
        end_tangent: Option<Vec3>,
    },
}

/// A boundary path of a HATCH.
#[derive(Debug, Clone, PartialEq)]
pub enum BoundaryPath {
    /// `(x, y, bulge)` of each vertex.
    Polyline {
        flags: i64,
        closed: bool,
        vertices: Vec<(f64, f64, f64)>,
    },
    Edges {
        flags: i64,
        edges: Vec<Edge>,
    },
}

impl BoundaryPath {
    /// `path_type_flags`.
    #[must_use]
    pub fn flags(&self) -> i64 {
        match self {
            Self::Polyline { flags, .. } | Self::Edges { flags, .. } => *flags,
        }
    }
}

/// A line of a hatch pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternLine {
    pub angle: f64,
    pub base_point: (f64, f64),
    pub offset: (f64, f64),
    pub dashes: Vec<f64>,
}

/// The attributes of HATCH.
#[derive(Debug, Clone, PartialEq)]
pub struct Hatch {
    pub elevation: Vec3,
    pub extrusion: Vec3,
    pub pattern_name: String,
    pub solid_fill: i64,
    pub hatch_style: i64,
    pub pattern_type: i64,
    pub pattern_angle: f64,
    pub pattern_scale: f64,
    pub pattern_double: i64,
    pub paths: Vec<BoundaryPath>,
    pub pattern: Option<Vec<PatternLine>>,
    pub gradient: bool,
    /// MPOLYGON: `offset_vector`.
    pub offset: Option<Vec3>,
}

/// The attributes of INSERT.
#[derive(Debug, Clone, PartialEq)]
pub struct Insert {
    pub name: String,
    pub insert: Vec3,
    /// Whether there is an `insert`.
    pub placed: bool,
    pub xscale: f64,
    pub yscale: f64,
    pub zscale: f64,
    pub rotation: f64,
    pub column_count: i64,
    pub row_count: i64,
    pub column_spacing: f64,
    pub row_spacing: f64,
    pub extrusion: Vec3,
    pub attribs: Vec<Entity>,
}

/// The attributes of SPLINE.
#[derive(Debug, Clone, PartialEq)]
pub struct Spline {
    pub flags: i64,
    pub degree: i64,
    pub knots: Vec<f64>,
    pub weights: Vec<f64>,
    pub control_points: Vec<Vec3>,
    pub fit_points: Vec<Vec3>,
    pub start_tangent: Option<Vec3>,
    pub end_tangent: Option<Vec3>,
    pub knot_tolerance: f64,
    pub extrusion: Vec3,
}

/// The attributes of DIMENSION drawn here: the block of its lines.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub geometry: Option<String>,
    pub insert: Option<Vec3>,
    pub text_midpoint: Option<Vec3>,
    pub extrusion: Vec3,
    /// `virtual_block_content`: what a copy of it in a block draws instead of its block, already in place.
    pub content: Option<Vec<Entity>>,
}

/// The attributes of LEADER.
#[derive(Debug, Clone, PartialEq)]
pub struct Leader {
    pub vertices: Vec<Vec3>,
    pub dimstyle: String,
    pub has_arrowhead: i64,
    pub path_type: i64,
    pub annotation_type: i64,
    pub hookline_direction: i64,
    pub has_hookline: i64,
    pub text_width: f64,
    pub block_color: i64,
    pub horizontal_direction: Vec3,
    pub extrusion: Vec3,
}

/// The attributes of WIPEOUT.
#[derive(Debug, Clone, PartialEq)]
pub struct Wipeout {
    /// What the file gives; none for an attribute it leaves out, which ezdxf cannot draw.
    pub insert: Option<Vec3>,
    pub u_pixel: Option<Vec3>,
    pub v_pixel: Option<Vec3>,
    pub image_size: Option<Vec3>,
    pub clipping_boundary_type: i64,
    /// The corners in pixels, at least two: `reset_boundary_path` makes the whole image of a path of less, with
    /// none when there is no size either.
    pub boundary_path: Option<Vec<Vec3>>,
}

/// What an entity is, with the attributes of its kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Line {
        start: Vec3,
        end: Vec3,
        extrusion: Vec3,
    },
    Circle {
        center: Vec3,
        radius: f64,
        extrusion: Vec3,
    },
    Arc {
        center: Vec3,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
        extrusion: Vec3,
    },
    Ellipse {
        center: Vec3,
        major_axis: Vec3,
        ratio: f64,
        start_param: f64,
        end_param: f64,
        extrusion: Vec3,
    },
    Point {
        location: Vec3,
        angle: f64,
        extrusion: Vec3,
    },
    /// SOLID, TRACE (`invisible_edges` 0) and 3DFACE; `given`: the corners the file gives, a bit each.
    Solid {
        vtx: [Vec3; 4],
        extrusion: Vec3,
        invisible_edges: i64,
        given: u8,
    },
    Text(Text),
    MText(MText),
    LwPolyline {
        points: Vec<[f64; 5]>,
        flags: i64,
        const_width: Option<f64>,
        elevation: f64,
        extrusion: Vec3,
    },
    Polyline {
        flags: i64,
        elevation: Option<Vec3>,
        start_width: f64,
        end_width: f64,
        extrusion: Vec3,
        vertices: Vec<Vertex>,
        /// The rows and columns of a polygon mesh.
        m_count: i64,
        n_count: i64,
    },
    Spline(Spline),
    Hatch(Hatch),
    Insert(Insert),
    Dimension(Dimension),
    Leader(Leader),
    Wipeout(Wipeout),
    /// XLINE and RAY.
    XLine {
        start: Vec3,
        unit_vector: Vec3,
    },
    Viewport,
    Mesh(Mesh),
    MLine(MLine),
    /// OLE2FRAME: two corners of it.
    Ole2Frame(Option<(Vec3, Vec3)>),
    /// ACAD_TABLE: the block of its lines and texts, and its place.
    Table {
        geometry: String,
        insert: Vec3,
        graphical: bool,
    },
    /// An entity not drawn, which ezdxf may fail to move.
    Undrawn(Undrawn),
    /// An entity drawn by its proxy graphic, which may be empty; an audit removes one that is not `graphical`.
    Proxy {
        graphic: Vec<u8>,
        graphical: bool,
    },
    /// An entity not drawn here.
    Other,
}

/// An entity of a layout or block.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub kind: String,
    pub handle: String,
    pub owner: String,
    pub graphic: Graphic,
    pub data: Data,
    pub xdata: Vec<Tags>,
}

impl Entity {
    /// The extrusion of an entity that has one.
    #[must_use]
    pub fn extrusion(&self) -> Option<Vec3> {
        match &self.data {
            Data::Line { extrusion, .. }
            | Data::Circle { extrusion, .. }
            | Data::Arc { extrusion, .. }
            | Data::Ellipse { extrusion, .. }
            | Data::Point { extrusion, .. }
            | Data::Solid { extrusion, .. }
            | Data::LwPolyline { extrusion, .. }
            | Data::Polyline { extrusion, .. } => Some(*extrusion),
            Data::Text(t) => Some(t.extrusion),
            Data::MText(t) => Some(t.extrusion),
            Data::Spline(t) => Some(t.extrusion),
            Data::Hatch(t) => Some(t.extrusion),
            Data::Insert(t) => Some(t.extrusion),
            Data::Dimension(t) => Some(t.extrusion),
            Data::Leader(t) => Some(t.extrusion),
            _ => None,
        }
    }
}

pub(crate) fn graphic_simple(parts: &Parts) -> Graphic {
    let mut g = Graphic::default();
    for tag in parts.all() {
        g.set(tag);
    }
    g
}

pub(crate) fn graphic_fast(parts: &Parts) -> Graphic {
    let mut g = Graphic::default();
    let mut tags: Vec<&Tag> = parts.sub(1);
    if !parts.r12 && parts.subclasses.get(1).and_then(|s| s.first()).is_some_and(|t| t.text() == "AcDbEntity") {
        // append_base_class_to_acdb_entity
        tags.extend(parts.subclasses[0].iter().filter(|t| !matches!(t.code, 0 | 5 | 102 | 330)));
    }
    for tag in tags {
        g.set(tag);
    }
    g
}

/// `elevation_to_z_axis` of R12 entities.
fn elevation_to_z(elevation: Option<f64>, points: &mut [&mut Vec3]) {
    if let Some(e) = elevation
        && e != 0.0
    {
        for v in points {
            if v.z == 0.0 {
                v.z = e;
            }
        }
    }
}

fn text_from(parts: &Parts, kind: &str) -> (Text, Graphic) {
    let mut t = Text::default();
    let mut elevation = None;
    let apply = |t: &mut Text, tag: &Tag, attrib: bool| -> bool {
        match tag.code {
            10 => t.insert = p(tag),
            40 => t.height = f(tag),
            1 => t.text = s(tag),
            50 => t.rotation = f(tag),
            51 => t.oblique = f(tag),
            7 => t.style = Some(s(tag)),
            41 => t.width = f(tag),
            71 => t.text_generation_flag = i(tag),
            72 => t.halign = i(tag),
            11 => t.align_point = Some(p(tag)),
            39 => t.thickness = f(tag),
            210 => t.extrusion = p(tag),
            73 if !attrib => t.valign = i(tag),
            _ => return false,
        }
        true
    };
    if kind == "TEXT" {
        let g = graphic_simple(parts);
        for tag in parts.all() {
            if tag.code == 38 {
                elevation = Some(f(tag));
            } else {
                apply(&mut t, tag, false);
            }
        }
        if parts.r12 {
            let mut align = t.align_point.unwrap_or(NULLVEC);
            elevation_to_z(elevation, &mut [&mut t.insert, &mut align]);
            if t.align_point.is_some() {
                t.align_point = Some(align);
            }
        }
        return (t, g);
    }
    let mut g = graphic_fast(parts);
    let mut rest = Vec::new();
    for tag in parts.sub(2) {
        if tag.code == 38 {
            elevation = Some(f(tag));
        } else if !apply(&mut t, tag, true) {
            rest.push(tag);
        }
    }
    g.recover(rest);
    let mut rest = Vec::new();
    for tag in parts.sub(3) {
        match tag.code {
            2 => {
                t.tag = s(tag);
                t.tagged = true;
            }
            70 => t.flags = i(tag),
            74 => t.valign = i(tag),
            73 | 280 | 71 | 3 => {}
            _ => rest.push(tag),
        }
    }
    g.recover(rest);
    t.embedded_mtext = parts.embedded.first().map(|tags| Box::new(mtext::from_embedded(tags)));
    if parts.r12 {
        let mut align = t.align_point.unwrap_or(NULLVEC);
        elevation_to_z(elevation, &mut [&mut t.insert, &mut align]);
        if t.align_point.is_some() {
            t.align_point = Some(align);
        }
    }
    (t, g)
}

/// `escape_dxf_line_endings`.
fn escape_line_endings(text: &str) -> String {
    text.replace('\r', "").replace('\n', "\\P")
}

fn mtext_from(parts: &Parts) -> (MText, Graphic) {
    let mut g = graphic_fast(parts);
    let mut m = MText::default();
    let mut tail = String::new();
    let mut chunks = String::new();
    let mut rest = Vec::new();
    for tag in parts.sub(2) {
        match tag.code {
            1 => tail = s(tag),
            3 => chunks.push_str(&s(tag)),
            _ if mtext::set_attribute(&mut m, tag) => {}
            _ => rest.push(tag),
        }
    }
    g.recover(rest);
    chunks.push_str(&tail);
    m.text = escape_line_endings(&chunks);
    // columns are in an embedded object, or in the extended data of AutoCAD
    m.columns = match parts.embedded.first() {
        Some(object) => Some(mtext::columns_from_embedded(&mut m, object, parts.sub(2).iter().any(|t| t.code == 10))),
        None => mtext::columns_from_xdata(&parts.xdata),
    }
    .map(Box::new);
    (m, g)
}

fn hatch_from(parts: &Parts) -> Result<(Hatch, Graphic), StructureError> {
    let mut g = graphic_fast(parts);
    let mut tags: Vec<Tag> = parts.sub(2).into_iter().cloned().collect();
    let mpolygon = parts.kind() == "MPOLYGON";
    let mut h = Hatch {
        elevation: NULLVEC,
        extrusion: Z_AXIS,
        pattern_name: if mpolygon { String::new() } else { "SOLID".to_owned() },
        solid_fill: i64::from(!mpolygon),
        hatch_style: 0,
        pattern_type: 1,
        pattern_angle: 0.0,
        pattern_scale: 1.0,
        pattern_double: 0,
        paths: Vec::new(),
        pattern: None,
        gradient: false,
        offset: None,
    };
    // load_paths
    let Some(start) = tags.iter().position(|t| t.code == 91) else {
        let kind = parts.kind();
        return Err(StructureError(format!("{kind}: Missing required DXF tag 'Number of boundary paths (loops)' (code=91).")));
    };
    const PATH_CODES: [i32; 18] = [10, 11, 12, 13, 40, 42, 50, 51, 72, 73, 74, 92, 93, 94, 95, 96, 97, 330];
    let count = tags[start + 1..].iter().take_while(|t| PATH_CODES.contains(&t.code)).count();
    let path_tags: Vec<Tag> = tags[start + 1..start + 1 + count].to_vec();
    if !path_tags.is_empty() {
        h.paths = load_paths(&path_tags);
    }
    tags.drain(start..start + 1 + count);
    // load_gradient
    if let Some(index) = tags.iter().position(|t| t.code == 450) {
        h.gradient = true;
        tags.truncate(index);
    }
    // load_pattern
    if let Some(index) = tags.iter().position(|t| t.code == 78) {
        const CODES: [i32; 7] = [53, 43, 44, 45, 46, 79, 49];
        let count = tags[index + 1..].iter().take_while(|t| CODES.contains(&t.code)).count();
        let mut lines: Vec<PatternLine> = Vec::new();
        for tag in &tags[index + 1..index + 1 + count] {
            if tag.code == 53 {
                lines.push(PatternLine { angle: f(tag), base_point: (0.0, 0.0), offset: (0.0, 0.0), dashes: Vec::new() });
                continue;
            }
            let Some(line) = lines.last_mut() else { continue };
            match tag.code {
                43 => line.base_point.0 = f(tag),
                44 => line.base_point.1 = f(tag),
                45 => line.offset.0 = f(tag),
                46 => line.offset.1 = f(tag),
                49 => line.dashes.push(f(tag)),
                _ => {}
            }
        }
        h.pattern = Some(lines);
        tags.drain(index..index + 1 + count);
    }
    // load_seeds
    if !mpolygon && let Some(index) = tags.iter().position(|t| t.code == 98) {
        let count = tags[index..].iter().take_while(|t| matches!(t.code, 98 | 10 | 20)).count();
        tags.drain(index..(index + count + 1).min(tags.len()));
    }
    let mut rest = Vec::new();
    for tag in &tags {
        match tag.code {
            10 => h.elevation = p(tag),
            210 => h.extrusion = p(tag),
            2 => h.pattern_name = s(tag),
            71 if mpolygon => h.solid_fill = i(tag),
            11 if mpolygon => h.offset = Some(p(tag).with_z(0.0)),
            70 | 63 | 73 | 98 | 99 | 47 if mpolygon => {}
            70 => h.solid_fill = i(tag),
            75 => h.hatch_style = i(tag),
            76 => h.pattern_type = i(tag),
            52 => h.pattern_angle = f(tag),
            41 => h.pattern_scale = f(tag),
            77 => h.pattern_double = i(tag),
            71 | 47 | 98 => {}
            _ => rest.push(tag),
        }
    }
    g.recover(rest);
    Ok((h, g))
}

fn split_at(tags: &[Tag], code: i32) -> Vec<Vec<Tag>> {
    let mut out: Vec<Vec<Tag>> = Vec::new();
    for tag in tags {
        if tag.code == code {
            out.push(vec![tag.clone()]);
        } else if let Some(last) = out.last_mut() {
            last.push(tag.clone());
        }
    }
    out
}

/// `pop_source_boundary_objects_tags`: the handles of the boundary objects at the end of a path, left out (and
/// with them any handles without their count).
fn pop_source_objects(tags: &mut Vec<Tag>) {
    while let Some(last) = tags.last() {
        if last.code != 330 && last.code != 97 {
            return;
        }
        if tags.pop().is_some_and(|t| t.code == 97) {
            return;
        }
    }
}

fn load_paths(tags: &[Tag]) -> Vec<BoundaryPath> {
    let mut paths = Vec::new();
    for mut path in split_at(tags, 92) {
        let flags = i(&path[0]);
        pop_source_objects(&mut path);
        if flags & 2 != 0 {
            let mut vertices: Vec<(f64, f64, f64)> = Vec::new();
            let mut closed = false;
            let mut flags = flags;
            for tag in &path {
                match tag.code {
                    10 => {
                        let v = p(tag);
                        vertices.push((v.x, v.y, 0.0));
                    }
                    42 => {
                        if let Some(last) = vertices.last_mut() {
                            last.2 = f(tag);
                        }
                    }
                    73 => closed = i(tag) != 0,
                    92 => flags = i(tag),
                    _ => {}
                }
            }
            paths.push(BoundaryPath::Polyline { flags, closed, vertices });
        } else {
            let mut edges = Vec::new();
            for edge in split_at(&path, 72) {
                let kind = i(&edge[0]);
                let tags = &edge[1..];
                match kind {
                    1 => {
                        let (mut start, mut end) = (NULLVEC, NULLVEC);
                        for t in tags {
                            match t.code {
                                10 => start = p(t).with_z(0.0),
                                11 => end = p(t).with_z(0.0),
                                _ => {}
                            }
                        }
                        edges.push(Edge::Line { start, end });
                    }
                    2 | 3 => {
                        let (mut center, mut axis, mut radius, mut ratio) = (NULLVEC, X_AXIS, 1.0, 1.0);
                        let (mut start, mut end, mut ccw) = (0.0, 0.0, true);
                        for t in tags {
                            match t.code {
                                10 => center = p(t).with_z(0.0),
                                11 => axis = p(t).with_z(0.0),
                                40 => {
                                    radius = f(t);
                                    ratio = f(t);
                                }
                                50 => start = f(t),
                                51 => end = f(t),
                                73 => ccw = i(t) != 0,
                                _ => {}
                            }
                        }
                        let (start_angle, end_angle) = if ccw { (start, end) } else { (360.0 - end, 360.0 - start) };
                        if kind == 2 {
                            edges.push(Edge::Arc { center, radius, start_angle, end_angle, ccw });
                        } else {
                            edges.push(Edge::Ellipse { center, major_axis: axis, ratio, start_angle, end_angle, ccw });
                        }
                    }
                    4 => {
                        let mut e = (3, 0, 0, Vec::new(), Vec::new(), Vec::new(), Vec::new(), None, None);
                        for t in tags {
                            match t.code {
                                94 => e.0 = i(t),
                                73 => e.1 = i(t),
                                74 => e.2 = i(t),
                                40 => e.3.push(f(t)),
                                42 => e.6.push(f(t)),
                                10 => e.4.push(p(t).with_z(0.0)),
                                11 => e.5.push(p(t).with_z(0.0)),
                                12 => e.7 = Some(p(t).with_z(0.0)),
                                13 => e.8 = Some(p(t).with_z(0.0)),
                                _ => {}
                            }
                        }
                        edges.push(Edge::Spline {
                            degree: e.0,
                            rational: e.1,
                            periodic: e.2,
                            knots: e.3,
                            control_points: e.4,
                            fit_points: e.5,
                            weights: e.6,
                            start_tangent: e.7,
                            end_tangent: e.8,
                        });
                    }
                    _ => {}
                }
            }
            paths.push(BoundaryPath::Edges { flags, edges });
        }
    }
    paths
}

/// `ImageBase.load_dxf_attribs`: an IMAGE or a WIPEOUT.
pub(crate) fn wipeout_from(parts: &Parts) -> Result<(Wipeout, Graphic), StructureError> {
    if parts.subclasses.len() < 3 {
        return Err(StructureError("list index out of range".to_owned()));
    }
    let mut g = graphic_fast(parts);
    let mut w =
        Wipeout { insert: None, u_pixel: None, v_pixel: None, image_size: None, clipping_boundary_type: 1, boundary_path: None };
    let mut path = Vec::new();
    let mut rest = Vec::new();
    for t in parts.sub(2) {
        match t.code {
            14 => path.push(p(t).with_z(0.0)),
            10 => w.insert = Some(p(t)),
            11 => w.u_pixel = Some(p(t)),
            12 => w.v_pixel = Some(p(t)),
            13 => w.image_size = Some(p(t)),
            71 => w.clipping_boundary_type = i(t),
            90 | 340 | 70 | 280 | 281 | 282 | 283 | 360 | 91 | 290 => {}
            _ => rest.push(t),
        }
    }
    g.recover(rest);
    if path.len() >= 2 {
        w.boundary_path = Some(path);
    } else if let Some(size) = w.image_size {
        // `reset_boundary_path`: the corners of the image
        let lower_left = Vec3::new(-0.5, -0.5, 0.0);
        w.boundary_path = Some(vec![lower_left, Vec3::new(size.x + lower_left.x, size.y + lower_left.y, 0.0)]);
        w.clipping_boundary_type = 1;
    }
    Ok((w, g))
}

fn entity_from(tags: &Tags, r12_doc: bool) -> Result<Entity, StructureError> {
    let parts = Parts::new(tags, r12_doc);
    let kind = parts.kind().to_owned();
    let handle = parts.handle();
    let owner = parts.owner();
    let simple = || graphic_simple(&parts);
    let (graphic, data) = match kind.as_str() {
        "LINE" => {
            let (mut start, mut end, mut extrusion) = (NULLVEC, NULLVEC, Z_AXIS);
            for t in parts.all() {
                match t.code {
                    10 => start = p(t),
                    11 => end = p(t),
                    210 => extrusion = p(t),
                    _ => {}
                }
            }
            (simple(), Data::Line { start, end, extrusion })
        }
        "CIRCLE" | "ARC" => {
            let (mut center, mut radius, mut extrusion, mut elevation) = (NULLVEC, 1.0, Z_AXIS, None);
            let (mut start_angle, mut end_angle) = (0.0, 360.0);
            for t in parts.all() {
                match t.code {
                    10 => center = p(t),
                    40 => radius = f(t),
                    210 => extrusion = p(t),
                    38 => elevation = Some(f(t)),
                    50 => start_angle = f(t),
                    51 => end_angle = f(t),
                    _ => {}
                }
            }
            if parts.r12 {
                elevation_to_z(elevation, &mut [&mut center]);
            }
            let data = if kind == "ARC" {
                Data::Arc { center, radius, start_angle, end_angle, extrusion }
            } else {
                Data::Circle { center, radius, extrusion }
            };
            (simple(), data)
        }
        "ELLIPSE" => {
            let (mut center, mut major_axis, mut extrusion) = (NULLVEC, X_AXIS, Z_AXIS);
            let (mut ratio, mut start_param, mut end_param) = (1.0, 0.0, crate::math::TAU);
            for t in parts.all() {
                match t.code {
                    10 => center = p(t),
                    11 => major_axis = p(t),
                    210 => extrusion = p(t),
                    40 => ratio = f(t),
                    41 => start_param = f(t),
                    42 => end_param = f(t),
                    _ => {}
                }
            }
            (simple(), Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion })
        }
        "POINT" => {
            let (mut location, mut angle, mut extrusion) = (NULLVEC, 0.0, Z_AXIS);
            for t in parts.all() {
                match t.code {
                    10 => location = p(t),
                    50 => angle = f(t),
                    210 => extrusion = p(t),
                    _ => {}
                }
            }
            (simple(), Data::Point { location, angle, extrusion })
        }
        "SOLID" | "TRACE" | "3DFACE" => {
            let mut vtx = [NULLVEC; 4];
            let mut given = 0_u8;
            let (mut extrusion, mut invisible_edges, mut elevation) = (Z_AXIS, 0, None);
            for t in parts.all() {
                match t.code {
                    10..=13 => {
                        let i = usize::try_from(t.code - 10).unwrap_or(0);
                        vtx[i] = p(t);
                        given |= 1 << i;
                    }
                    210 if kind != "3DFACE" => extrusion = p(t),
                    70 if kind == "3DFACE" => invisible_edges = i(t),
                    38 if kind != "3DFACE" => elevation = Some(f(t)),
                    _ => {}
                }
            }
            if parts.r12 && kind != "3DFACE" {
                let [a, b, c, d] = &mut vtx;
                elevation_to_z(elevation, &mut [a, b, c, d]);
            }
            (simple(), Data::Solid { vtx, extrusion, invisible_edges, given })
        }
        "TEXT" | "ATTRIB" | "ATTDEF" => {
            let (t, g) = text_from(&parts, &kind);
            (g, Data::Text(t))
        }
        "MTEXT" => {
            let (m, g) = mtext_from(&parts);
            (g, Data::MText(m))
        }
        "LWPOLYLINE" => {
            let mut g = graphic_fast(&parts);
            let mut points: Vec<[f64; 5]> = Vec::new();
            let (mut flags, mut const_width, mut elevation, mut extrusion) = (0, None, 0.0, Z_AXIS);
            let mut rest = Vec::new();
            for t in parts.sub(2) {
                match t.code {
                    10 => {
                        let v = p(t);
                        points.push([v.x, v.y, 0.0, 0.0, 0.0]);
                    }
                    40..=42 => {
                        if let Some(last) = points.last_mut() {
                            last[usize::try_from(t.code - 38).unwrap_or(2)] = f(t);
                        }
                    }
                    20 => {}
                    70 => flags = i(t),
                    43 => const_width = Some(f(t)),
                    38 => elevation = f(t),
                    210 => extrusion = p(t),
                    90 | 39 => {}
                    _ => rest.push(t),
                }
            }
            g.recover(rest);
            (g, Data::LwPolyline { points, flags, const_width, elevation, extrusion })
        }
        "POLYLINE" => {
            let (mut flags, mut elevation, mut extrusion) = (0, None, Z_AXIS);
            let (mut start_width, mut end_width) = (0.0, 0.0);
            let (mut m_count, mut n_count) = (0, 0);
            for t in parts.all() {
                match t.code {
                    10 => elevation = Some(p(t)),
                    70 => flags = i(t),
                    71 => m_count = i(t),
                    72 => n_count = i(t),
                    40 => start_width = f(t),
                    41 => end_width = f(t),
                    210 => extrusion = p(t),
                    _ => {}
                }
            }
            let data =
                Data::Polyline { flags, elevation, start_width, end_width, extrusion, vertices: Vec::new(), m_count, n_count };
            (simple(), data)
        }
        "VERTEX" => {
            let mut v = Vertex {
                location: NULLVEC,
                placed: false,
                start_width: 0.0,
                end_width: 0.0,
                bulge: 0.0,
                flags: 0,
                start_width_set: false,
                end_width_set: false,
                indices: [0; 4],
            };
            for t in parts.all() {
                match t.code {
                    10 => {
                        v.location = p(t);
                        v.placed = true;
                    }
                    40 => {
                        v.start_width = f(t);
                        v.start_width_set = true;
                    }
                    41 => {
                        v.end_width = f(t);
                        v.end_width_set = true;
                    }
                    42 => v.bulge = f(t),
                    70 => v.flags = i(t),
                    71..=74 => v.indices[usize::try_from(t.code - 71).unwrap_or(0)] = i(t),
                    _ => {}
                }
            }
            let data = Data::Polyline {
                flags: 0,
                elevation: None,
                start_width: 0.0,
                end_width: 0.0,
                extrusion: Z_AXIS,
                vertices: vec![v],
                m_count: 0,
                n_count: 0,
            };
            (simple(), data)
        }
        "SPLINE" => {
            let mut g = graphic_fast(&parts);
            let mut sp = Spline {
                flags: 0,
                degree: 3,
                knots: Vec::new(),
                weights: Vec::new(),
                control_points: Vec::new(),
                fit_points: Vec::new(),
                start_tangent: None,
                end_tangent: None,
                knot_tolerance: 1e-10,
                extrusion: Z_AXIS,
            };
            let mut rest = Vec::new();
            for t in parts.sub(2) {
                match t.code {
                    10 => sp.control_points.push(p(t)),
                    11 => sp.fit_points.push(p(t)),
                    40 => sp.knots.push(f(t)),
                    41 => sp.weights.push(f(t)),
                    12 | 13 if NULLVEC.isclose(p(t), 1e-9, 1e-12) => {}
                    12 => sp.start_tangent = Some(p(t)),
                    13 => sp.end_tangent = Some(p(t)),
                    70 => sp.flags = i(t),
                    71 => sp.degree = i(t),
                    210 => sp.extrusion = p(t),
                    42 => sp.knot_tolerance = f(t),
                    72 | 73 | 74 | 43 | 44 => {}
                    _ => rest.push(t),
                }
            }
            g.recover(rest);
            (g, Data::Spline(sp))
        }
        "HATCH" | "MPOLYGON" => {
            let (h, g) = hatch_from(&parts)?;
            (g, Data::Hatch(h))
        }
        "INSERT" => {
            let mut ins = Insert {
                name: String::new(),
                insert: NULLVEC,
                placed: false,
                xscale: 1.0,
                yscale: 1.0,
                zscale: 1.0,
                rotation: 0.0,
                column_count: 1,
                row_count: 1,
                column_spacing: 0.0,
                row_spacing: 0.0,
                extrusion: Z_AXIS,
                attribs: Vec::new(),
            };
            let mut elevation = None;
            for t in parts.all() {
                match t.code {
                    2 => ins.name = s(t),
                    10 => {
                        ins.insert = p(t);
                        ins.placed = true;
                    }
                    41 => ins.xscale = f(t),
                    42 => ins.yscale = f(t),
                    43 => ins.zscale = f(t),
                    50 => ins.rotation = f(t),
                    70 => ins.column_count = i(t),
                    71 => ins.row_count = i(t),
                    44 => ins.column_spacing = f(t),
                    45 => ins.row_spacing = f(t),
                    210 => ins.extrusion = p(t),
                    38 => elevation = Some(f(t)),
                    _ => {}
                }
            }
            if parts.r12 {
                elevation_to_z(elevation, &mut [&mut ins.insert]);
            }
            (simple(), Data::Insert(ins))
        }
        "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => {
            let mut g = graphic_fast(&parts);
            let mut d = Dimension { geometry: None, insert: None, text_midpoint: None, extrusion: Z_AXIS, content: None };
            let mut rest = Vec::new();
            for t in parts.sub(2) {
                match t.code {
                    2 => d.geometry = Some(s(t)),
                    12 => d.insert = Some(p(t)),
                    11 => d.text_midpoint = Some(p(t)),
                    210 => d.extrusion = p(t),
                    280 | 3 | 10 | 70 | 71 | 72 | 41 | 42 | 73 | 74 | 75 | 1 | 52 | 53 | 51 => {}
                    _ => rest.push(t),
                }
            }
            g.recover(rest);
            (g, Data::Dimension(d))
        }
        "LEADER" => {
            let mut g = graphic_fast(&parts);
            let mut l = Leader {
                vertices: Vec::new(),
                dimstyle: "Standard".to_owned(),
                has_arrowhead: 1,
                path_type: 0,
                annotation_type: 3,
                hookline_direction: 1,
                has_hookline: 1,
                text_width: 1.0,
                block_color: 7,
                horizontal_direction: X_AXIS,
                extrusion: Z_AXIS,
            };
            let mut rest = Vec::new();
            for t in parts.sub(2) {
                match t.code {
                    10 => l.vertices.push(p(t)),
                    3 => l.dimstyle = s(t),
                    71 => l.has_arrowhead = i(t),
                    72 => l.path_type = i(t),
                    73 => l.annotation_type = i(t),
                    74 => l.hookline_direction = i(t),
                    75 => l.has_hookline = i(t),
                    41 => l.text_width = f(t),
                    77 => l.block_color = i(t),
                    210 => l.extrusion = p(t),
                    211 => l.horizontal_direction = p(t),
                    76 | 40 | 340 | 212 | 213 => {}
                    _ => rest.push(t),
                }
            }
            g.recover(rest);
            (g, Data::Leader(l))
        }
        "WIPEOUT" => {
            let (w, g) = wipeout_from(&parts)?;
            (g, Data::Wipeout(w))
        }
        "XLINE" | "RAY" => {
            let mut g = graphic_fast(&parts);
            let (mut start, mut unit_vector) = (NULLVEC, Z_AXIS);
            let mut rest = Vec::new();
            for t in parts.sub(2) {
                match t.code {
                    10 => start = p(t),
                    11 => unit_vector = p(t),
                    _ => rest.push(t),
                }
            }
            g.recover(rest);
            (g, Data::XLine { start, unit_vector })
        }
        "VIEWPORT" => (graphic_fast(&parts), Data::Viewport),
        _ => rare::load(&parts)?,
    };
    Ok(Entity { kind, handle, owner, graphic, data, xdata: parts.xdata })
}

/// A layer: `LAYER`.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub name: String,
    pub flags: i64,
    pub color: i64,
    pub linetype: String,
    pub lineweight: i64,
    pub plot: i64,
}

/// A line type: `LTYPE`, with its simplified pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct Linetype {
    pub name: String,
    pub pattern: Vec<f64>,
}

/// A text style: `STYLE`.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub name: String,
    pub flags: i64,
    pub width: f64,
    pub oblique: f64,
    pub height: f64,
    pub font: String,
}

/// A dimension style: `DIMSTYLE`, its attributes by group code.
#[derive(Debug, Clone, PartialEq)]
pub struct DimStyle {
    pub name: String,
    pub tags: Vec<Tag>,
    /// `dimldrblk`, from the handle of its block record as `post_load_hook` finds it: `""` is the default arrow,
    /// nothing is no arrow.
    pub leader_block: Option<String>,
    /// `dimltype`, from its handle.
    pub linetype: Option<String>,
}

/// A block: `BLOCK` with its entities.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub name: String,
    pub base_point: Vec3,
    pub layer: String,
    pub entities: Vec<Entity>,
    /// The handle of its block record.
    pub record: String,
    /// Whether the auditor destroyed its `BLOCK`: it empties its trash by handles, and the `BLOCK` had taken the
    /// handle of something it threw away. ezdxf fails where it needs the base point of such a block.
    pub headless: bool,
}

/// The document.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub version: String,
    /// `$NAME` → its value, the last of a name.
    pub header: HashMap<String, Value>,
    pub layers: Vec<Layer>,
    pub linetypes: Vec<Linetype>,
    pub styles: Vec<Style>,
    pub dimstyles: Vec<DimStyle>,
    /// Block records: handle → name.
    pub block_records: Vec<(String, String)>,
    pub blocks: Vec<Block>,
    pub modelspace: Vec<Entity>,
    pub paperspace: Vec<Entity>,
    /// The names of the blocks of the layouts on paper, in the order of the layouts.
    pub layouts: Vec<String>,
    /// What `db[handle].dxf.name` gives of each handle.
    pub handle_names: HashMap<String, DxfName>,
    pub objects: std::sync::Arc<Objects>,
}

/// The name of the type of Python ezdxf gives a value: its group code decides it.
#[must_use]
pub fn python_type(value: &Value) -> &'static str {
    match value {
        Value::Text(_) => "str",
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Point(_) => "tuple",
        Value::Binary(_) => "bytes",
    }
}

/// `make_table_key`.
#[must_use]
pub fn key(name: &str) -> String {
    name.to_lowercase()
}

impl Doc {
    /// A header variable as a number.
    #[must_use]
    pub fn header_float(&self, name: &str, default: f64) -> f64 {
        match self.header.get(name) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f64,
            _ => default,
        }
    }

    /// A header variable as a whole number.
    #[must_use]
    pub fn header_int(&self, name: &str, default: i64) -> i64 {
        match self.header.get(name) {
            Some(Value::Int(v)) => *v,
            Some(Value::Float(v)) => *v as i64,
            _ => default,
        }
    }

    /// `doc.units`: `$INSUNITS`, as a key of a table of units: a float only where it equals a whole number, and 0
    /// for any other type, which no table has.
    #[must_use]
    pub fn units(&self) -> i64 {
        match self.header.get("$INSUNITS") {
            Some(Value::Int(v)) => *v,
            Some(Value::Float(v)) if v.fract() == 0.0 => *v as i64,
            _ => 0,
        }
    }

    /// A header variable as a number of Python, of the type its group code gives it; `Err` with the name of the type
    /// of one that is not a number.
    ///
    /// # Errors
    /// For a text, a point or binary data.
    pub fn header_number(&self, name: &str, default: f64) -> Result<f64, &'static str> {
        match self.header.get(name) {
            None => Ok(default),
            Some(Value::Int(v)) => Ok(*v as f64),
            Some(Value::Float(v)) => Ok(*v),
            Some(other) => Err(python_type(other)),
        }
    }

    /// `bool(value)` of a header variable; false where it is not there.
    #[must_use]
    pub fn header_truth(&self, name: &str) -> bool {
        match self.header.get(name) {
            None => false,
            Some(Value::Int(v)) => *v != 0,
            Some(Value::Float(v)) => *v != 0.0,
            Some(Value::Text(s)) => !s.is_empty(),
            Some(Value::Point(_)) => true,
            Some(Value::Binary(b)) => !b.is_empty(),
        }
    }

    /// The block of a name, as `doc.blocks.get(name)`.
    #[must_use]
    pub fn block(&self, name: &str) -> Option<&Block> {
        let k = key(name);
        self.blocks.iter().find(|b| key(&b.name) == k)
    }

    /// The layer of a name.
    #[must_use]
    pub fn layer(&self, name: &str) -> Option<&Layer> {
        let k = key(name);
        self.layers.iter().find(|l| key(&l.name) == k)
    }

    /// The dimension style of a name.
    #[must_use]
    pub fn dimstyle(&self, name: &str) -> Option<&DimStyle> {
        let k = key(name);
        self.dimstyles.iter().find(|d| key(&d.name) == k)
    }

    /// The text style of a name.
    #[must_use]
    pub fn style(&self, name: &str) -> Option<&Style> {
        let k = key(name);
        self.styles.iter().find(|d| key(&d.name) == k)
    }

    /// The name of the block record of a handle.
    #[must_use]
    pub fn block_record_name(&self, handle: &str) -> Option<&str> {
        self.block_records.iter().find(|(h, _)| h == handle).map(|(_, n)| n.as_str())
    }

    /// `db[handle].dxf.name`: nothing for a handle nothing has.
    #[must_use]
    pub fn handle_name(&self, handle: &str) -> Option<&DxfName> {
        self.handle_names.get(handle)
    }
}

/// What `entity.dxf.name` gives in ezdxf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DxfName {
    /// The kind has no attribute `name`, and ezdxf raises `DXFAttributeError`.
    Unsupported(String),
    /// `None`: the attribute is not in the file, and has no default.
    Missing,
    Text(String),
}

impl DxfName {
    /// The message of the `DXFAttributeError` for a kind with no name.
    #[must_use]
    pub fn unsupported(kind: &str) -> String {
        format!("Invalid DXF attribute \"name\" for entity {kind}")
    }
}

/// The attribute `name` of an entity as ezdxf loads it: from all subclasses for the entities read by
/// `simple_dxfattribs_loader`, from one subclass for the others, the last tag winning; a TABLE takes the first of its
/// base class.
pub(crate) fn dxf_name(parts: &Parts) -> DxfName {
    let kind = parts.kind();
    let last = |tags: Vec<&Tag>, code: i32| tags.into_iter().rev().find(|t| t.code == code).map(|t| t.text().to_owned());
    let (name, default) = match kind {
        "TABLE" => (parts.subclasses[0].iter().find(|t| t.code == 2).map(|t| t.text().to_owned()), None),
        "INSERT" | "BLOCK" | "BLOCK_RECORD" | "SHAPE" | "LAYER" | "STYLE" | "UCS" | "VIEW" => {
            let default = match kind {
                "SHAPE" => Some(""),
                "STYLE" => Some("Standard"),
                _ => None,
            };
            (parts.all().filter(|t| t.code == 2).last().map(|t| t.text().to_owned()), default)
        }
        "LTYPE" | "APPID" | "VPORT" => (last(parts.sub(2), 2), None),
        "DIMSTYLE" => (last(parts.sub(2), 2), Some("Standard")),
        "LAYOUT" => (last(parts.sub(2), 1), Some("Layoutname")),
        "LIGHT" => (last(parts.sub(2), 1), Some("")),
        "MLINESTYLE" => {
            // the tags from the first 71 on are the elements
            let tags = parts.sub(1);
            let end = tags.iter().position(|t| t.code == 71).unwrap_or(tags.len());
            (last(tags[..end].to_vec(), 2), Some("Standard"))
        }
        "MLEADERSTYLE" => (last(parts.sub(1), 3), Some("Standard")),
        "MATERIAL" => (last(parts.sub(1), 1), None),
        "PDFDEFINITION" | "DWFDEFINITION" | "DGNDEFINITION" => (last(parts.sub(1), 2), None),
        _ => return DxfName::Unsupported(kind.to_owned()),
    };
    match name.or_else(|| default.map(str::to_owned)) {
        Some(name) => DxfName::Text(name),
        None => DxfName::Missing,
    }
}

/// `compile_line_pattern` of the tags of a line type.
fn simplified_pattern(tags: &[&Tag]) -> Vec<f64> {
    if tags.iter().any(|t| t.code == 340) {
        return Vec::new();
    }
    let mut total = 0.0;
    let mut elements: Vec<f64> = Vec::new();
    for t in tags {
        match t.code {
            40 => total = f(t),
            49 => elements.push(f(t)),
            _ => {}
        }
    }
    if elements.len() < 2 {
        return Vec::new();
    }
    // _merge_dashes
    let sign = |v: f64| {
        if v < 0.0 {
            -1
        } else if v > 0.0 {
            1
        } else {
            0
        }
    };
    let mut merged = Vec::new();
    let mut buffer = elements[0];
    let mut prev = sign(buffer);
    for &e in &elements[1..] {
        if sign(e) == prev {
            buffer += e;
        } else {
            merged.push(buffer);
            buffer = e;
            prev = sign(e);
        }
    }
    merged.push(buffer);
    let mut elements = merged;
    if elements.len() < 2 || total <= 0.0 {
        return Vec::new();
    }
    let sum = vecscribe_geometry::python::sum(elements.iter().map(|e| e.abs()));
    if total > sum {
        elements.push(sum - total);
    }
    if elements[0] < 0.0 {
        let e = elements.remove(0);
        let last = elements.last_mut().expect("two at least");
        if *last < 0.0 {
            *last += e;
        } else {
            elements.push(e);
        }
    }
    elements.iter().map(|e| e.abs()).collect()
}

/// `Drawing` of a file read by `recover.read`, after its auditor.
///
/// # Errors
/// What ezdxf raises for a broken structure.
pub fn load(sections: Sections) -> Result<Doc, StructureError> {
    let r12 = sections.version.as_str() <= "AC1009";
    let mut doc = Doc { version: sections.version.clone(), ..Doc::default() };
    doc.header.extend(header_variables(&sections.header)?);
    // `load_and_bind_dxf_content`: every entity made and put in the database, before they are joined
    let mut database = Database::new(doc.header.get("$HANDSEED"));
    let mut bind = |list: &[Tags]| -> Result<Vec<(Parts, Bound)>, StructureError> {
        list.iter()
            .map(|tags| {
                let parts = Parts::new(tags, r12);
                check_loading(&parts)?;
                let bound = database.bind(&parts)?;
                Ok((parts, bound))
            })
            .collect()
    };
    let tables = bind(&sections.tables)?;
    let mut made = |list: &[Tags]| -> Result<Vec<Made>, StructureError> {
        list.iter()
            .map(|tags| {
                check_loading(&Parts::new(tags, r12))?;
                let entity = entity_from(tags, r12)?;
                let (parts, bound) = bind(std::slice::from_ref(tags))?.remove(0);
                Ok(Made { entity: Entity { handle: bound.handle.clone(), ..entity }, parts, bound })
            })
            .collect()
    };
    let entities = made(&sections.entities)?;
    let blocks = made(&sections.blocks)?;
    let objects = bind(&sections.objects)?;
    // the tables
    // the handles of the layouts the block records name
    let mut links: HashMap<String, String> = HashMap::new();
    let mut emptied: Vec<String> = Vec::new();
    let mut loaded: Vec<String> = Vec::new();
    // whether each layer names its plot style
    let mut plotstyled: HashMap<String, bool> = HashMap::new();
    let mut table = String::new();
    for (parts, bound) in &tables {
        if parts.kind() == "TABLE" {
            table = parts.subclasses[0].iter().find(|t| t.code == 2).map(s).unwrap_or_default();
            if !TABLE_ORDER.contains(&table.as_str()) {
                return Err(StructureError(vecscribe_text::repr(&table)));
            }
            loaded.push(table.clone());
        }
        if parts.kind() != table {
            continue;
        }
        let named = match parts.kind() {
            "LTYPE" | "APPID" | "VPORT" => parts.sub(2).iter().any(|t| t.code == 2),
            "LAYER" | "VIEW" | "UCS" | "BLOCK_RECORD" => parts.all().any(|t| t.code == 2),
            _ => true,
        };
        if !named {
            return Err(StructureError("name has to be a string, got <class 'NoneType'>".to_owned()));
        }
        match parts.kind() {
            "LAYER" => {
                let mut l =
                    Layer { name: String::new(), flags: 0, color: 7, linetype: "Continuous".to_owned(), lineweight: -3, plot: 1 };
                for t in parts.all() {
                    match t.code {
                        2 => l.name = s(t),
                        70 => l.flags = i(t),
                        62 => l.color = i(t),
                        6 => l.linetype = s(t),
                        370 => l.lineweight = i(t),
                        290 => l.plot = i(t),
                        _ => {}
                    }
                }
                plotstyled.insert(key(&l.name), parts.all().any(|t| t.code == 390));
                put(&mut doc.layers, l, |l| &l.name);
            }
            "LTYPE" => {
                let tags = parts.sub(2);
                let name = tags.iter().rev().find(|t| t.code == 2).map(|t| s(t)).unwrap_or_default();
                let pattern_tags: Vec<&Tag> = tags.iter().copied().filter(|t| !matches!(t.code, 2 | 3 | 70)).collect();
                let linetype = Linetype { name, pattern: simplified_pattern(&pattern_tags) };
                put(&mut doc.linetypes, linetype, |l| &l.name);
            }
            "STYLE" => {
                let mut st = Style {
                    name: "Standard".to_owned(),
                    flags: 0,
                    width: 1.0,
                    oblique: 0.0,
                    height: 0.0,
                    font: "txt".to_owned(),
                };
                for t in parts.all() {
                    match t.code {
                        2 => st.name = s(t),
                        70 => st.flags = i(t),
                        40 => st.height = f(t),
                        41 => st.width = f(t),
                        50 => st.oblique = f(t),
                        3 => st.font = s(t),
                        _ => {}
                    }
                }
                // a file of shapes has no name
                if !(st.name.is_empty() && st.flags & 1 != 0) {
                    put(&mut doc.styles, st, |st| &st.name);
                }
            }
            "DIMSTYLE" => {
                let tags: Vec<Tag> = parts.sub(2).into_iter().cloned().collect();
                let name = tags.iter().rev().find(|t| t.code == 2).map(s).unwrap_or_else(|| "Standard".to_owned());
                // the names of the arrows and of the line type come in the second loading stage
                put(&mut doc.dimstyles, DimStyle { name, tags, leader_block: Some(String::new()), linetype: None }, |d| &d.name);
            }
            "BLOCK_RECORD" => {
                let last = |code: i32| parts.all().filter(|t| t.code == code).last().map(s);
                links.insert(bound.handle.clone(), last(340).unwrap_or_else(|| "0".to_owned()));
                put(&mut doc.block_records, (bound.handle.clone(), last(2).unwrap_or_default()), |(_, name)| name);
                if !database.keeps(bound) {
                    // the auditor gives the record a new handle, and takes what has the old one for strangers
                    emptied.push(bound.handle.clone());
                }
            }
            _ => {}
        }
    }
    // `_reset_not_loaded_tables`, then `_create_required_block_records`: new entities, with new handles
    for name in ["LAYER", "LTYPE", "APPID", "DIMSTYLE", "STYLE", "UCS", "VIEW", "VPORT", "BLOCK_RECORD"] {
        if !loaded.iter().any(|t| t == name) {
            database.add("TABLE", DxfName::Text(name.to_owned()));
        }
    }
    for name in ["*Model_Space", "*Paper_Space"] {
        let k = key(name);
        if !doc.block_records.iter().any(|(_, n)| key(n) == k) {
            let handle = database.add("BLOCK_RECORD", DxfName::Text(name.to_owned()));
            doc.block_records.push((handle, name.to_owned()));
        }
    }
    // what the audit of the blocks throws away, by handle, wherever it is, even where its handle has been taken
    let mut trashed: Vec<String> = Vec::new();
    // the blocks, each with the number of its `BLOCK` in the database
    let mut heads: Vec<(usize, String)> = Vec::new();
    let mut block: Option<Block> = None;
    let mut head = 0;
    let mut trashed_here: Vec<String> = Vec::new();
    for made in link(blocks)? {
        let parts = &made.parts;
        match parts.kind() {
            "BLOCK" => {
                let mut b = Block {
                    name: String::new(),
                    base_point: NULLVEC,
                    layer: "0".to_owned(),
                    entities: Vec::new(),
                    record: String::new(),
                    headless: false,
                };
                for t in parts.all() {
                    match t.code {
                        2 => b.name = s(t),
                        10 => b.base_point = p(t),
                        8 => b.layer = s(t),
                        _ => {}
                    }
                }
                if parts.r12 {
                    match key(&b.name).as_str() {
                        "$model_space" => b.name = "*Model_Space".to_owned(),
                        "$paper_space" => b.name = "*Paper_Space".to_owned(),
                        _ => {}
                    }
                }
                b.record = parts.owner();
                if b.name.is_empty() {
                    // recover_block_name
                    b.name = doc.block_record_name(&b.record).unwrap_or_default().to_owned();
                }
                block = Some(b);
                head = made.bound.id;
                trashed_here.clear();
            }
            "ENDBLK" => {
                if let Some(b) = block.take()
                    && !b.name.is_empty()
                {
                    let k = key(&b.name);
                    heads.retain(|(_, name)| *name != k);
                    heads.push((head, k.clone()));
                    trashed.append(&mut trashed_here);
                    if !doc.block_records.iter().any(|(_, name)| key(name) == k) {
                        // a file of R12, or one that lost its table of block records
                        let handle = database.add("BLOCK_RECORD", DxfName::Text(b.name.clone()));
                        doc.block_records.push((handle, b.name.clone()));
                    }
                    match doc.blocks.iter_mut().find(|old| key(&old.name) == k) {
                        // a block defined again: its new head, and the entities of both
                        Some(old) => {
                            let entities = std::mem::take(&mut old.entities);
                            *old = b;
                            old.entities.splice(0..0, entities);
                        }
                        None => doc.blocks.push(b),
                    }
                }
            }
            _ => {
                if let Some(b) = block.as_mut() {
                    if trashed_by_audit(&made.entity) {
                        trashed_here.push(made.bound.handle.clone());
                    }
                    if database.keeps(&made.bound) {
                        b.entities.push(made.entity);
                    }
                }
            }
        }
    }
    // `_reconstruct_orphaned_block_records`: an empty block for a record without one
    let orphans: Vec<(String, String)> =
        doc.block_records.iter().filter(|(_, name)| doc.block(name).is_none()).cloned().collect();
    for (record, name) in orphans {
        database.add("BLOCK", DxfName::Text(name.clone()));
        database.add("ENDBLK", DxfName::Unsupported("ENDBLK".to_owned()));
        doc.blocks.push(Block {
            name,
            base_point: NULLVEC,
            layer: "0".to_owned(),
            entities: Vec::new(),
            record,
            headless: false,
        });
    }
    // the entities: on paper by their owner, else by their flag
    let model = doc.block_records.iter().find(|(_, n)| key(n) == "*model_space").map(|(h, _)| h.clone());
    let paper = doc.block_records.iter().find(|(_, n)| key(n) == "*paper_space").map(|(h, _)| h.clone());
    for space in ["*Model_Space", "*Paper_Space"] {
        let found = doc.block(space).map(|b| b.entities.clone()).unwrap_or_default();
        if space == "*Model_Space" { doc.modelspace = found } else { doc.paperspace = found }
    }
    for made in link(entities)? {
        if trashed_by_audit(&made.entity) {
            trashed.push(made.bound.handle.clone());
        }
        if !database.keeps(&made.bound) {
            continue;
        }
        let entity = made.entity;
        let on_paper = if model.as_deref() == Some(entity.owner.as_str()) && !entity.owner.is_empty() {
            false
        } else if paper.as_deref() == Some(entity.owner.as_str()) && !entity.owner.is_empty() {
            true
        } else {
            entity.graphic.paperspace.unwrap_or(0) != 0
        };
        if on_paper { doc.paperspace.push(entity) } else { doc.modelspace.push(entity) }
    }
    doc.objects = std::sync::Arc::new(Objects::load(&sections, r12));
    for handle in &emptied {
        let Some(name) = doc.block_record_name(handle).map(key) else { continue };
        match name.as_str() {
            "*model_space" => doc.modelspace.clear(),
            "*paper_space" => doc.paperspace.clear(),
            _ => doc.blocks.iter_mut().filter(|b| key(&b.name) == name).for_each(|b| b.entities.clear()),
        }
    }
    // `_2nd_loading_stage`: `post_load_hook` of the dimension styles names their arrows and line types
    second_stage(&mut doc, &database)?;
    doc.handle_names = database.names();
    mtext::link(&mut doc)?;
    // the layouts: the model, and those on paper in the order of the dictionary of layouts
    let found = layouts(&objects, &doc, &database, links)?;
    if found.restored
        && let Some(e) = doc.modelspace.iter().chain(&doc.paperspace).find(|e| on_no_layout(&e.kind))
    {
        return Err(StructureError(format!("Invalid DXF attribute \"paperspace\" for entity {}", e.kind)));
    }
    for (name, block) in found.names {
        if name != "MODEL" {
            doc.layouts.push(block);
        } else if key(&block) != "*model_space" {
            doc.modelspace = match key(&block).as_str() {
                "*paper_space" => doc.paperspace.clone(),
                _ => doc.block(&block).map(|b| b.entities.clone()).unwrap_or_default(),
            };
        }
    }
    // `_finalize_setup`: the layers "0" and "Defpoints" it makes, and every layer that names no plot style, take the plot
    // style "Normal"
    let wants_plotstyle = doc.layer("0").is_none() || doc.layer("Defpoints").is_none() || plotstyled.values().any(|has| !has);
    if wants_plotstyle && !doc.objects.has_normal_plotstyle(&|h| database.get(h).map(|(_, k)| k.to_owned())) {
        return Err(StructureError("'Normal'".to_owned()));
    }
    required_entries(&mut doc);
    rare::resolve(&mut doc)?;
    // `Auditor.run`: the blocks audited, then the trash emptied by handles; what has a handle last is destroyed,
    // which may be a `BLOCK`, or an entity
    for handle in &trashed {
        let Some((id, kind)) = database.get(handle) else { continue };
        if kind == "BLOCK" {
            if let Some((_, name)) = heads.iter().find(|(h, _)| *h == id) {
                doc.blocks.iter_mut().filter(|b| key(&b.name) == *name).for_each(|b| b.headless = true);
            }
        } else {
            let gone = |e: &Entity| e.handle != *handle;
            doc.modelspace.retain(gone);
            doc.paperspace.retain(gone);
            doc.blocks.iter_mut().for_each(|b| b.entities.retain(gone));
        }
    }
    audit(&mut doc);
    // the content of a layout an INSERT names is needed in its block too, and so where a LEADER may have it as arrow
    for space in ["*model_space", "*paper_space"] {
        let names = |e: &Entity| matches!(&e.data, Data::Insert(ins) if key(&ins.name) == space) || e.kind == "LEADER";
        if doc.modelspace.iter().chain(&doc.paperspace).chain(doc.blocks.iter().flat_map(|b| &b.entities)).any(names) {
            let content = if space == "*model_space" { doc.modelspace.clone() } else { doc.paperspace.clone() };
            doc.blocks.iter_mut().filter(|b| key(&b.name) == space).for_each(|b| b.entities.clone_from(&content));
        }
    }
    Ok(doc)
}

/// An entity of the file with its tags and its place in the database.
struct Made {
    entity: Entity,
    parts: Parts,
    bound: Bound,
}

/// An entry of a table: the last one of a name counts, in the place of the first.
fn put<T>(list: &mut Vec<T>, entry: T, name: fn(&T) -> &str) {
    let k = key(name(&entry));
    match list.iter_mut().find(|old| key(name(old)) == k) {
        Some(old) => *old = entry,
        None => list.push(entry),
    }
}

/// `entity_linker`: the VERTEX of a POLYLINE and the ATTRIB of an INSERT in their entity.
fn link(list: Vec<Made>) -> Result<Vec<Made>, StructureError> {
    let mut out: Vec<Made> = Vec::new();
    let mut expected: Option<&str> = None;
    for made in list {
        let kind = made.parts.kind();
        if let Some(part) = expected {
            if kind == "SEQEND" {
                expected = None;
            } else if kind == part {
                match out.last_mut().map(|main| &mut main.entity.data) {
                    Some(Data::Polyline { vertices, .. }) => {
                        if let Data::Polyline { vertices: v, .. } = made.entity.data {
                            vertices.extend(v);
                        }
                    }
                    Some(Data::Insert(ins)) => ins.attribs.push(made.entity),
                    _ => {}
                }
            } else {
                return Err(StructureError(format!("Expected DXF entity {kind} or SEQEND")));
            }
            continue;
        }
        if kind == "POLYLINE" {
            expected = Some("VERTEX");
        } else if kind == "INSERT" && made.parts.all().filter(|t| t.code == 66).last().is_some_and(|t| i(t) != 0) {
            expected = Some("ATTRIB");
        }
        out.push(made);
    }
    Ok(out)
}

/// `_create_required_table_entries`: layer 0, the line types BYBLOCK, BYLAYER and CONTINUOUS, the style and the
/// dimension style Standard.
fn required_entries(doc: &mut Doc) {
    if doc.layer("0").is_none() {
        doc.layers.push(Layer {
            name: "0".to_owned(),
            flags: 0,
            color: 7,
            linetype: "Continuous".to_owned(),
            lineweight: -3,
            plot: 1,
        });
    }
    for name in ["ByBlock", "ByLayer", "Continuous"] {
        let k = key(name);
        if !doc.linetypes.iter().any(|l| key(&l.name) == k) {
            doc.linetypes.push(Linetype { name: name.to_owned(), pattern: Vec::new() });
        }
    }
    if doc.style("Standard").is_none() {
        doc.styles.push(Style {
            name: "Standard".to_owned(),
            flags: 0,
            width: 1.0,
            oblique: 0.0,
            height: 0.0,
            font: "txt".to_owned(),
        });
    }
    if doc.dimstyle("Standard").is_none() {
        doc.dimstyles.push(DimStyle {
            name: "Standard".to_owned(),
            tags: Vec::new(),
            leader_block: Some(String::new()),
            linetype: None,
        });
    }
}

fn audit_entity(doc: &Doc, e: &mut Entity) {
    let g = &mut e.graphic;
    if let Some(lt) = &g.linetype {
        let k = key(lt);
        if k != "bylayer" && k != "byblock" && !doc.linetypes.iter().any(|l| key(&l.name) == k) {
            g.linetype = None;
        }
    }
    if let Some(c) = g.color
        && !(0..=257).contains(&c)
    {
        g.color = None;
    }
    g.lineweight = g.lineweight.map(fix_lineweight);
    let null = |v: &Vec3| NULLVEC.isclose(*v, 1e-9, 1e-12);
    match &mut e.data {
        Data::Line { extrusion, .. }
        | Data::Circle { extrusion, .. }
        | Data::Arc { extrusion, .. }
        | Data::Ellipse { extrusion, .. }
        | Data::Point { extrusion, .. }
        | Data::LwPolyline { extrusion, .. }
        | Data::Polyline { extrusion, .. } => {
            if null(extrusion) {
                *extrusion = Z_AXIS;
            }
        }
        Data::Solid { extrusion, .. } => {
            if null(extrusion) {
                *extrusion = Z_AXIS;
            }
        }
        Data::Text(t) => {
            if null(&t.extrusion) {
                t.extrusion = Z_AXIS;
            }
            if let Some(st) = &t.style
                && doc.style(st).is_none()
                && !doc.styles.iter().any(|x| x.name == *st)
            {
                t.style = None;
            }
        }
        Data::MText(t) => {
            if null(&t.extrusion) {
                t.extrusion = Z_AXIS;
            }
            if let Some(st) = &t.style
                && doc.style(st).is_none()
            {
                t.style = None;
            }
        }
        Data::Insert(ins) => {
            if null(&ins.extrusion) {
                ins.extrusion = Z_AXIS;
            }
            ins.attribs.retain(|a| remains(doc, a));
            for a in &mut ins.attribs {
                audit_entity(doc, a);
            }
        }
        Data::Spline(Spline { extrusion, .. }) | Data::Hatch(Hatch { extrusion, .. }) if null(extrusion) => *extrusion = Z_AXIS,
        _ => {}
    }
    if let Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion } = &mut e.data {
        if ratio.abs() < 1.0 + 1e-9 {
            *ratio = clamp_axis_ratio(*ratio);
        } else if ratio.abs() > 1.0
            && let Some(mut el) =
                ConstructionEllipse::new(*center, *major_axis, *extrusion, *ratio, *start_param, *end_param, true)
        {
            el.swap_axis();
            (*major_axis, *start_param, *end_param) = (el.major_axis, el.start_param, el.end_param);
            *ratio = clamp_axis_ratio(vecscribe_geometry::python::max(el.ratio, 1e-6));
        }
    }
    if let Data::Spline(sp) = &mut e.data
        && sp.control_points.is_empty()
    {
        // they have no meaning beside points to pass through
        sp.knots.clear();
        sp.weights.clear();
    }
}

/// `DimStyle.post_load_hook`: the handles of the arrows and of the line type turned into the names of what has them.
///
/// # Errors
/// `DXFAttributeError` for an arrow handle of something without a name.
fn second_stage(doc: &mut Doc, database: &Database) -> Result<(), StructureError> {
    for style in &mut doc.dimstyles {
        let handle = |code: i32| {
            style.tags.iter().rev().find(|t| t.code == code).map(|t| t.text().to_owned()).filter(|h| !h.is_empty() && h != "0")
        };
        let mut leader_block = Some(String::new());
        for code in [342, 343, 344, 341] {
            let named = match handle(code).and_then(|h| database.name(&h)) {
                None => Some(String::new()),
                Some(DxfName::Text(name)) => Some(name.clone()),
                Some(DxfName::Missing) => None,
                Some(DxfName::Unsupported(kind)) => return Err(StructureError(DxfName::unsupported(kind))),
            };
            if code == 341 {
                leader_block = named;
            }
        }
        let linetype = match handle(345).and_then(|h| database.name(&h)) {
            Some(DxfName::Text(name)) => Some(name.clone()),
            _ => None,
        };
        style.leader_block = leader_block;
        style.linetype = linetype;
    }
    Ok(())
}

/// Whether the audit of the blocks throws an entity away: one that is not graphic, or an ATTRIB of no INSERT.
fn trashed_by_audit(e: &Entity) -> bool {
    e.kind == "ATTRIB" || matches!(e.data, Data::Proxy { graphical: false, .. } | Data::Table { graphical: false, .. })
}

/// Whether the auditor leaves an entity in the drawing.
fn remains(doc: &Doc, e: &Entity) -> bool {
    match &e.data {
        Data::Insert(ins) => doc.block(&ins.name).is_some(),
        Data::Leader(l) => l.vertices.len() >= 2,
        Data::Dimension(d) => d.geometry.as_deref().is_some_and(|name| doc.block(name).is_some()) || e.kind != "DIMENSION",
        Data::Ellipse { major_axis, .. } => !major_axis.is_null(),
        Data::Text(t) => t.tagged || e.kind == "TEXT",
        Data::Spline(sp) => {
            let Ok(order) = usize::try_from(sp.degree.saturating_add(1)) else { return false };
            let points = sp.control_points.len();
            if sp.degree < 1 {
                false
            } else if points > 0 {
                points >= order && sp.knots.len() >= points + order && (sp.weights.is_empty() || sp.weights.len() == points)
            } else {
                // two points more come of the tangents
                sp.fit_points.len() >= (order - 2).max(2)
            }
        }
        Data::Hatch(h) => h.paths.iter().all(|path| match path {
            BoundaryPath::Polyline { .. } => true,
            BoundaryPath::Edges { edges, .. } => edges.iter().all(|edge| match edge {
                Edge::Spline { control_points, fit_points, .. } if control_points.is_empty() => fit_points.len() >= 2,
                Edge::Spline { degree, knots, control_points, .. } => {
                    let count = i64::try_from(control_points.len()).unwrap_or(i64::MAX);
                    let order = degree.saturating_add(1);
                    order <= count && i64::try_from(knots.len()) == Ok(count.saturating_add(order))
                }
                _ => true,
            }),
        }),
        _ => rare::kept(e),
    }
}

/// The repairs of `Auditor.run` that change what is drawn.
fn audit(doc: &mut Doc) {
    let snapshot = doc.clone();
    // an ATTRIB of no INSERT is removed as well
    let defined = |e: &Entity| e.kind != "ATTRIB" && remains(&snapshot, e);
    doc.modelspace.retain(defined);
    doc.paperspace.retain(defined);
    for b in &mut doc.blocks {
        b.entities.retain(defined);
    }
    for e in &mut doc.modelspace {
        audit_entity(&snapshot, e);
    }
    for e in &mut doc.paperspace {
        audit_entity(&snapshot, e);
    }
    for b in &mut doc.blocks {
        for e in &mut b.entities {
            audit_entity(&snapshot, e);
        }
    }
}
