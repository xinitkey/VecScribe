//! XML as `xml.etree.ElementTree` gives it: the text of an element is what stands before its first child element and
//! its tail what follows it, comments left out; names are `{namespace}name`.

use roxmltree::{Document, Node, NodeType};

/// Why a part of a file is no XML that may be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlError {
    /// It declares entities, which can make a small file huge.
    Entities,
    /// It is not well formed.
    Broken(String),
}

/// The characters of a part of a file, refusing entity declarations as the Python version does.
///
/// # Errors
///
/// As [`XmlError`].
pub fn read(raw: &[u8]) -> Result<String, XmlError> {
    if find(&raw[..raw.len().min(2048)], b"<!DOCTYPE") || find(raw, b"<!ENTITY") {
        return Err(XmlError::Entities);
    }
    decoded(raw).map_err(XmlError::Broken)
}

/// How deep elements may go.  The parser and the readers walk a tree by calling themselves, a level costs stack:
/// deeper files are refused before they are parsed, where Python reads on.  Nobody writes a tenth of it.
pub const MAX_NESTING: usize = 10_000;
/// The stack of a thread that walks a tree.
const ROOM: usize = 256 * 1024 * 1024;

/// Its elements.
///
/// # Errors
///
/// When it is not well formed, or deeper than [`MAX_NESTING`].
pub fn parse(text: &str) -> Result<Document<'_>, XmlError> {
    if nesting(text) > MAX_NESTING {
        return Err(XmlError::Broken("too deeply nested".to_owned()));
    }
    Document::parse(text).map_err(|e| XmlError::Broken(e.to_string()))
}

/// How deep the elements of a text go, read without parsing it: start tags, end tags and empty ones; comments,
/// processing instructions, CDATA and quoted values are skipped.
pub fn nesting(text: &str) -> usize {
    let b = text.as_bytes();
    let (mut depth, mut most, mut i) = (0usize, 0usize, 0usize);
    let find = |from: usize, what: &[u8]| b[from.min(b.len())..].windows(what.len()).position(|w| w == what).map(|p| from + p);
    while let Some(at) = b[i..].iter().position(|&c| c == b'<').map(|p| i + p) {
        let rest = &b[at..];
        if rest.starts_with(b"<!--") {
            i = find(at + 4, b"-->").map_or(b.len(), |e| e + 3);
        } else if rest.starts_with(b"<![CDATA[") {
            i = find(at + 9, b"]]>").map_or(b.len(), |e| e + 3);
        } else if rest.starts_with(b"<?") {
            i = find(at + 2, b"?>").map_or(b.len(), |e| e + 2);
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i = at + 2;
        } else if rest.starts_with(b"<!") {
            i = at + 2;
        } else {
            // a start tag: to its end, past quoted values
            let mut j = at + 1;
            let mut quote = None;
            while j < b.len() {
                match (quote, b[j]) {
                    (None, b'"' | b'\'') => quote = Some(b[j]),
                    (Some(q), c) if c == q => quote = None,
                    (None, b'>') => break,
                    _ => {}
                }
                j += 1;
            }
            if j < b.len() && b[j - 1] != b'/' {
                depth += 1;
                most = most.max(depth);
            }
            i = j + 1;
        }
        if i >= b.len() {
            break;
        }
    }
    most
}

/// Work that walks trees, on a thread with room for deep ones.
pub fn with_room<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| match std::thread::Builder::new().stack_size(ROOM).spawn_scoped(scope, work) {
        Ok(thread) => thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(e) => panic!("no thread for reading a file: {e}"),
    })
}

fn find(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The characters, by the byte order mark or the declaration, as expat reads them.
fn decoded(raw: &[u8]) -> Result<String, String> {
    if let Some(rest) = raw.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(rest.to_vec()).map_err(|e| e.to_string());
    }
    let utf16 = |bytes: &[u8], big: bool| {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| if big { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) })
            .collect();
        String::from_utf16(&units).map_err(|e| e.to_string())
    };
    if let Some(rest) = raw.strip_prefix(b"\xFF\xFE") {
        return utf16(rest, false);
    }
    if let Some(rest) = raw.strip_prefix(b"\xFE\xFF") {
        return utf16(rest, true);
    }
    if let Some(text) = declared_encoding(raw).and_then(|page| crate::files::decode_page(raw, &page)) {
        return Ok(text);
    }
    String::from_utf8(raw.to_vec()).map_err(|e| e.to_string())
}

/// The encoding a file names in its first line, in small letters.
pub fn declared_encoding(raw: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&raw[..raw.len().min(200)]).to_lowercase();
    let line = head.strip_prefix("<?xml")?.split("?>").next()?;
    let value = line.split_once("encoding")?.1.trim_start().strip_prefix('=')?.trim_start();
    let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    value[1..].split_once(quote).map(|(name, _)| name.to_owned())
}

/// `{namespace}name` of an element.
pub fn tag(node: Node<'_, '_>) -> String {
    let name = node.tag_name();
    match name.namespace() {
        Some(ns) => format!("{{{ns}}}{}", name.name()),
        None => name.name().to_owned(),
    }
}

