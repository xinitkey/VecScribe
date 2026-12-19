//! `EntityDB` of ezdxf as far as a drawing shows it: who keeps a handle used twice, and the layouts found by handles.

use std::collections::HashMap;

use crate::doc::{Doc, DxfName, Parts, dxf_name, key};
use crate::loader::{OUT_OF_RANGE, StructureError, Tag, Value};

/// The handles of a file, each with the last entity that has it.
#[derive(Debug)]
pub(crate) struct Database {
    owners: HashMap<String, usize>,
    kinds: Vec<String>,
    /// What `entity.dxf.name` gives of each entity.
    names: Vec<DxfName>,
    next: u128,
}

/// An entity in the database: its number and its handle, a new one where the file gives none.
#[derive(Debug, Clone)]
pub(crate) struct Bound {
    pub id: usize,
    pub handle: String,
}

/// `int(text, 16)`.
fn hexadecimal(text: &str) -> Option<i128> {
    let t = text.trim();
    let (negative, t) = match t.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t).replace('_', "");
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    i128::from_str_radix(&t, 16).ok().map(|v| if negative { -v } else { v })
}

impl Database {
    /// The database of a header: new handles begin at `$HANDSEED`.
    pub fn new(seed: Option<&Value>) -> Self {
        let seed = match seed {
            Some(Value::Text(text)) => hexadecimal(text).and_then(|v| u128::try_from(v).ok()).unwrap_or(1).max(1),
            _ => 1,
        };
        Self { owners: HashMap::new(), kinds: Vec::new(), names: Vec::new(), next: seed }
    }

    /// `factory.bind`: an entity of the file with its handle.
    ///
    /// # Errors
    /// For a handle that cannot be one.
    pub fn bind(&mut self, parts: &Parts) -> Result<Bound, StructureError> {
        let id = self.kinds.len();
        let kind = parts.kind();
        self.kinds.push(kind.to_owned());
        self.names.push(dxf_name(parts));
        let outside = ["SECTION", "ENDSEC", "EOF", "TABLE", "ENDTAB", "CLASS", "ACDSRECORD", "ACDSSCHEMA"].contains(&kind);
        let handle = match parts.handles().0 {
            Some(tag) => {
                let handle = tag.text().to_owned();
                if handle == "0" || hexadecimal(&handle).is_none() {
                    return Err(StructureError(format!("Invalid handle {handle}.")));
                }
                handle
            }
            None if outside => return Ok(Bound { id, handle: String::new() }),
            None => self.new_handle(),
        };
        self.owners.insert(handle.clone(), id);
        if kind == "INSERT" || kind == "POLYLINE" {
            // `add_sub_entities_to_entitydb`: bound before its ATTRIBs or VERTEXes are linked, it has no SEQEND yet,
            // and is given a new one, with a new handle
            let seqend = self.kinds.len();
            self.kinds.push("SEQEND".to_owned());
            self.names.push(DxfName::Unsupported("SEQEND".to_owned()));
            let handle = self.new_handle();
            self.owners.insert(handle, seqend);
        }
        Ok(Bound { id, handle })
    }

    /// `factory.create_db_entry`: an entity ezdxf makes while it loads, with a new handle.
    pub fn add(&mut self, kind: &str, name: DxfName) -> String {
        let id = self.kinds.len();
        self.kinds.push(kind.to_owned());
        self.names.push(name);
        let handle = self.new_handle();
        self.owners.insert(handle.clone(), id);
        handle
    }

    /// A handle nothing has yet.
    pub fn new_handle(&mut self) -> String {
        loop {
            let handle = format!("{:X}", self.next);
            self.next += 1;
            if !self.owners.contains_key(&handle) {
                return handle;
            }
        }
    }

    /// Whether the database still has the entity under its handle.
    pub fn keeps(&self, bound: &Bound) -> bool {
        self.owners.get(&bound.handle) == Some(&bound.id)
    }

    /// The number and the kind of the entity of a handle.
    pub fn get(&self, handle: &str) -> Option<(usize, &str)> {
        self.owners.get(handle).map(|&id| (id, self.kinds[id].as_str()))
    }

    /// `db[handle].dxf.name`: nothing for a handle nothing has.
    pub fn name(&self, handle: &str) -> Option<&DxfName> {
        self.owners.get(handle).map(|&id| &self.names[id])
    }

    /// The names of all handles.
    pub fn names(&self) -> HashMap<String, DxfName> {
        self.owners.iter().map(|(handle, &id)| (handle.clone(), self.names[id].clone())).collect()
    }
}

