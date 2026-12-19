//! Inputs nobody writes: very long and very deep.  Nothing may take long, nor need a large stack.

use std::thread;
use std::time::{Duration, Instant};

use vecscribe_text::formula::{self, MAX_HEIGHT, Node, Place};
use vecscribe_text::latex::parse_latex;
use vecscribe_text::markdown::parse_inline;
use vecscribe_text::writer::to_markdown;
use vecscribe_text::{Format, golden, parse_text};

/// A quarter of the stack of a thread that is not the first one; it is enough even without optimizing.
const STACK: usize = 512 * 1024;
const LONG: usize = 2 * 1024 * 1024;

/// Runs on a small stack and tells how long it took.
fn on_small_stack(name: &str, work: impl FnOnce() + Send + 'static) -> Duration {
    let began = Instant::now();
    let thread = thread::Builder::new().stack_size(STACK).spawn(work).expect("a thread");
    assert!(thread.join().is_ok(), "{name} failed");
    let took = began.elapsed();
    println!("{name}: {took:?}");
    took
}

fn height(node: &Node) -> usize {
    let children: Vec<&Node> = match node {
        Node::Row(row) => row.items.iter().collect(),
        Node::Mark(mark) => vec![&mark.body],
        Node::Fence(fence) => vec![&fence.body],
        Node::Frac(frac) => vec![&frac.top, &frac.bottom],
        Node::Root(root) => vec![&root.body],
        Node::Stack(stack) => vec![&stack.base],
        Node::Arrow(arrow) => arrow.above.iter().map(|part| &**part).collect(),
        _ => Vec::new(),
    };
    1 + children.into_iter().map(height).max().unwrap_or(0)
}

/// Everything a formula is used for.
fn use_formula(source: String) {
    let formula = parse_latex(&source, Place::Display);
    let copy = formula.clone();
    assert_eq!(copy, formula);
    let step = std::env::var("STEP").unwrap_or_default();
    let tree = Node::Row(formula.tree.clone());
    if step.contains('t') {
        let _ = formula.text();
    }
    if step.contains('l') {
        let _ = formula::latex(&tree);
    }
    if step.contains('g') {
        let _ = golden::formula(&formula);
    }
    if step.contains('d') {
        let _ = format!("{formula:?}");
    }
}

#[test]
fn deep_formulas_need_little_stack() {
    let cases = [
        ("waiting commands", "\\frac".repeat(340) + " x"),
        ("marks", "\\hat".repeat(5000) + " x"),
        ("braces", "{".repeat(5000)),
        ("brackets in braces", nested("{", 6, "}")),
        ("highest marks", "\\hat".repeat(199) + " x"),
        ("too high", nested("{", 38, "}")),
        ("brackets and roots", nested("\\sqrt{", 30, "}")),
        ("brackets and marks", nested("\\hat{\\left(", 30, "\\right)}")),
        ("left and right", "\\left(".repeat(5000)),
        ("environments", "\\begin{matrix}".repeat(3000)),
    ];
    for (name, source) in cases {
        on_small_stack(name, move || use_formula(source));
    }
}

/// Braces, and in every one thirty brackets one in the other.
fn nested(open: &str, count: usize, close: &str) -> String {
    let (brackets, closing) = ("(".repeat(30), ")".repeat(30));
    [open, &brackets].concat().repeat(count) + "x" + &[&*closing, close].concat().repeat(count)
}

#[test]
fn trees_are_never_higher_than_promised() {
    let deep = nested("{", 38, "}");
    let formula = parse_latex(&deep, Place::Line);
    assert!(matches!(&*formula.tree.items, [Node::Lost(lost)] if deep.starts_with(&lost.name)), "{:?}", formula.tree.items);
    let lower = parse_latex(&nested("{", 6, "}"), Place::Line).tree;
    let lower = height(&Node::Row(lower));
    assert!((MAX_HEIGHT - 50..=MAX_HEIGHT).contains(&lower), "{lower}");
    let hats = parse_latex(&("\\hat".repeat(199) + " x"), Place::Line).tree;
    assert_eq!(height(&Node::Row(hats)), MAX_HEIGHT);
    let hats = parse_latex(&("\\hat".repeat(200) + " x"), Place::Line).tree;
    assert!(matches!(&*hats.items, [Node::Lost(_)]));
}

#[test]
fn long_texts_are_read_soon() {
    let cases = [
        ("italics in italics", "_a ".repeat(LONG / 4) + &"_".repeat(LONG / 4)),
        ("openings", "*a ".repeat(LONG / 3)),
        ("brackets", "[".repeat(LONG)),
        ("links", "[](".repeat(LONG / 3)),
        ("addresses", "<http://".repeat(LONG / 8)),
        ("backticks", (1..1500).rev().map(|n| "`".repeat(n) + "a").collect()),
        ("dollars", "$a ".repeat(LONG / 3)),
        ("empty lines", "\n".repeat(LONG)),
        ("formulas", "$$\n".repeat(LONG / 3)),
        ("quotes", "> ".repeat(LONG / 2)),
        ("list", "- a\n  b\n".repeat(LONG / 8)),
        ("tables", "|a|b|\n|-|-|\n|<<|^^|\n\n".repeat(LONG / 20)),
        ("wide table", "|a".repeat(LONG / 4) + "\n|-|\n" + &"|\n".repeat(LONG / 4)),
        ("scripts", "$x".to_owned() + &"^+".repeat(LONG / 2) + "$"),
        ("matrix", "$\\begin{matrix}".to_owned() + &"&".repeat(LONG / 4) + &"\\\\".repeat(LONG / 4) + "$"),
        ("fenced", "```graph\n".to_owned() + &"\n".repeat(LONG) + "align = left"),
    ];
    for (name, text) in cases {
        let took = on_small_stack(name, move || {
            let blocks = parse_text(&text, Format::Markdown);
            if let Ok(blocks) = blocks {
                let _ = to_markdown(&blocks);
            }
            let _ = parse_inline(&text);
        });
        assert!(took < Duration::from_secs(30), "{name} took {took:?}");
    }
}

#[test]
fn tables_too_large_are_refused() {
    let text = "|a".repeat(4000) + "\n|-|\n" + &"|\n".repeat(4000);
    let error = parse_text(&text, Format::Markdown).expect_err("too many cells");
    assert_eq!(error.code(), "sheet_large");
    assert!(parse_text(&("|a".repeat(900) + "\n|-|\n" + &"|\n".repeat(900)), Format::Plain).is_ok());
}
