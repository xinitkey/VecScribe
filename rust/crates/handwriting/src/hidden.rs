//! Strokes that lie all along a printed line as dark as ink. No photo shows them; whether there is one is known from how
//! others write the letter.

use crate::trace::{Xy, evenly, far};

/// The left, right, upper and lower ends of lines.
fn ends(lines: &[Vec<Xy>]) -> [f64; 4] {
    let all = |of: fn(&Xy) -> f64, pick: fn(f64, f64) -> f64, from: f64| lines.iter().flatten().map(of).fold(from, pick);
    [
        all(|p| p.0, f64::min, f64::INFINITY),
        all(|p| p.0, f64::max, f64::NEG_INFINITY),
        all(|p| p.1, f64::min, f64::INFINITY),
        all(|p| p.1, f64::max, f64::NEG_INFINITY),
    ]
}

/// Whether some lines go most of the way from the left one of two places to the right one, no farther above or below than
/// `near`.
fn go(lines: &[Vec<Xy>], a: Xy, b: Xy, near: f64) -> bool {
    let on = [0.2, 0.35, 0.5, 0.65, 0.8].map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
    let passes = |p: &&Xy| {
        lines.iter().flat_map(|l| l.windows(2)).any(|w| {
            let (from, to) = if w[0].0 < w[1].0 { (w[0], w[1]) } else { (w[1], w[0]) };
            let on = (p.0 - from.0) / (to.0 - from.0).max(1e-9);
            (0.0..=1.0).contains(&on) && (from.1 + (to.1 - from.1) * on - p.1).abs() < near
        })
    };
    on.iter().filter(passes).count() >= 4
}

/// How a line is at a printed one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// It ends there.
    Ends,
    /// It goes on beyond it.
    Crosses,
    /// It goes back from there, or along it: whoever writes so goes on without a hidden stroke.
    Turns,
}

/// The end of a line that is there.
fn end_at(lines: &[Vec<Xy>], at: Xy, near: f64) -> Option<Xy> {
    let ends = lines.iter().flat_map(|l| [l[0], l[l.len() - 1]]).filter(|&end| far(end, at) < near);
    ends.min_by(|&p, &q| far(p, at).total_cmp(&far(q, at)))
}

fn way_at(lines: &[Vec<Xy>], at: Xy, near: f64) -> Way {
    if end_at(lines, at, near).is_some() {
        return Way::Ends;
    }
    let crosses = |line: &Vec<Xy>| {
        let way = evenly(line, 1.0);
        let by = (3.0 * near) as usize;
        let beyond = |i: usize| {
            let (before, after) = (way[i - by].1 - at.1, way[i + by].1 - at.1);
            far(way[i], at) < near && before * after < 0.0 && before.abs().min(after.abs()) > near
        };
        way.len() > 2 * by && (by..way.len() - by).any(beyond)
    };
    if lines.iter().filter(|l| l.len() > 1).any(crosses) { Way::Crosses } else { Way::Turns }
}

/// Whether at least half of those who write the letter have a stroke between two places.
fn usual(models: &[Vec<Vec<Xy>>], [left, right, top, bottom]: [f64; 4], a: Xy, b: Xy) -> bool {
    /// A stroke is there when it is no farther than this, a share of the height of the letter.
    const NEAR: f64 = 0.14;
    let of = |model: &&Vec<Vec<Xy>>| {
        let [l, r, t, u] = ends(model);
        let (wide, high) = ((right - left) / (r - l).max(1e-6), (bottom - top) / (u - t).max(1e-6));
        let here = |p: &Xy| (left + (p.0 - l) * wide, top + (p.1 - t) * high);
        let lines: Vec<Vec<Xy>> = model.iter().map(|line| line.iter().map(here).collect()).collect();
        go(&lines, a, b, NEAR * (bottom - top))
    };
    let models: Vec<&Vec<Vec<Xy>>> = models.iter().filter(|m| !m.is_empty()).collect();
    2 * models.iter().filter(|m| of(m)).count() >= models.len()
}

