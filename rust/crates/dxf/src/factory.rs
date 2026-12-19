//! `factory.new` of ezdxf for the entities it makes while it draws: its attributes checked, and repaired where ezdxf
//! repairs them.

use crate::doc::{BYLAYER, BoundaryPath, Data, Doc, Entity, Graphic, Hatch, fix_lineweight, key};
use crate::math::{NULLVEC, Vec3, Z_AXIS};
use crate::spline::Fail;

fn invalid(value: &str, attribute: &str, kind: &str) -> Fail {
    ("DXFValueError".to_owned(), format!("Invalid value {value} for attribute \"{attribute}\" in entity {kind}(#None)."))
}

/// `validator.is_valid_table_name`.
pub(crate) fn is_valid_table_name(name: &str) -> bool {
    !name.replace("\\U+", "").replace("\\M+", "").contains(['<', '>', '/', '\\', '"', ':', ';', '?', '*', '=', '`'])
}

/// `validator.is_valid_layer_name`: a table name, or one with an asterisk before it.
fn is_valid_layer_name(name: &str) -> bool {
    name.strip_prefix('*').is_some_and(|rest| !rest.is_empty() && is_valid_table_name(rest)) || is_valid_table_name(name)
}

/// The graphic attributes of a new entity, checked.
///
/// # Errors
/// `DXFValueError` for a name or a transparency ezdxf does not take.
pub(crate) fn graphic(kind: &str, g: &Graphic) -> Result<Graphic, Fail> {
    let mut g = g.clone();
    if !is_valid_layer_name(&g.layer) {
        return Err(invalid(&g.layer, "layer", kind));
    }
    if let Some(name) = &g.linetype
        && !is_valid_table_name(name)
    {
        return Err(invalid(name, "linetype", kind));
    }
    if let Some(t) = g.transparency
        && t != 0x0100_0000
        && t & 0x0200_0000 == 0
    {
        return Err(invalid(&t.to_string(), "transparency", kind));
    }
    g.color = g.color.map(|c| if (0..=257).contains(&c) { c } else { BYLAYER });
    g.lineweight = g.lineweight.map(fix_lineweight);
    g.ltscale = g.ltscale.map(|s| if s > 0.0 { s } else { 1.0 });
    Ok(g)
}

/// `factory.new(kind, attribs)`: an entity of no document.
///
/// # Errors
/// As [`graphic`].
pub(crate) fn new(kind: &str, g: &Graphic, data: Data) -> Result<Entity, Fail> {
    Ok(Entity {
        kind: kind.to_owned(),
        handle: String::new(),
        owner: String::new(),
        graphic: graphic(kind, g)?,
        data,
        xdata: Vec::new(),
    })
}

/// `factory.new(kind, attribs, doc)`: an entity of a document, which has to have its line type.
///
/// # Errors
/// As [`graphic`], and `DXFInvalidLineType`.
pub(crate) fn new_in(doc: &Doc, kind: &str, g: &Graphic, data: Data) -> Result<Entity, Fail> {
    Ok(Entity {
        kind: kind.to_owned(),
        handle: String::new(),
        owner: String::new(),
        graphic: graphic_in(doc, kind, g)?,
        data,
        xdata: Vec::new(),
    })
}

/// The graphic attributes of a new entity of a document, checked: `post_new_hook` wants its line type to exist.
///
/// # Errors
/// As [`graphic`], and `DXFInvalidLineType`.
pub(crate) fn graphic_in(doc: &Doc, kind: &str, g: &Graphic) -> Result<Graphic, Fail> {
    let g = graphic(kind, g)?;
    let name = g.linetype.as_deref().unwrap_or("BYLAYER");
    let k = key(name);
    if !doc.linetypes.iter().any(|l| key(&l.name) == k) {
        return Err(("DXFInvalidLineType".to_owned(), format!("Linetype \"{name}\" not defined.")));
    }
    Ok(g)
}

/// The attribute `extrusion`, its default for a null vector.
pub(crate) fn extrusion(v: Vec3) -> Vec3 {
    if v.near(NULLVEC) { Z_AXIS } else { v }
}

/// A HATCH as ezdxf makes it by itself: solid, with one boundary.
pub(crate) fn solid_hatch(elevation: f64, normal: Vec3, path: BoundaryPath) -> Hatch {
    Hatch {
        elevation: Vec3::new(0.0, 0.0, elevation),
        extrusion: extrusion(normal),
        pattern_name: "SOLID".to_owned(),
        solid_fill: 1,
        hatch_style: 0,
        pattern_type: 1,
        pattern_angle: 0.0,
        pattern_scale: 1.0,
        pattern_double: 0,
        paths: vec![path],
        pattern: None,
        gradient: false,
        offset: None,
    }
}
