//! MESH: its vertices and faces, as `ezdxf.entities.mesh` loads them and `MeshBuilder.from_mesh` draws them.

use crate::doc::{Graphic, Parts, i, p};
use crate::loader::{StructureError, Tag};
use crate::math::Vec3;

/// The vertices and faces of a MESH.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vec3>,
    /// The vertices of each face by their index.
    pub faces: Vec<Vec<i64>>,
}

/// `Mesh.load_mesh_data`.
///
/// # Errors
/// What ezdxf raises for a MESH without its subclass or without one of its counts.
pub(crate) fn load(parts: &Parts, graphic: &mut Graphic) -> Result<Mesh, StructureError> {
    let handle = parts.handle();
    let Some(mut tags) = parts.subclasses.get(2).filter(|t| !t.is_empty()).cloned() else {
        return Err(StructureError(format!("missing 'AcDbSubMesh' subclass in MESH(#{handle})")));
    };
    // the tags of one list, taken out of the others with its count
    let mut take = |count: i32, code: i32, name: &str| -> Result<Vec<Tag>, StructureError> {
        let Some(start) = tags.iter().position(|t| t.code == count) else {
            return Err(StructureError(format!("'MESH (#{handle}) without {name} count.'")));
        };
        let end = start + 1 + tags[start + 1..].iter().take_while(|t| t.code == code).count();
        Ok(tags.drain(start..end).skip(1).collect())
    };
    let vertices = take(92, 10, "vertex")?.iter().map(p).collect();
    let mut faces = Vec::new();
    let mut face: Vec<i64> = Vec::new();
    let mut counter = 0;
    for tag in take(93, 90, "face")? {
        if counter == 0 {
            counter = i(&tag);
            if !face.is_empty() {
                faces.push(std::mem::take(&mut face));
            }
        } else {
            counter -= 1;
            face.push(i(&tag));
        }
    }
    if !face.is_empty() {
        faces.push(face);
    }
    // the array of a face takes no negative index
    if faces.iter().flatten().any(|i| *i < 0) {
        return Err(StructureError("unsigned byte integer is less than minimum".to_owned()));
    }
    take(94, 90, "edge")?;
    take(95, 140, "crease")?;
    graphic.recover(tags.iter().skip(1));
    Ok(Mesh { vertices, faces })
}

impl Mesh {
    /// The corners of each face of three vertices at least, without the first again at the end
    /// (`MeshBuilder.from_mesh(mesh).faces_as_vertices()`).
    ///
    /// # Errors
    /// The `IndexError` of Python for a vertex that is not there.
    pub fn faces(&self) -> Result<Vec<Vec<Vec3>>, (String, String)> {
        let mut out = Vec::new();
        for face in &self.faces {
            if face.len() < 3 {
                continue;
            }
            let open = if face.first() == face.last() { &face[..face.len() - 1] } else { &face[..] };
            let corners = open
                .iter()
                .map(|&index| usize::try_from(index).ok().and_then(|index| self.vertices.get(index)).copied())
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| ("IndexError".to_owned(), "tuple index out of range".to_owned()))?;
            out.push(corners);
        }
        Ok(out)
    }
}
