//! The marks inside a line: bold, italic, code, links, formulas.

use crate::chars::{is_decimal, is_space, is_word, trim};
use crate::formula::Place;
use crate::mathtext::math_spans;
use crate::model::Span;

/// The style around a piece of text.
#[derive(Debug, Clone, Copy, Default)]
struct Style {
    underline: bool,
    wavy: bool,
    strike: bool,
}

impl Style {
    fn span(self, text: String) -> Span {
        Span { text, underline: self.underline, wavy: self.wavy, strike: self.strike, ..Span::default() }
    }
}

/// Reads the marks of a line.
pub fn parse_inline(text: &str) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut scanner = Scanner::new(&chars);
    let mut spans = Vec::new();
    // pieces inside of pieces lie here and not on the stack: nothing limits how deep they are
    let mut pieces = vec![Piece { begin: 0, at: 0, end: chars.len(), style: Style::default() }];
    while let Some(piece) = pieces.last_mut() {
        let first = piece.at;
        let Piece { begin, end, style, .. } = *piece;
        let found = (first..end).find_map(|at| scanner.mark_at(at, begin, end).map(|mark| (at, mark)));
        let (from, after, inside) = match found {
            Some((at, (after, inside))) => (at, after, Some(inside)),
            None => (end, end, None),
        };
        if first < from {
            spans.push(style.span(chars[first..from].iter().collect()));
        }
        piece.at = after;
        match inside {
            None => {
                pieces.pop();
            }
            Some(Inside::Text(text)) => spans.push(style.span(text)),
            Some(Inside::Math(source)) => {
                let marked = |span| Span { underline: style.underline, strike: style.strike, ..span };
                spans.extend(math_spans(&source, Place::Line).into_iter().map(marked));
            }
            Some(Inside::Piece { begin, end, style: more }) => {
                let style = Style {
                    underline: style.underline || more.underline,
                    wavy: style.wavy || more.wavy,
                    strike: style.strike || more.strike,
                };
                pieces.push(Piece { begin, at: begin, end, style });
            }
        }
    }
    spans
}

/// A piece of the text that has its own style, as far as it has been read.
#[derive(Debug, Clone, Copy)]
struct Piece {
    begin: usize,
    at: usize,
    end: usize,
    style: Style,
}

#[derive(Debug)]
enum Inside {
    Text(String),
    Math(String),
    Piece { begin: usize, end: usize, style: Style },
}

/// Where a mark ends, and what it holds.
type Mark = (usize, Inside);

/// The next place of a kind.  Asked for places further and further on, it looks at every character once.
#[derive(Debug, Clone, Copy, Default)]
struct Next {
    from: usize,
    found: Option<usize>,
    known: bool,
}

impl Next {
    fn after(&mut self, from: usize, end: usize, is_there: impl Fn(usize) -> bool) -> Option<usize> {
        let holds = self.known && self.from <= from && self.found.is_none_or(|found| from <= found);
        if !holds {
            *self = Self { from, found: (from..end).find(|&at| is_there(at)), known: true };
        }
        self.found
    }
}

#[derive(Debug)]
struct Scanner<'t> {
    chars: &'t [char],
    feed: Next,
    bracket: Next,
    quoted: Next,
    closing: [Next; 7],
    /// Runs of backticks: where they begin and how long they are.
    ticks: Option<Vec<(usize, usize)>>,
    /// The last address that was looked at: where it begins, the end of the piece, and where it ends.
    address: Option<(usize, usize, Option<usize>)>,
}

/// What can stand around a piece of text: the character, how often, the place of its [`Next`].
const DELIMITERS: [(char, usize); 7] = [('*', 3), ('_', 3), ('*', 2), ('_', 2), ('~', 2), ('*', 1), ('_', 1)];

impl<'t> Scanner<'t> {
    fn new(chars: &'t [char]) -> Self {
        Self {
            chars,
            feed: Next::default(),
            bracket: Next::default(),
            quoted: Next::default(),
            closing: [Next::default(); 7],
            ticks: None,
            address: None,
        }
    }

