//! The entities ezdxf breaks into others before it draws them, and the few that are lines and areas of their own:
//! MESH, MPOLYGON, OLE2FRAME, ACAD_TABLE, MLINE, MULTILEADER and proxy graphics.

use crate::doc::{Data, Entity, Hatch};
use crate::frontend::{Backend, Error, Frontend, Properties};
use crate::math::{Matrix44, Vec3};
use crate::mesh::Mesh;
use crate::path::{Ocs, Path, from_vertices};
use crate::transform;
use crate::{hatch, proxy};

fn draw_error((name, message): (String, String)) -> Error {
    Error::Draw(name, message)
}

/// `ProxyGraphicError`, which stops the entities of an object of a program.
const PROXY_ERROR: &str = "ProxyGraphicError";

/// `draw_composite_entity` of anything but an INSERT: an error in a proxy graphic ends it, what is drawn stays.
pub(crate) fn proxy_errors_passed(result: Result<(), Error>) -> Result<(), Error> {
    match result {
        Err(Error::Draw(name, _)) if name == PROXY_ERROR => Ok(()),
        result => result,
    }
}

/// `CopyNotSupported` for an entity ezdxf cannot copy.
pub(crate) fn not_copied(e: &Entity) -> Option<Error> {
    let what = match &e.data {
        Data::Proxy { .. } if e.kind == "ACAD_PROXY_ENTITY" => e.kind.clone(),
        Data::Ole2Frame(_) => e.kind.clone(),
        Data::Proxy { .. } | Data::Table { .. } => format!("tag storage {}", e.kind),
        _ => return None,
    };
    Some(Error::Draw("CopyNotSupported".to_owned(), format!("Copying of {what} not supported.")))
}

impl<B: Backend> Frontend<'_, B> {
    /// `draw_mesh_entity`: each face a closed path.
    pub(crate) fn draw_mesh(&mut self, mesh: &Mesh, properties: &Properties) -> Result<(), Error> {
        for face in mesh.faces().map_err(draw_error)? {
            self.draw_path(&from_vertices(&face, true), properties)?;
        }
        Ok(())
    }

    /// `draw_mpolygon_entity`: its filling, then the line of each loop.
    pub(crate) fn draw_mpolygon(&mut self, h: &Hatch, properties: &Properties) -> Result<(), Error> {
        let ocs = Ocs::new(h.extrusion);
        let loops = hatch::mpolygon_loops(h, &ocs).map_err(draw_error)?;
        let mut properties = properties.clone();
        let name = h.pattern_name.to_uppercase();
        let mut solid = h.solid_fill != 0;
        if !solid && !name.is_empty() && name != "SOLID" {
            solid = !self.draw_hatch_pattern(h, &loops, &properties)?;
            if h.pattern.as_ref().is_some_and(|p| !p.is_empty()) {
                // the pattern takes the dashes from the line of the loops as well
                properties.linetype_pattern.clear();
            }
        }
        if solid {
            // `ignore_text_boxes`
            let filled: Vec<Path> = loops.iter().filter(|p| !p.user_data.is_some_and(|u| u.textbox)).cloned().collect();
            self.draw_filled_paths(&filled)?;
        }
        loops.iter().try_for_each(|p| self.draw_path(p, &properties))
    }

    /// `AcadTableBlockContent.__virtual_entities__`: the entities of the block of the table, moved to its place, each
    /// given to `then`.
    fn table_content(
        &mut self,
        geometry: &str,
        insert: Vec3,
        mut then: impl FnMut(&mut Self, Entity) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let doc = self.doc;
        let Some(block) = doc.block(geometry) else { return Ok(()) };
        for e in &block.entities {
            if let Some(error) = not_copied(e) {
                return Err(error);
            }
            let mut copy = self.copy_entity(e)?;
            if !insert.is_null() && transform::transform(&mut copy, &Matrix44::translate(insert.x, insert.y, insert.z)).is_err() {
                continue;
            }
            then(self, copy)?;
        }
        Ok(())
    }

    /// The entities of a proxy graphic, each given to `then`.
    fn proxy_content(&mut self, data: &[u8], mut then: impl FnMut(&mut Self, Entity) -> Result<(), Error>) -> Result<(), Error> {
        if data.is_empty() {
            return Ok(());
        }
        let (entities, error) = proxy::virtual_entities(self.doc, data);
        for e in entities {
            then(self, e)?;
        }
        error.map_or(Ok(()), |message| Err(Error::Draw(PROXY_ERROR.to_owned(), message)))
    }

    /// What an entity without a copy gives to a block reference: its `virtual_entities()`, or nothing.
    pub(crate) fn emit_uncopied(&mut self, e: &Entity, ms: &[Matrix44]) -> Result<(), Error> {
        match &e.data {
            Data::Table { geometry, insert, .. } => self.table_content(geometry, *insert, |f, e| f.emit(e, ms)),
            Data::Proxy { graphic, .. } => self.proxy_content(graphic, |f, e| f.emit(e, ms)),
            _ => Ok(()),
        }
    }

    /// The entities ezdxf makes of another, drawn one by one.
    pub(crate) fn draw_composite(&mut self, parts: Result<Vec<Entity>, (String, String)>) -> Result<(), Error> {
        self.inside(|this| parts.map_err(draw_error)?.iter().try_for_each(|e| this.draw_one(e)))
    }

    pub(crate) fn draw_table(&mut self, geometry: &str, insert: Vec3) -> Result<(), Error> {
        self.inside(|this| this.table_content(geometry, insert, |f, e| f.draw_one(&e)))
    }

    pub(crate) fn draw_proxy(&mut self, data: &[u8]) -> Result<(), Error> {
        self.proxy_content(data, |f, e| f.draw_one(&e))
    }
}
