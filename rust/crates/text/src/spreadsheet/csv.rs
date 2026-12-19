//! Python's `csv.reader` over `io.StringIO(text)`, with the dialect `excel` and a delimiter of one's own, and the way
//! the Python version guesses that delimiter.

const FIELD_LIMIT: usize = 131_072;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    StartRecord,
    StartField,
    InField,
    InQuoted,
    QuoteInQuoted,
    EatNewLine,
}

/// The reader in the middle of a record.
struct Reader {
    delimiter: char,
    state: State,
    fields: Vec<String>,
    field: String,
    length: usize,
}

impl Reader {
    fn save(&mut self) {
        self.fields.push(std::mem::take(&mut self.field));
        self.length = 0;
    }

    fn add(&mut self, c: char) -> Result<(), String> {
        if self.length >= FIELD_LIMIT {
            return Err(format!("field larger than field limit ({FIELD_LIMIT})"));
        }
        self.field.push(c);
        self.length += 1;
        Ok(())
    }

    fn end_of_line(&mut self, c: Option<char>) {
        self.save();
        self.state = if c.is_none() { State::StartRecord } else { State::EatNewLine };
    }

    /// One character, or the end of a line: `parse_process_char`.
    fn take(&mut self, c: Option<char>) -> Result<(), String> {
        let new_line = matches!(c, Some('\n' | '\r'));
        let quote = c == Some('"');
        let delimiter = c == Some(self.delimiter);
        if self.state == State::StartRecord {
            if c.is_none() {
                return Ok(()); // an empty line is a record of nothing
            }
            if new_line {
                self.state = State::EatNewLine;
                return Ok(());
            }
            self.state = State::StartField;
        }
        match self.state {
            State::StartRecord => {}
            State::StartField => {
                if new_line || c.is_none() {
                    self.end_of_line(c);
                } else if quote {
                    self.state = State::InQuoted;
                } else if delimiter {
                    self.save();
                } else if let Some(c) = c {
                    self.add(c)?;
                    self.state = State::InField;
                }
            }
            State::InField => {
                if new_line || c.is_none() {
                    self.end_of_line(c);
                } else if delimiter {
                    self.save();
                    self.state = State::StartField;
                } else if let Some(c) = c {
                    self.add(c)?;
                }
            }
            State::InQuoted => match c {
                None => {}
                Some('"') => self.state = State::QuoteInQuoted,
                Some(c) => self.add(c)?,
            },
            State::QuoteInQuoted => {
                if quote {
                    self.add('"')?;
                    self.state = State::InQuoted;
                } else if delimiter {
                    self.save();
                    self.state = State::StartField;
                } else if new_line || c.is_none() {
                    self.end_of_line(c);
                } else if let Some(c) = c {
                    self.add(c)?;
                    self.state = State::InField;
                }
            }
            State::EatNewLine => {
                if c.is_none() {
                    self.state = State::StartRecord;
                } else if !new_line {
                    return Err(
                        "new-line character seen in unquoted field - do you need to open the file with newline=''?".to_owned()
                    );
                }
            }
        }
        Ok(())
    }
}

/// The records of a text, lines ending at line feeds only, as `io.StringIO` gives them.
///
/// # Errors
///
/// What `csv.Error` says.
pub(crate) fn records(text: &str, delimiter: char) -> Result<Vec<Vec<String>>, String> {
    let mut reader = Reader { delimiter, state: State::StartRecord, fields: Vec::new(), field: String::new(), length: 0 };
    let mut lines = text.split_inclusive('\n');
    let mut out = Vec::new();
    loop {
        reader.state = State::StartRecord;
        reader.length = 0;
        reader.field.clear();
        loop {
            let Some(line) = lines.next() else {
                if reader.length != 0 || reader.state == State::InQuoted {
                    reader.save();
                    break;
                }
                return Ok(out);
            };
            for c in line.chars() {
                reader.take(Some(c))?;
            }
            reader.take(None)?;
            if reader.state == State::StartRecord {
                break;
            }
        }
        out.push(std::mem::take(&mut reader.fields));
    }
}

/// `str.splitlines()`.
fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut begin = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            out.push(&text[begin..at]);
            begin = at + c.len_utf8();
            if c == '\r' && chars.peek().is_some_and(|&(_, next)| next == '\n') {
                chars.next();
                begin += 1;
            }
        }
    }
    if begin < text.len() {
        out.push(&text[begin..]);
    }
    out
}

