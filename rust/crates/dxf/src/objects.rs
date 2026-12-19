//! The objects of a DXF file, and the handles of everything in it, as far as its entities ask for them.

use std::collections::{HashMap, HashSet};

use crate::doc::Parts;
use crate::loader::{Sections, Tag};

/// The objects by their handles.
#[derive(Debug, Clone, Default)]
pub struct Objects {
    /// The handles of all entities, entries of tables and objects: the keys of `doc.entitydb`.
    handles: HashSet<String>,
    objects: Vec<Parts>,
    /// The places of the objects by their handles.
    by_handle: HashMap<String, usize>,
    /// The handle of the root dictionary: the first object.
    root: Option<String>,
}

impl Objects {
    #[must_use]
    pub(crate) fn load(sections: &Sections, r12: bool) -> Self {
        let mut out = Self::default();
        for tags in sections.tables.iter().chain(&sections.blocks).chain(&sections.entities) {
            let code = if tags.first().is_some_and(|t| t.text() == "DIMSTYLE") { 105 } else { 5 };
            if let Some(t) = tags.iter().find(|t| t.code == code) {
                out.handles.insert(t.text().to_owned());
            }
        }
        for tags in &sections.objects {
            let parts = Parts::new(tags, r12);
            let handle = parts.handle();
            out.root.get_or_insert_with(|| handle.clone());
            out.handles.insert(handle.clone());
            out.by_handle.insert(handle, out.objects.len());
            out.objects.push(parts);
        }
        out
    }

    /// Whether `doc.entitydb` has a handle.
    #[must_use]
    pub(crate) fn has_handle(&self, handle: &str) -> bool {
        self.handles.contains(handle)
    }

    /// An object by its handle.
    pub(crate) fn get(&self, handle: &str) -> Option<&Parts> {
        self.by_handle.get(handle).map(|&at| &self.objects[at])
    }

    /// All objects of a kind, in their order.
    pub(crate) fn all(&self, kind: &str) -> Vec<&Parts> {
        self.objects.iter().filter(|p| p.kind() == kind).collect()
    }

    /// `Dictionary.load_dict`: the entries of a dictionary, its keys in their order.
    pub(crate) fn dictionary(&self, handle: &str) -> Vec<(String, String)> {
        let found = self.get(handle).filter(|p| matches!(p.kind(), "DICTIONARY" | "ACDBDICTIONARYWDFLT"));
        let mut out: Vec<(String, String)> = Vec::new();
        let (mut name, mut entry) = ("", "");
        for tag in found.map(|p| p.sub(1)).unwrap_or_default() {
            match tag.code {
                350 | 360 => entry = Tag::text(tag),
                3 => name = tag.text(),
                _ => {}
            }
            if !name.is_empty() && !entry.is_empty() {
                match out.iter_mut().find(|(n, _)| n == name) {
                    Some((_, old)) => entry.clone_into(old),
                    None => out.push((name.to_owned(), entry.to_owned())),
                }
                (name, entry) = ("", "");
            }
        }
        out
    }

    /// Whether `doc.plotstyles["Normal"]` finds something: ezdxf makes the dictionary of plot styles, with "Normal",
    /// unless the root dictionary names a dictionary for it already, of which one with a default gives that for any
    /// name. `kind` is the kind of what has a handle.
    pub(crate) fn has_normal_plotstyle(&self, kind: &dyn Fn(&str) -> Option<String>) -> bool {
        let root = self.root.as_deref().map(|r| self.dictionary(r)).unwrap_or_default();
        let Some((_, handle)) = root.iter().find(|(n, _)| n == "ACAD_PLOTSTYLENAME") else { return true };
        match kind(handle).as_deref() {
            Some("DICTIONARY") => self.dictionary(handle).iter().any(|(n, _)| n == "Normal"),
            _ => true,
        }
    }

    /// The objects of a dictionary of the root dictionary.
    pub(crate) fn collection(&self, name: &str) -> Vec<(String, String)> {
        let root = self.root.as_deref().map(|r| self.dictionary(r)).unwrap_or_default();
        root.iter().find(|(n, _)| n == name).map(|(_, h)| self.dictionary(h)).unwrap_or_default()
    }
}
