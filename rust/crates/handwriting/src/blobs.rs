//! Pieces of ink that hang together.

/// Ink of one row: the row, its first pixel and the one after its last.
type Run = (usize, usize, usize);

/// Ink touching at an edge or a corner.
#[derive(Debug, Clone, Default)]
pub(crate) struct Blob {
    pub(crate) runs: Vec<Run>,
    /// Pixels.
    pub(crate) area: usize,
    /// Its first column and row, and those after its last.
    pub(crate) left: usize,
    pub(crate) top: usize,
    pub(crate) right: usize,
    pub(crate) bottom: usize,
}

impl Blob {
    pub(crate) fn width(&self) -> usize {
        self.right - self.left
    }

    pub(crate) fn height(&self) -> usize {
        self.bottom - self.top
    }

    /// What is before its column (`across`) or its row number `at`, and the rest; there must be ink in both.
    pub(crate) fn cut_at(&self, at: usize, across: bool) -> (Self, Self) {
        let part = |keep: &dyn Fn(Run) -> Run| Self::of(self.runs.iter().map(|&run| keep(run)).filter(|r| r.1 < r.2).collect());
        if across {
            let at = self.left + at;
            (part(&|(y, a, b)| (y, a, b.min(at))), part(&|(y, a, b)| (y, a.max(at), b)))
        } else {
            let at = self.top + at;
            (part(&|(y, a, b)| (y, a, if y < at { b } else { a })), part(&|(y, a, b)| (y, a, if y < at { a } else { b })))
        }
    }

    fn of(runs: Vec<Run>) -> Self {
        Self {
            area: runs.iter().map(|r| r.2 - r.1).sum(),
            left: runs.iter().map(|r| r.1).min().unwrap_or(0),
            top: runs.iter().map(|r| r.0).min().unwrap_or(0),
            right: runs.iter().map(|r| r.2).max().unwrap_or(0),
            bottom: runs.iter().map(|r| r.0 + 1).max().unwrap_or(0),
            runs,
        }
    }

    /// The mean of its pixels' middles.
    pub(crate) fn middle(&self) -> (f64, f64) {
        let (mut x, mut y) = (0.0, 0.0);
        for &(row, a, b) in &self.runs {
            let n = (b - a) as f64;
            x += (a + b) as f64 / 2.0 * n;
            y += (row as f64 + 0.5) * n;
        }
        (x / self.area as f64, y / self.area as f64)
    }
}

/// The pieces of ink in rows of `width` pixels, in the order of their first pixels.
pub(crate) fn blobs(ink: &[bool], width: usize) -> Vec<Blob> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut above = 0..0;
    for (y, row) in ink.chunks(width).enumerate() {
        let first = runs.len();
        let mut candidate = above.start;
        let mut x = 0;
        while let Some(skip) = row[x..].iter().position(|&v| v) {
            let a = x + skip;
            let b = row[a..].iter().position(|&v| !v).map_or(width, |n| a + n);
            let index = runs.len();
            runs.push((y, a, b));
            parent.push(index);
            // those of the row above that reach at least the pixel before this run
            while candidate < above.end && runs[candidate].2 < a {
                candidate += 1;
            }
            let mut j = candidate;
            while j < above.end && runs[j].1 <= b {
                let (p, q) = (root(&mut parent, j), root(&mut parent, index));
                parent[p.max(q)] = p.min(q);
                j += 1;
            }
            x = b;
        }
        above = first..runs.len();
    }
    let mut place = vec![usize::MAX; runs.len()];
    let mut out: Vec<Blob> = Vec::new();
    for (i, &(y, a, b)) in runs.iter().enumerate() {
        let r = root(&mut parent, i);
        if place[r] == usize::MAX {
            place[r] = out.len();
            out.push(Blob { left: a, top: y, right: b, bottom: y + 1, ..Blob::default() });
        }
        let blob = &mut out[place[r]];
        blob.runs.push((y, a, b));
        blob.area += b - a;
        (blob.left, blob.right, blob.bottom) = (blob.left.min(a), blob.right.max(b), y + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_that_touches_at_a_corner_is_one_piece() {
        let picture = ["#..#..#", ".#.#..#", "...####", "##.....", "#..#.#."];
        let ink: Vec<bool> = picture.concat().chars().map(|c| c == '#').collect();
        let found = blobs(&ink, 7);
        let areas: Vec<usize> = found.iter().map(|b| b.area).collect();
        assert_eq!(areas, [2, 8, 3, 1, 1]);
        let u = &found[1];
        assert_eq!((u.left, u.top, u.right, u.bottom), (3, 0, 7, 3));
        assert_eq!(found[2].middle(), (5.0 / 6.0, 23.0 / 6.0));
    }
}
