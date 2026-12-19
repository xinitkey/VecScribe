//! Columns that stand clearly apart.

use super::error::ScanError;
use super::mean::mean;
use super::{Row, ordered};
use crate::python_text::strip;

/// From the left to the right end of a column.
struct Band {
    left: f64,
    right: f64,
}

/// The texts of a table, if the rows are one. A row with fewer pieces continues the cells above when it follows closely.
pub(super) fn texts(rows: &[Row<'_>], height: f64) -> Result<Option<Vec<Vec<String>>>, ScanError> {
    let bands = bands(rows, height);
    if bands.len() < 2 {
        return Ok(None);
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut previous: Option<f64> = None;
    for row in rows {
        let place = |left: f64, right: f64| bands.iter().position(|band| left < band.right && right > band.left);
        let places: Option<Vec<usize>> = row.iter().map(|piece| place(piece.left, piece.right)).collect();
        let places = places.ok_or(ScanError::Places)?;
        let mut different = places.clone();
        different.sort_unstable();
        different.dedup();
        if different.len() < places.len() {
            return Ok(None);
        }
        let middles: Vec<f64> = row.iter().map(|piece| piece.middle()).collect();
        let middle = mean(&middles).ok_or(ScanError::Empty)?;
        let follows = previous.is_some_and(|previous| middle - previous < 1.35 * height) && row.len() < bands.len();
        if !follows {
            out.push(vec![String::new(); bands.len()]);
        }
        if let Some(cells) = out.last_mut() {
            for (&at, piece) in places.iter().zip(row) {
                let text = strip(&piece.text);
                cells[at] = if follows { strip(&format!("{} {text}", cells[at])).to_owned() } else { text.to_owned() };
            }
        }
        previous = Some(middle);
    }
    let filled = out.iter().flatten().filter(|text| !text.is_empty()).count();
    let is_table = out.len() >= 3 && filled as f64 > 0.6 * out.len() as f64 * bands.len() as f64;
    Ok(is_table.then_some(out))
}

/// Where the columns are.
fn bands(rows: &[Row<'_>], height: f64) -> Vec<Band> {
    let mut ends: Vec<(f64, f64)> = rows.iter().flatten().map(|piece| (piece.left, piece.right)).collect();
    ends.sort_by(|a, b| ordered(a.0, b.0).then(ordered(a.1, b.1)));
    let mut bands: Vec<Band> = Vec::new();
    for (left, right) in ends {
        match bands.last_mut() {
            Some(band) if left < band.right + 0.5 * height => {
                if right > band.right {
                    band.right = right;
                }
            }
            _ => bands.push(Band { left, right }),
        }
    }
    bands
}