/// Whether an element is `{namespace}name`.
pub fn is(node: Node<'_, '_>, ns: &str, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name && node.tag_name().namespace().unwrap_or("") == ns
}

/// An attribute: `get("name")` or `get("{namespace}name")`.
pub fn get<'a>(node: Node<'a, '_>, ns: &str, name: &str) -> Option<&'a str> {
    if ns.is_empty() { node.attribute(name) } else { node.attribute((ns, name)) }
}

/// The child elements, comments and text left out: `list(el)`.
pub fn children<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

/// The child elements of a name: `findall("{ns}name")`.
pub fn find_all<'a, 'i: 'a>(node: Node<'a, 'i>, ns: &'a str, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    children(node).filter(move |c| is(*c, ns, name))
}

/// The first of them: `find("{ns}name")`.
pub fn find_one<'a, 'i>(node: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    children(node).find(|c| is(*c, ns, name))
}

/// The element and all below it of a name, in order: `iter("{ns}name")`.
pub fn iter<'a, 'i: 'a>(node: Node<'a, 'i>, ns: &'a str, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    node.descendants().filter(move |c| is(*c, ns, name))
}

/// Text that stands from here on until the next element.
fn text_until_element<'a, 'i>(mut next: Option<Node<'a, 'i>>) -> Option<String> {
    let mut out: Option<String> = None;
    while let Some(node) = next {
        match node.node_type() {
            NodeType::Element => break,
            NodeType::Text => out.get_or_insert_with(String::new).push_str(node.text().unwrap_or("")),
            _ => {}
        }
        next = node.next_sibling();
    }
    out
}

/// `el.text`: none when no text stands before the first child element.
pub fn text(node: Node<'_, '_>) -> Option<String> {
    text_until_element(node.first_child())
}

/// `el.tail`.
pub fn tail(node: Node<'_, '_>) -> Option<String> {
    text_until_element(node.next_sibling())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_tail_are_those_of_element_tree() {
        let source = read(b"<a xmlns:x='urn:x'>one<!-- c -->two<x:b k='v' x:k='w'/>three<c/></a>").expect("text");
        let doc = parse(&source).expect("XML");
        let a = doc.root_element();
        assert_eq!(text(a).as_deref(), Some("onetwo"));
        let b = children(a).next().expect("b");
        assert_eq!((tag(b).as_str(), tail(b).as_deref()), ("{urn:x}b", Some("three")));
        assert_eq!((get(b, "", "k"), get(b, "urn:x", "k")), (Some("v"), Some("w")));
        let c = children(a).nth(1).expect("c");
        assert_eq!((text(c), tail(c)), (None, None));
        assert_eq!(iter(a, "urn:x", "b").count(), 1);
    }

    #[test]
    fn nesting_is_counted_without_parsing() {
        assert_eq!(nesting("<a><b/><c x='>' y=\"/>\"><!-- <d> --><![CDATA[<e>]]><?p <f>?></c></a>"), 2);
        let deep = format!("{}{}", "<a>".repeat(MAX_NESTING + 1), "</a>".repeat(MAX_NESTING + 1));
        assert_eq!(parse(&deep).err(), Some(XmlError::Broken("too deeply nested".to_owned())));
        let fine = format!("{}{}", "<a>".repeat(MAX_NESTING), "</a>".repeat(MAX_NESTING));
        assert_eq!(with_room(|| parse(&fine).map(|doc| doc.descendants().count())), Ok(MAX_NESTING + 1));
    }

    #[test]
    fn a_part_is_read_in_the_encoding_it_names() {
        let named = |first: &str, letters: &[u8]| {
            let raw = [first.as_bytes(), b"<a>", letters, b"</a>"].concat();
            read(&raw).map(|source| parse(&source).map(|doc| text(doc.root_element()).unwrap_or_default()))
        };
        let read_as = |text: &str| Ok(Ok(text.to_owned()));
        assert_eq!(named("<?xml version=\"1.0\" encoding=\"windows-1251\"?>", b"\xCE\xEC"), read_as("Ом"));
        assert_eq!(named("<?xml version='1.0' encoding = 'Windows-1251' standalone='yes'?>", b"\xCE\xEC"), read_as("Ом"));
        assert_eq!(named("<?xml version='1.0' encoding='ISO-8859-1'?>", b"\xE9"), read_as("é"));
        assert_eq!(named("<?xml version='1.0' encoding='UTF-8'?>", "Ом".as_bytes()), read_as("Ом"));
        assert_eq!(named("", "encoding='windows-1251' Ом".as_bytes()), read_as("encoding='windows-1251' Ом"));
        assert!(named("<?xml version='1.0'?>", b"\xCE\xEC").is_err());
    }

    #[test]
    fn entities_are_refused() {
        assert_eq!(read(b"<!DOCTYPE a [<!ENTITY e 'x'>]><a>&e;</a>").err(), Some(XmlError::Entities));
        assert!(matches!(parse("<a>"), Err(XmlError::Broken(_))));
    }
}