/// What ezdxf raises while it makes the objects VecScribe does not draw.
///
/// # Errors
/// The message of the exception.
pub(crate) fn check_loading(parts: &Parts) -> Result<(), StructureError> {
    let refuse = |message: String| Err(StructureError(message));
    if parts.broken_dictionary {
        return refuse("ACAD_XDICTIONARY error.".to_owned());
    }
    let handle = parts.shown_handle();
    if parts.subclasses.len() < 3 {
        // entities read from their third subclass
        let name = match parts.kind() {
            "HATCH" | "MPOLYGON" | "IMAGE" | "WIPEOUT" => return refuse(OUT_OF_RANGE.to_owned()),
            "LWPOLYLINE" => "AcDbPolyline",
            "SPLINE" => "AcDbSpline",
            "LEADER" => "AcDbLeader",
            "MTEXT" => "AcDbMText",
            "MESH" => "AcDbSubMesh",
            "PDFUNDERLAY" | "DWFUNDERLAY" | "DGNUNDERLAY" => "AcDbUnderlayReference",
            _ => "",
        };
        if !name.is_empty() {
            return refuse(format!("missing '{name}' subclass in {}(#{handle})", parts.kind()));
        }
    }
    match parts.kind() {
        // `get_first_value(2)`: the name of the table
        "TABLE" if !parts.subclasses[0].iter().any(|t| t.code == 2) => refuse("2".to_owned()),
        "VISUALSTYLE" => match parts.subclasses.get(1) {
            None => refuse(format!("missing 'AcDbVisualStyle' subclass in VISUALSTYLE(#{handle})")),
            Some(tags) if !tags.iter().any(|t| t.code == 291) => refuse("291".to_owned()),
            Some(_) => Ok(()),
        },
        "XRECORD" if parts.subclasses.len() < 2 => refuse(format!("Missing subclass AcDbXrecord in XRecord (#{handle})")),
        "MLINESTYLE" if parts.subclasses.len() < 2 => refuse(format!("missing 'AcDbMLine' subclass in MLINE(#{handle})")),
        "IDBUFFER" if parts.subclasses.len() < 2 => refuse(format!("Missing required subclass in IDBUFFER(#{handle})")),
        "SORTENTSTABLE" => {
            let tags: Vec<&Tag> = parts.sub(1).into_iter().filter(|t| t.code != 330).collect();
            for [handle, sort_handle] in tags.as_chunks::<2>().0 {
                if handle.code != 331 {
                    return refuse(format!("Invalid handle code {}, expected 331", handle.code));
                }
                if sort_handle.code != 5 {
                    return refuse(format!("Invalid sort handle code {}, expected 5", handle.code));
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The entries of a DICTIONARY: key → handle, in their order.
fn entries(parts: &Parts) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let (mut name, mut handle) = (String::new(), String::new());
    for tag in parts.sub(1) {
        match tag.code {
            350 | 360 => tag.text().clone_into(&mut handle),
            3 => tag.text().clone_into(&mut name),
            _ => {}
        }
        if !name.is_empty() && !handle.is_empty() {
            let (n, h) = (std::mem::take(&mut name), std::mem::take(&mut handle));
            match out.iter_mut().find(|(known, _)| *known == n) {
                Some((_, old)) => *old = h,
                None => out.push((n, h)),
            }
        }
    }
    out
}

/// Whether entities of a kind are of no layout: they have no flag `paperspace`.
pub(crate) fn on_no_layout(kind: &str) -> bool {
    const KINDS: [&str; 38] = [
        "ACDBPLACEHOLDER",
        "XRECORD",
        "VBA_PROJECT",
        "SORTENTSTABLE",
        "CLASS",
        "TABLE",
        "LAYER",
        "LTYPE",
        "STYLE",
        "DIMSTYLE",
        "VIEW",
        "VPORT",
        "UCS",
        "APPID",
        "BLOCK_RECORD",
        "DICTIONARY",
        "ACDBDICTIONARYWDFLT",
        "DICTIONARYVAR",
        "PLOTSETTINGS",
        "LAYOUT",
        "IDBUFFER",
        "FIELDLIST",
        "LAYER_FILTER",
        "SUN",
        "MATERIAL",
        "SPATIAL_FILTER",
        "VISUALSTYLE",
        "IMAGEDEF",
        "IMAGEDEF_REACTOR",
        "RASTERVARIABLES",
        "WIPEOUTVARIABLES",
        "PDFDEFINITION",
        "DWFDEFINITION",
        "DGNDEFINITION",
        "MLINESTYLE",
        "MLEADERSTYLE",
        "GEODATA",
        "GROUP",
    ];
    KINDS.contains(&kind)
}

/// `key` of the layouts: their names are told apart without case, in capitals, not as those of the tables.
fn layout_key(name: &str) -> String {
    name.to_uppercase()
}

/// The layouts of a file.
pub(crate) struct Layouts {
    /// The key of each and the name of its block record, in their order.
    pub names: Vec<(String, String)>,
    /// Whether the file had fewer than two: those missing were made.
    pub restored: bool,
}

/// `Layouts.load`: the layouts in their order, each its key and the name of its block record. `links` has the handle
/// of the layout each block record names.
///
/// # Errors
/// For a layout without a block record.
pub(crate) fn layouts(
    objects: &[(Parts, Bound)],
    doc: &Doc,
    database: &Database,
    mut links: HashMap<String, String>,
) -> Result<Layouts, StructureError> {
    let by_handle = |handle: &str| {
        let (id, _) = database.get(handle)?;
        objects.iter().find(|(_, b)| b.id == id)
    };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut names = Vec::new();
    if let Some((root, bound)) = objects.first() {
        if root.kind() != "DICTIONARY" {
            return Err(StructureError(format!("invalid root dictionary entity {}(#{}) ", root.kind(), bound.handle)));
        }
        if let Some((_, handle)) = entries(root).into_iter().find(|(name, _)| name == "ACAD_LAYOUT")
            && let Some((dictionary, _)) = by_handle(&handle)
            && ["DICTIONARY", "ACDBDICTIONARYWDFLT"].contains(&dictionary.kind())
        {
            names = entries(dictionary);
        }
    }
    for (name, handle) in names {
        let Some((_, kind)) = database.get(&handle) else { continue };
        let Some((layout, bound)) = by_handle(&handle).filter(|_| kind == "LAYOUT") else {
            return Err(StructureError(format!("Invalid DXF attribute \"block_record_handle\" for entity {kind}")));
        };
        let tags = layout.sub(2);
        let last = |code: i32| tags.iter().rev().find(|t| t.code == code).map(|t| t.text());
        let title = last(1).unwrap_or("Layoutname");
        let record = last(330).unwrap_or("0");
        let block = match database.get(record) {
            Some((_, "BLOCK_RECORD")) => doc.block_records.iter().find(|(h, _)| h == record),
            Some((_, kind)) => {
                return Err(StructureError(format!(
                    "expected BLOCK_RECORD(#{record}) for layout '{title}' has invalid entity type: {kind}"
                )));
            }
            None => lost_record(title, &bound.handle, doc, database, &links),
        };
        let Some((record, block)) = block else {
            return Err(StructureError(format!("required BLOCK_RECORD #{record} for layout '{title}' does not exist")));
        };
        links.insert(record.clone(), bound.handle.clone());
        let name = layout_key(&name);
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => block.clone_into(old),
            None => out.push((name, block.clone())),
        }
    }
    let restored = out.len() < 2;
    if restored {
        for (name, block) in [("MODEL", "*Model_Space"), ("LAYOUT1", "*Paper_Space")] {
            if !out.iter().any(|(n, _)| n == name) {
                out.push((name.to_owned(), block.to_owned()));
            }
        }
    }
    if !out.iter().any(|(n, _)| n == "MODEL") {
        return Err(StructureError("'MODEL'".to_owned()));
    }
    Ok(Layouts { names: out, restored })
}

/// `_find_layout_block_record`: the block record a layout lost.
fn lost_record<'a>(
    title: &str,
    layout: &str,
    doc: &'a Doc,
    database: &Database,
    links: &HashMap<String, String>,
) -> Option<&'a (String, String)> {
    if title == "Model" {
        return doc.block_records.iter().find(|(_, n)| key(n) == "*model_space");
    }
    let on_paper = || doc.block_records.iter().filter(|(_, n)| key(n).starts_with("*paper_space"));
    let link = |record: &str| links.get(record).map_or("0", String::as_str);
    on_paper().find(|(h, _)| link(h) == layout).or_else(|| on_paper().find(|(h, _)| database.get(link(h)).is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(handle: Option<&str>) -> Parts {
        let text = |code: i32, text: &str| Tag { code, value: Value::Text(text.to_owned()) };
        let mut tags = vec![text(0, "LINE")];
        tags.extend(handle.map(|h| text(5, h)));
        Parts::new(&tags, false)
    }

    #[test]
    fn the_last_entity_keeps_a_handle() {
        let mut db = Database::new(Some(&Value::Text("1F".to_owned())));
        let new = db.bind(&line(None)).unwrap();
        let first = db.bind(&line(Some("A"))).unwrap();
        let second = db.bind(&line(Some("A"))).unwrap();
        assert_eq!(new.handle, "1F");
        assert!(db.keeps(&new) && !db.keeps(&first) && db.keeps(&second));
        let taken = db.bind(&line(Some("1F"))).unwrap();
        assert!(!db.keeps(&new) && db.keeps(&taken));
    }

    #[test]
    fn a_handle_cannot_be_nought() {
        let refused = Database::new(None).bind(&line(Some("0"))).unwrap_err();
        assert_eq!(refused.to_string(), "Invalid handle 0.");
    }
}
