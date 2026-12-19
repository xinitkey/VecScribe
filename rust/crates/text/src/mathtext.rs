//! `$...$` of a text -> spans.

use crate::formula::{Formula, Node, Place, Row, Script};
use crate::latex::parse_latex;
use crate::model::{Shift, Span};

/// A formula as it stands in a text: one span, or none if there is nothing in it.
pub fn math_spans(source: &str, place: Place) -> Vec<Span> {
    let formula = parse_latex(source, place);
    if formula.tree.items.is_empty() {
        return Vec::new();
    }
    match small_letters(&formula) {
        Some((text, shift)) => vec![Span { text, shift, ..Span::default() }],
        None => vec![Span { text: formula.text(), math: Some(formula), ..Span::default() }],
    }
}

/// "м$^2$": a small letter of the text, not a formula.
fn small_letters(formula: &Formula) -> Option<(String, Shift)> {
    let [Node::Script(Script { base, sub, sup })] = &*formula.tree.items else { return None };
    if !matches!(&**base, Node::Row(Row { items }) if items.is_empty()) {
        return None;
    }
    let (script, shift) = match (sub, sup) {
        (Some(sub), None) => (sub, Shift::Down),
        (None, Some(sup)) => (sup, Shift::Up),
        _ => return None,
    };
    let Node::Row(row) = &**script else { return None };
    let letters = |node: &Node| match node {
        Node::Sym(sym) => Some(sym.text.clone()),
        _ => None,
    };
    let text: Option<String> = row.items.iter().map(letters).collect();
    Some((text?, shift))
}
