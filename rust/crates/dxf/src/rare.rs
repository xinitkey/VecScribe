//! Loading of the entities seldom found in drawings, each as the class of ezdxf that draws it, if any does.

use std::sync::Arc;

use crate::doc::{Data, Doc, Entity, Graphic, Insert, Parts, Wipeout, f, graphic_fast, graphic_simple, i, p, s, wipeout_from};
use crate::loader::StructureError;
use crate::math::{Matrix44, NULLVEC, Vec3, Z_AXIS};
use crate::transform::{TransformError, transform_insert, transform_wipeout, without_place};
use crate::{mesh, mline, proxy};

/// What of an entity that is not drawn may stop the drawing when a block moves it.
#[derive(Debug, Clone, PartialEq)]
pub enum Undrawn {
    /// An IMAGE: ezdxf moves it, though VecScribe has it drawn nowhere.
    Image {
        image: Wipeout,
        /// The handle of its IMAGEDEF.
        definition: Option<String>,
    },
    /// SHAPE: ezdxf asks it for an attribute it has not.
    Shape,
    /// LIGHT: whether it has its two places.
    Light(bool),
    /// An entity moved without any failure.
    Sound,
    /// An underlay: its place, its scales, its angle.
    Underlay(Box<Insert>),
}

impl Undrawn {
    /// `entity.transform(m)`.
    ///
    /// # Errors
    /// What ezdxf raises.
    pub(crate) fn transform(&mut self, m: &Matrix44) -> Result<(), TransformError> {
        let fail = |name: &str, message: &str| Err(TransformError::Fail(name.to_owned(), message.to_owned()));
        match self {
            Self::Image { image, .. } => transform_wipeout(image, m),
            Self::Shape => fail("DXFAttributeError", "Invalid DXF attribute \"x_scale\" for entity SHAPE"),
            Self::Light(true) | Self::Sound => Ok(()),
            Self::Light(false) => Err(without_place()),
            // what would be an INSERT is taken for one: `assert block_ref.dxftype() == "INSERT"`
            Self::Underlay(u) => match transform_insert(u, m) {
                Err(TransformError::InsertTransformation) => fail("AssertionError", ""),
                result => result,
            },
        }
    }
}

/// The entities ezdxf has classes for that its frontend does not draw, and that it moves without any failure.
const NOT_DRAWN: [&str; 11] = [
    "3DSOLID",
    "BODY",
    "EXTRUDEDSURFACE",
    "HELIX",
    "LOFTEDSURFACE",
    "PLANESURFACE",
    "REGION",
    "REVOLVEDSURFACE",
    "SURFACE",
    "SWEPTSURFACE",
    "TOLERANCE",
];

