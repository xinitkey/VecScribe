//! Python's ways with numbers and text, as the layout needs them.

pub(crate) use vecscribe_geometry::python::{cos_sin, largest, max, min, smallest, sum, whole};

/// `math.ceil(value)`, kept as a number.
pub(crate) fn ceil(value: f64) -> f64 {
    value.ceil()
}

/// `str.expandtabs(4)`.
pub(crate) fn expand_tabs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let spaces = 4 - column % 4;
                out.extend(std::iter::repeat_n(' ', spaces));
                column += spaces;
            }
            '\n' | '\r' => {
                out.push(c);
                column = 0;
            }
            _ => {
                out.push(c);
                column += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_as_python() {
        assert_eq!(expand_tabs("a\tbc\td\n\tx"), "a   bc  d\n    x");
    }
}