    /// The character at a place of the piece, if it goes on so far.
    fn at(&self, at: usize, end: usize) -> Option<char> {
        if at < end { self.chars.get(at).copied() } else { None }
    }

    fn starts_with(&self, at: usize, end: usize, word: &str) -> bool {
        word.chars().enumerate().all(|(n, c)| self.at(at + n, end) == Some(c))
    }

    /// The mark that begins at a place of the piece from `begin` to `end`.
    fn mark_at(&mut self, at: usize, begin: usize, end: usize) -> Option<Mark> {
        match self.at(at, end)? {
            '\\' => self.escaped(at, end),
            '`' => self.code(at, end),
            '$' => self.math(at, begin, end),
            '!' if self.at(at + 1, end) == Some('[') => self.link(at + 1, end),
            '[' => self.link(at, end),
            '<' => self.address_alone(at, end),
            c @ ('*' | '_' | '~') => {
                let mut of_this = (0..DELIMITERS.len()).filter(|&n| DELIMITERS[n].0 == c);
                of_this.find_map(|n| self.styled(n, at, begin, end))
            }
            _ => None,
        }
    }

    fn escaped(&self, at: usize, end: usize) -> Option<Mark> {
        let c = self.at(at + 1, end).filter(|&c| "\\`*_{}[]()#+-.!|>~$".contains(c))?;
        Some((at + 2, Inside::Text(c.to_string())))
    }

    /// The next line feed from a place on, or the end.
    fn line_end(&mut self, at: usize, end: usize) -> usize {
        let chars = self.chars;
        self.feed.after(at, chars.len(), |at| chars[at] == '\n').unwrap_or(end).min(end)
    }

    /// As many backticks as possible, the text, and as many again.
    fn code(&mut self, at: usize, end: usize) -> Option<Mark> {
        let line_end = self.line_end(at, end);
        let chars = self.chars;
        let ticks = self.ticks.get_or_insert_with(|| runs_of_ticks(chars));
        let run = ticks.partition_point(|&(start, _)| start <= at).checked_sub(1)?;
        let (start, length) = ticks[run];
        let length = (start + length).min(end) - at;
        let mut longest: Option<(usize, usize)> = None;
        for &(start, later) in ticks[run + 1..].iter().take_while(|run| run.0 < line_end) {
            let later = later.min(line_end - start);
            if longest.is_none_or(|(_, so_far)| later > so_far) {
                longest = Some((start, later));
            }
            if later >= length {
                break;
            }
        }
        // a run can also hold its own end, with one of its backticks between
        let own = (length - 1) / 2;
        let (count, closing) = match longest {
            Some((start, later)) if later.min(length) > own => (later.min(length), start),
            _ if own > 0 => (own, at + own + 1),
            _ => return None,
        };
        let whole: String = chars[at + count..closing].iter().collect();
        let text = trim(&whole);
        let text = if text.is_empty() { whole } else { text.to_owned() };
        Some((closing + count, Inside::Text(text)))
    }

    /// Between dollars; "5$ and 10$" is money.
    fn math(&self, at: usize, begin: usize, end: usize) -> Option<Mark> {
        let after_figure = at > begin && is_decimal(self.chars[at - 1]);
        if after_figure && !matches!(self.at(at + 1, end), Some('^' | '_')) {
            return None;
        }
        let first = if self.at(at + 1, end) == Some('$') { at + 2 } else { at + 1 };
        if self.at(first, end).is_none_or(|c| is_space(c) || c == '$') {
            return None;
        }
        let last = (first..end).find(|&at| matches!(self.chars[at], '$' | '\n'))?;
        if self.chars[last] == '\n' || is_space(self.chars[last - 1]) {
            return None;
        }
        let figure_at = |at| self.at(at, end).is_some_and(is_decimal);
        let after = if self.at(last + 1, end) == Some('$') && !figure_at(last + 2) {
            last + 2
        } else if !figure_at(last + 1) {
            last + 1
        } else {
            return None;
        };
        Some((after, Inside::Math(self.chars[first..last].iter().collect())))
    }