/// The lines of a letter with those that hide under printed lines, which are so far from the top; `px` pixels to the
/// millimetre.
pub(crate) fn with_hidden(mut lines: Vec<Vec<Xy>>, models: &[Vec<Vec<Xy>>], printed: &[f64], px: f64) -> Vec<Vec<Xy>> {
    /// A line of a letter touches a printed one when it comes so near, and strokes are no shorter than this, millimetres.
    const TOUCHES: f64 = 0.3;
    const LEAST: f64 = 0.5;
    /// What is seen no farther from it, a share of the height of the letter, is that stroke.
    const SEEN: f64 = 0.24;
    /// A line ends where the hidden stroke begins; one that only touches the printed line goes up again. Millimetres.
    const ENDS: f64 = 0.4;
    if lines.iter().all(|l| l.len() < 2) {
        return lines;
    }
    let sides = ends(&lines);
    let seen = lines.clone();
    for &printed in printed {
        let points = lines.iter().filter(|l| l.len() > 1).flat_map(|l| evenly(l, 1.0));
        let mut on: Vec<Xy> = points.filter(|p| (p.1 - printed).abs() < TOUCHES * px).collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        let gaps: Vec<(Xy, Xy)> = on.windows(2).map(|w| (w[0], w[1])).filter(|(a, b)| b.0 - a.0 > LEAST * px).collect();
        for (a, b) in gaps {
            // that stroke may be there already, only not under the printed line
            let ways = [a, b].map(|p| way_at(&seen, p, ENDS * px));
            let [a, b] = [a, b].map(|p| end_at(&seen, p, ENDS * px).unwrap_or(p));
            if ways.contains(&Way::Ends)
                && !ways.contains(&Way::Turns)
                && usual(models, sides, a, b)
                && !go(&lines, a, b, SEEN * (sides[3] - sides[2]))
            {
                lead(&mut lines, a, b);
            }
        }
    }
    lines
}

/// Draws a line from one place to another; lines that end there go on in it.
fn lead(lines: &mut Vec<Vec<Xy>>, a: Xy, b: Xy) {
    let ending = |lines: &[Vec<Xy>], p: Xy| {
        let at = |line: &Vec<Xy>| [line[0], line[line.len() - 1]].map(|end| far(end, p) < 2.0);
        lines.iter().enumerate().filter(|(_, l)| l.len() > 1 && l[0] != l[l.len() - 1]).find_map(|(n, l)| match at(l) {
            [_, true] => Some((n, true)),
            [true, _] => Some((n, false)),
            _ => None,
        })
    };
    let turned = |mut line: Vec<Xy>, last: bool| {
        if !last {
            line.reverse();
        }
        line
    };
    match (ending(lines, a), ending(lines, b)) {
        (Some((i, last)), Some((j, other))) if i != j => {
            let (first, second) = (turned(lines[i].clone(), last), turned(lines[j].clone(), !other));
            lines[i] = [first, second].concat();
            lines.remove(j);
        }
        (Some((i, last)), other) => {
            let mut line = turned(std::mem::take(&mut lines[i]), last);
            // both ends of one line: it is closed
            line.push(if other.is_some() { line[0] } else { b });
            lines[i] = line;
        }
        (None, Some((j, last))) => {
            let mut line = turned(std::mem::take(&mut lines[j]), last);
            line.push(a);
            lines[j] = line;
        }
        (None, None) => lines.push(vec![a, b]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::nearest;
    use crate::looks::lines_of;

    #[test]
    fn what_hides_under_a_printed_line_is_put_back_where_the_letter_has_it() {
        let models = lines_of(&['ш', 'п']);
        let leg = |x: f64| vec![(x, 20.0), (x, 60.0)];
        let legs = vec![leg(10.0), leg(30.0), leg(50.0)];
        let whole = with_hidden(legs.clone(), &models[0], &[20.0, 60.0], 12.0);
        assert!(whole.len() < 3, "legs hang on it: {whole:?}");
        let off = |x: f64, y: f64| whole.iter().map(|line| nearest(line, (x, y)).0).fold(f64::INFINITY, f64::min);
        assert!(off(20.0, 60.0) < 0.1 && off(40.0, 60.0) < 0.1 && off(20.0, 20.0) > 5.0, "{whole:?}");
        // the other letter is open below and closed above
        let legs = vec![leg(10.0), leg(50.0)];
        let whole = with_hidden(legs, &models[1], &[20.0, 60.0], 12.0);
        assert_eq!(whole.len(), 1, "{whole:?}");
        assert!(nearest(&whole[0], (30.0, 20.0)).0 < 0.1 && nearest(&whole[0], (30.0, 60.0)).0 > 5.0, "{whole:?}");
        // a letter of corners was written without a base
        let corners = vec![vec![(20.0, 20.0), (10.0, 60.0), (45.0, 20.0), (35.0, 60.0)]];
        assert_eq!(with_hidden(corners.clone(), &lines_of(&['и'])[0], &[60.0], 12.0), corners);
        // and so were these two parts, which nobody joins
        let loop_ = vec![(10.0, 20.0), (10.0, 60.0), (30.0, 60.0), (32.0, 40.0), (10.0, 40.0)];
        let parts = vec![loop_, vec![(50.0, 20.0), (50.0, 60.0)]];
        assert_eq!(with_hidden(parts.clone(), &lines_of(&['ы'])[0], &[60.0], 12.0), parts);
    }
}