/// An entity of a kind `entity_from` does not know.
///
/// # Errors
/// What ezdxf raises for a broken structure.
pub(crate) fn load(parts: &Parts) -> Result<(Graphic, Data), StructureError> {
    let kind = parts.kind();
    check(parts)?;
    let mut graphic = graphic_fast(parts);
    let data = match kind {
        "MLINE" => {
            let (g, m) = mline::load(parts);
            return Ok((g, Data::MLine(m)));
        }
        "MESH" => Data::Mesh(mesh::load(parts, &mut graphic)?),
        "OLE2FRAME" => {
            let tags = parts.subclasses.get(2).map_or(&[][..], Vec::as_slice);
            let corner = |code: i32| tags.iter().find(|t| t.code == code).map(p);
            Data::Ole2Frame(corner(10).zip(corner(11)))
        }
        "ACAD_PROXY_ENTITY" => Data::Proxy { graphic: proxy::of_proxy_entity(parts), graphical: true },
        "IMAGE" => {
            let (w, g) = wipeout_from(parts)?;
            let definition = parts.sub(2).iter().rev().find(|t| t.code == 340).map(|t| s(t));
            return Ok((g, Data::Undrawn(Undrawn::Image { image: w, definition })));
        }
        "SHAPE" => return Ok((graphic_simple(parts), Data::Undrawn(Undrawn::Shape))),
        "LIGHT" => {
            let tags = parts.sub(2);
            Data::Undrawn(Undrawn::Light([10, 11].iter().all(|code| tags.iter().any(|t| t.code == *code))))
        }
        "PDFUNDERLAY" | "PDFREFERENCE" | "DWFUNDERLAY" | "DGNUNDERLAY" => {
            let mut u = Insert {
                name: String::new(),
                insert: NULLVEC,
                placed: true,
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
            for t in parts.sub(2) {
                match t.code {
                    10 => u.insert = p(t),
                    41 => u.xscale = f(t),
                    42 => u.yscale = f(t),
                    43 => u.zscale = f(t),
                    50 => u.rotation = f(t),
                    210 => u.extrusion = p(t),
                    _ => {}
                }
            }
            Data::Undrawn(Undrawn::Underlay(Box::new(u)))
        }
        "SEQEND" => Data::Other,
        _ if NOT_DRAWN.contains(&kind) => Data::Undrawn(Undrawn::Sound),
        // the tag storage of ezdxf: without any graphic attribute, only its place on the model or on paper
        _ => {
            let acdb_entity = parts.subclasses.iter().find(|t| t.first().is_some_and(|t| t.text() == "AcDbEntity"));
            let paperspace = acdb_entity.and_then(|t| t.iter().find(|t| t.code == 67)).map(i);
            let data = if kind == "ACAD_TABLE" {
                let (mut geometry, mut insert) = (String::new(), NULLVEC);
                for t in parts.sub(2) {
                    match t.code {
                        2 => geometry = s(t),
                        10 => insert = p(t),
                        _ => {}
                    }
                }
                Data::Table { geometry, insert, graphical: acdb_entity.is_some() }
            } else {
                Data::Proxy { graphic: proxy::of_tag_storage(parts), graphical: acdb_entity.is_some() }
            };
            return Ok((Graphic { paperspace, ..Graphic::default() }, data));
        }
    };
    Ok((graphic, data))
}

/// Whether `audit` leaves an entity of this module where it is.
pub(crate) fn kept(e: &Entity) -> bool {
    match &e.data {
        Data::Mesh(m) => !m.vertices.is_empty() && !m.faces.is_empty(),
        // what is only stored has to say it is graphical
        Data::Proxy { graphical, .. } | Data::Table { graphical, .. } => *graphical,
        _ => true,
    }
}

/// What the classes of undrawn entities raise for a structure they cannot read.
fn check(parts: &Parts) -> Result<(), StructureError> {
    let kind = parts.kind();
    let out_of_range = || Err(StructureError("list index out of range".to_owned()));
    let subclasses = if parts.r12 { 1 } else { parts.subclasses.len() };
    // the 4 × 4 values of each code
    let matrices: &[i32] = match kind {
        "3DSOLID" | "BODY" | "REGION" | "SURFACE" | "PLANESURFACE" => &[],
        "EXTRUDEDSURFACE" => &[40, 46, 47],
        "LOFTEDSURFACE" => &[40],
        "REVOLVEDSURFACE" => &[42],
        "SWEPTSURFACE" => &[40, 41, 46, 47],
        "HELIX" if subclasses < 3 => {
            return Err(StructureError(format!("missing 'AcDbSpline' subclass in SPLINE(#{})", parts.handle())));
        }
        "PDFUNDERLAY" | "PDFREFERENCE" | "DWFUNDERLAY" | "DGNUNDERLAY" if subclasses < 3 => {
            let handle = parts.handle();
            return Err(StructureError(format!("missing 'AcDbUnderlayReference' subclass in {kind}(#{handle})")));
        }
        _ => return Ok(()),
    };
    if subclasses < 3 || !matrices.is_empty() && subclasses < 5 {
        return out_of_range();
    }
    if matrices.iter().any(|code| parts.subclasses[4].iter().filter(|t| t.code == *code).count() != 16) {
        return Err(StructureError("Invalid transformation matrix.".to_owned()));
    }
    Ok(())
}

/// What `post_load_hook` and `audit` make of the entities of this module, with the whole document at hand.
///
/// # Errors
/// What ezdxf raises for a broken object, or while it mends an MLINE.
pub(crate) fn resolve(doc: &mut Doc) -> Result<(), StructureError> {
    let objects = Arc::clone(&doc.objects);
    let mline_styles = mline::Styles::load(doc)?;
    let entity = |e: &mut Entity| {
        if let Data::MLine(m) = &mut e.data {
            m.audit(&mline_styles)?;
        }
        // an IMAGE without its IMAGEDEF is destroyed
        if let Data::Undrawn(Undrawn::Image { definition, .. }) = &e.data
            && !definition.as_ref().is_some_and(|h| objects.has_handle(h))
        {
            e.data = Data::Other;
        }
        Ok(())
    };
    doc.modelspace.iter_mut().chain(&mut doc.paperspace).try_for_each(entity)?;
    doc.blocks.iter_mut().flat_map(|b| &mut b.entities).try_for_each(entity)
}

/// The corners of `bbox.rect_vertices()` of an OLE2FRAME: none for one without an extent in all directions.
#[must_use]
pub fn ole_frame_corners(corners: Option<(Vec3, Vec3)>) -> Vec<Vec3> {
    let Some((a, b)) = corners else { return Vec::new() };
    let (min, max) = (Vec3::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)), Vec3::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)));
    let size = max - min;
    if size.x * size.y * size.z == 0.0 {
        return Vec::new();
    }
    vec![Vec3::xy(min.x, min.y), Vec3::xy(max.x, min.y), Vec3::xy(max.x, max.y), Vec3::xy(min.x, max.y)]
}