    /// `[text](address "title")`, from its first bracket.
    fn link(&mut self, at: usize, end: usize) -> Option<Mark> {
        let chars = self.chars;
        let closing = self.bracket.after(at + 1, chars.len(), |at| chars[at] == ']').filter(|&closing| closing < end)?;
        let after = match self.address {
            Some((of, until, after)) if (of, until) == (closing, end) => after,
            _ => {
                let after = self.after_address(closing + 1, end);
                self.address = Some((closing, end, after));
                after
            }
        }?;
        Some((after, Inside::Piece { begin: at + 1, end: closing, style: Style::default() }))
    }

    /// Where `(address "title")` ends.
    fn after_address(&self, at: usize, end: usize) -> Option<usize> {
        if self.at(at, end) != Some('(') {
            return None;
        }
        let mut at = at + 1;
        loop {
            match self.at(at, end)? {
                ')' => return Some(at + 1),
                '(' => {
                    let closing = (at + 1..end).find(|&at| matches!(self.chars[at], '(' | ')'))?;
                    if self.chars[closing] == '(' {
                        return None;
                    }
                    at = closing + 1;
                }
                c if is_space(c) => break,
                _ => at += 1,
            }
        }
        let quote = (at..end).find(|&at| !is_space(self.chars[at])).filter(|&at| self.chars[at] == '"')?;
        let closing = (quote + 1..end).find(|&at| self.chars[at] == '"')?;
        (self.at(closing + 1, end) == Some(')')).then_some(closing + 2)
    }

    /// `<https://example.org>`
    fn address_alone(&mut self, at: usize, end: usize) -> Option<Mark> {
        let first = ["<http://", "<https://"].into_iter().find(|word| self.starts_with(at, end, word))?.len() + at;
        let chars = self.chars;
        let is_end = |at: usize| chars[at] == '>' || is_space(chars[at]);
        let last = self.quoted.after(first, chars.len(), is_end).filter(|&last| last < end && last > first)?;
        (chars[last] == '>').then(|| (last + 1, Inside::Text(chars[at + 1..last].iter().collect())))
    }

    /// A piece between two equal delimiters, with no space right inside of them.
    fn styled(&mut self, delimiter: usize, at: usize, begin: usize, end: usize) -> Option<Mark> {
        let (c, width) = DELIMITERS[delimiter];
        let alone = width == 1;
        let chars = self.chars;
        let first = at + width;
        if (at..first).any(|at| self.at(at, end) != Some(c))
            || self.at(first, end).is_none_or(is_space)
            || (alone && c == '_' && at > begin && is_word(chars[at - 1]))
        {
            return None;
        }
        let is_closing = |at: usize| {
            at > 0
                && at + width <= chars.len()
                && chars[at..at + width].iter().all(|&found| found == c)
                && !is_space(chars[at - 1])
                && !(alone && chars.get(at + 1).copied().is_some_and(is_word))
        };
        let next = self.closing[delimiter].after(first + 1, chars.len(), is_closing).filter(|closing| closing + width <= end);
        // at the end of the piece nothing follows, whatever stands there in the whole text
        let at_the_end = (alone && end > first + 1 && chars[end - 1] == c && !is_space(chars[end - 2])).then(|| end - 1);
        let closing = [next, at_the_end].into_iter().flatten().min()?;
        if self.line_end(at, end) < closing {
            return None;
        }
        let style = match (width, c) {
            (3, _) => Style { underline: true, wavy: true, strike: false },
            (_, '~') => Style { strike: true, ..Style::default() },
            (2, _) => Style { underline: true, ..Style::default() },
            _ => Style { wavy: true, ..Style::default() },
        };
        Some((closing + width, Inside::Piece { begin: first, end: closing, style }))
    }
}

fn runs_of_ticks(chars: &[char]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for at in (0..chars.len()).filter(|&at| chars[at] == '`') {
        match runs.last_mut() {
            Some((start, length)) if *start + *length == at => *length += 1,
            _ => runs.push((at, 1)),
        }
    }
    runs
}