/// The order a Python `set` of small whole numbers goes through them: CPython's table, probed as it probes.
fn set_order(values: &[usize]) -> Vec<usize> {
    const PROBES: usize = 9;
    fn place(table: &mut [Option<usize>], value: usize) {
        let mask = table.len() - 1;
        let (mut i, mut perturb) = (value & mask, value);
        loop {
            let probes = if i + PROBES <= mask { PROBES } else { 0 };
            if let Some(free) = (i..=i + probes).find(|&j| table[j].is_none()) {
                table[free] = Some(value);
                return;
            }
            perturb >>= 5;
            i = (i * 5 + 1 + perturb) & mask;
        }
    }
    let mut table: Vec<Option<usize>> = vec![None; 8];
    let mut used = 0;
    for &value in values {
        // the probes of a value that is there meet it before any free place
        let mask = table.len() - 1;
        let (mut i, mut perturb, mut found) = (value & mask, value, false);
        'search: loop {
            let probes = if i + PROBES <= mask { PROBES } else { 0 };
            for slot in &table[i..=i + probes] {
                match *slot {
                    None => break 'search,
                    Some(v) if v == value => {
                        found = true;
                        break 'search;
                    }
                    Some(_) => {}
                }
            }
            perturb >>= 5;
            i = (i * 5 + 1 + perturb) & mask;
        }
        if found {
            continue;
        }
        place(&mut table, value);
        used += 1;
        if used * 5 >= mask * 3 {
            let least = if used > 50_000 { used * 2 } else { used * 4 };
            let mut size = 8;
            while size <= least {
                size <<= 1;
            }
            let old = std::mem::replace(&mut table, vec![None; size]);
            for value in old.into_iter().flatten() {
                place(&mut table, value);
            }
        }
    }
    table.into_iter().flatten().collect()
}

/// `_regular`: how much a character looks like the one between the columns.
fn regular(sample: &str, delimiter: char) -> Result<f64, String> {
    let counts: Vec<usize> = records(sample, delimiter)?.iter().filter(|r| !r.is_empty()).map(|r| r.len() - 1).collect();
    let times = |n: usize| counts.iter().filter(|&&c| c == n).count();
    // max(set(counts), key=counts.count): the first of the most frequent, in the order of the set
    let mut usual = 0;
    let mut most = 0;
    for value in set_order(&counts) {
        if times(value) > most {
            (usual, most) = (value, times(value));
        }
    }
    if usual == 0 {
        return Ok(0.0);
    }
    Ok(most as f64 / counts.len() as f64 + usual.min(20) as f64 / 100.0)
}

/// The character between the columns: of `;,\t|` the one that is most regular, the first of equals.
///
/// # Errors
///
/// What `csv.Error` says about the first lines.
pub(crate) fn delimiter(text: &str) -> Result<char, String> {
    let sample = lines(text).into_iter().take(50).collect::<Vec<_>>().join("\n");
    let mut best = (';', regular(&sample, ';')?);
    for d in [',', '\t', '|'] {
        let score = regular(&sample, d)?;
        if score > best.1 {
            best = (d, score);
        }
    }
    Ok(best.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Vec<Vec<String>> {
        records(text, ',').expect("records")
    }

    #[test]
    fn records_are_read_as_python_reads_them() {
        assert_eq!(read("a,b\r\n\nc,\"d,\"\"e\"\"\nf\"\n"), vec![vec!["a", "b"], vec![], vec!["c", "d,\"e\"\nf"]]);
        assert_eq!(read("\"a\"x,b"), vec![vec!["ax", "b"]]);
        assert_eq!(read("a,\"b"), vec![vec!["a", "b"]]);
        assert_eq!(read(",\n"), vec![vec!["", ""]]);
        assert_eq!(read(""), Vec::<Vec<String>>::new());
        assert!(records("a\rb", ',').is_err_and(|e| e.starts_with("new-line character seen")));
        assert!(records(&"x".repeat(FIELD_LIMIT + 1), ',').is_err_and(|e| e == "field larger than field limit (131072)"));
    }

    #[test]
    fn sets_go_in_the_order_of_cpython() {
        assert_eq!(set_order(&[3, 1, 2, 1]), vec![1, 2, 3]);
        assert_eq!(set_order(&[9, 1]), vec![9, 1]); // 9 lands at 1, 1 after it
        assert_eq!(set_order(&[40, 3, 1, 2, 5, 6]), vec![1, 2, 3, 5, 6, 40]);
        assert_eq!(lines("a\r\nb\rc\u{2028}d\n"), vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn the_delimiter_is_the_most_regular() {
        assert_eq!(delimiter("a;b;c\n1;2;3\n"), Ok(';'));
        assert_eq!(delimiter("a,b\n1,2\n"), Ok(','));
        assert_eq!(delimiter("a\tb\n1\t2"), Ok('\t'));
        assert_eq!(delimiter("one\ntwo"), Ok(';'));
    }
}
