//! A mask of ink -> single-line pen strokes along the middle of the ink, as `fonts/centerline.py` traces them.
//!
//! The skeleton is split into edges between ends and junctions, short spurs are cut off, edges are glued at
//! junctions straightest first, free ends are lengthened back to the tip of the ink, and the strokes are smoothed
//! (junctions pinned) and simplified.  Coordinates are pixels, x to the right and y down.

use std::collections::{HashMap, HashSet};

use vecscribe_geometry::python::round_to;
use vecscribe_geometry::{Point, distance};

use crate::Mask;

/// A point in pixels: x, y.
pub type Xy = (f64, f64);

/// Neighbours in the order Python looks at them.
const N8: [(i64, i64); 8] = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)];

/// How strokes are traced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tracing {
    /// A dead end off a junction is cut when it is shorter than this times the half width of the ink there.
    pub spur: f64,
    /// ... or shorter than this, pixels.
    pub min_spur: f64,
    /// Smoothing along the stroke, pixels.
    pub sigma: f64,
    /// How far a simplified stroke may be from the smooth one, pixels.
    pub eps: f64,
    /// Whether free ends go on to where the pen's middle was at the tip of the ink.
    pub extend_tips: bool,
}

impl Default for Tracing {
    fn default() -> Self {
        Self { spur: 2.2, min_spur: 0.0, sigma: 4.0, eps: 0.5, extend_tips: true }
    }
}

impl Tracing {
    /// With this smoothing and tolerance, the rest as usual.
    pub fn smoothed(sigma: f64, eps: f64) -> Self {
        Self { sigma, eps, ..Self::default() }
    }
}

/// `np.sum` of doubles: pairwise, with eight running sums in blocks of up to 128.
pub fn numpy_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut res = 0.0;
        for &v in a {
            res += v;
        }
        res
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - n % 8 {
            for (j, r) in r.iter_mut().enumerate() {
                *r += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        for &v in &a[i..] {
            res += v;
        }
        res
    } else {
        let mut half = n / 2;
        half -= half % 8;
        numpy_sum(&a[..half]) + numpy_sum(&a[half..])
    }
}

/// A piece of skeleton between two nodes; a node -1 is none (an end that stops, or a ring).
#[derive(Debug, Clone)]
struct Edge {
    pts: Vec<Xy>,
    a: i64,
    b: i64,
}

impl Edge {
    fn length(&self) -> f64 {
        let steps: Vec<f64> = self
            .pts
            .windows(2)
            .map(|w| {
                let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
                (dx * dx + dy * dy).sqrt()
            })
            .collect();
        numpy_sum(&steps)
    }
}

/// Edges between ends and junctions of a minimal skeleton, and the middle of every node.
fn skeleton_graph(sk: &Mask) -> (Vec<Edge>, Vec<Xy>) {
    let (w, h) = (sk.width() as i64, sk.height() as i64);
    let mut index = vec![usize::MAX; sk.ink().len()];
    let mut pix: Vec<(i64, i64)> = Vec::new(); // row by row
    for (i, &v) in sk.ink().iter().enumerate() {
        if v {
            index[i] = pix.len();
            pix.push((i as i64 % w, i as i64 / w));
        }
    }
    let find = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= w || y >= h {
            return None;
        }
        Some(index[(y * w + x) as usize]).filter(|&i| i != usize::MAX)
    };
    let nb: Vec<Vec<usize>> =
        pix.iter().map(|&(x, y)| N8.iter().filter_map(|&(dy, dx)| find(x + dx, y + dy)).collect()).collect();
    let xy = |i: usize| (pix[i].0 as f64, pix[i].1 as f64);
    let is_node: Vec<bool> = nb.iter().map(|n| n.len() != 2).collect();
    let nodes: Vec<usize> = (0..pix.len()).filter(|&i| is_node[i]).collect();

    let mut node_of = vec![-1_i64; pix.len()];
    let mut node_xy = Vec::new();
    for &p in &nodes {
        if node_of[p] >= 0 {
            continue;
        }
        let id = node_xy.len() as i64;
        let (mut stack, mut members) = (vec![p], Vec::new());
        node_of[p] = id;
        while let Some(q) = stack.pop() {
            members.push(q);
            for &r in &nb[q] {
                if is_node[r] && node_of[r] < 0 {
                    node_of[r] = id;
                    stack.push(r);
                }
            }
        }
        // the sums of whole numbers are exact
        let (sx, sy) = members.iter().fold((0.0, 0.0), |(sx, sy), &m| (sx + xy(m).0, sy + xy(m).1));
        let n = members.len() as f64;
        node_xy.push((sx / n, sy / n));
    }

    let mut edges = Vec::new();
    let mut owned = vec![false; pix.len()];
    let mut direct = HashSet::new();
    for &p in &nodes {
        for &q in &nb[p] {
            if is_node[q] {
                if node_of[q] != node_of[p] && direct.insert((p.min(q), p.max(q))) {
                    edges.push(Edge { pts: vec![xy(p), xy(q)], a: node_of[p], b: node_of[q] });
                }
                continue;
            }
            if owned[q] {
                continue;
            }
            let (mut chain, mut prev, mut cur) = (vec![p, q], p, q);
            owned[q] = true;
            let mut end = -1;
            while let Some(&r) = nb[cur].iter().find(|&&r| r != prev) {
                chain.push(r);
                if is_node[r] {
                    end = node_of[r];
                    break;
                }
                if owned[r] {
                    break;
                }
                owned[r] = true;
                (prev, cur) = (cur, r);
            }
            edges.push(Edge { pts: chain.into_iter().map(xy).collect(), a: node_of[p], b: end });
        }
    }

    for p in 0..pix.len() {
        // rings without any junction, as of "o" and "0"
        if is_node[p] || owned[p] {
            continue;
        }
        let (mut chain, mut prev, mut cur) = (vec![p], None, p);
        owned[p] = true;
        while let Some(&r) = nb[cur].iter().find(|&&r| Some(r) != prev && (!owned[r] || r == p)) {
            if r == p {
                break;
            }
            chain.push(r);
            owned[r] = true;
            (prev, cur) = (Some(cur), r);
        }
        if chain.len() >= 6 {
            chain.push(chain[0]);
            edges.push(Edge { pts: chain.into_iter().map(xy).collect(), a: -1, b: -1 });
        }
    }
    (edges, node_xy)
}

fn degrees(edges: &[Edge], nodes: usize) -> Vec<usize> {
    let mut deg = vec![0; nodes];
    for e in edges {
        for v in [e.a, e.b] {
            if v >= 0 {
                deg[v as usize] += 1;
            }
        }
    }
    deg
}

fn degree(deg: &[usize], node: i64) -> usize {
    if node >= 0 { deg[node as usize] } else { 0 }
}

/// Without short dead ends off a junction (thinning sprouts them at corners, ends and serifs) and tiny loops.
fn prune_spurs(edges: Vec<Edge>, min_len: f64, node_r: &[f64], k: f64) -> Vec<Edge> {
    let limit = |node: i64| if node < 0 { min_len } else { min_len.max(k * node_r[node as usize]) };
    let mut edges: Vec<Edge> = edges.into_iter().filter(|e| !(e.a == e.b && e.a >= 0 && e.length() < 1.5 * limit(e.a))).collect();
    for _ in 0..8 {
        let deg = degrees(&edges, node_r.len());
        let mut changed = false;
        edges.retain(|e| {
            let (da, db) = (degree(&deg, e.a), degree(&deg, e.b));
            let spur = (da == 1 && db >= 3) || (db == 1 && da >= 3);
            let junction = if da == 1 { e.b } else { e.a };
            let cut = spur && e.length() < limit(junction);
            changed |= cut;
            !cut
        });
        if !changed {
            break;
        }
    }
    edges
}

/// The unit vector out of the edge at this end, from the point `span` steps in.
fn end_dir(pts: &[Xy], at_start: bool, span: usize) -> Xy {
    let (p, q) = if at_start {
        (pts[0], pts[(pts.len() - 1).min(span)])
    } else {
        (pts[pts.len() - 1], pts[(pts.len() - 1).saturating_sub(span)])
    };
    let v = (p.0 - q.0, p.1 - q.1);
    let n = (v.0 * v.0 + v.1 * v.1).sqrt();
    if n > 1e-9 { (v.0 / n, v.1 / n) } else { (0.0, 0.0) }
}

/// An end of an edge: the edge and 0 for its first point, 1 for its last.
type End = (usize, usize);

/// A stroke before smoothing.
struct Assembled {
    pts: Vec<Xy>,
    /// Where it passes a junction; smoothing must not move these, other strokes end there.
    pins: Vec<usize>,
    closed: bool,
    free_start: bool,
    free_end: bool,
}

/// Edges glued at junctions, the straightest going on first.
fn assemble_strokes(edges: &[Edge], span: usize, nodes: usize) -> Vec<Assembled> {
    let deg = degrees(edges, nodes);
    let node_at = |(i, s): End| if s == 0 { edges[i].a } else { edges[i].b };
    let free = |end: End| degree(&deg, node_at(end)) == 1;

    let mut ends_at: Vec<(i64, Vec<End>)> = Vec::new();
    let mut slot: HashMap<i64, usize> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        for (node, end) in [(e.a, (i, 0)), (e.b, (i, 1))] {
            if node >= 0 {
                let k = *slot.entry(node).or_insert_with(|| {
                    ends_at.push((node, Vec::new()));
                    ends_at.len() - 1
                });
                ends_at[k].1.push(end);
            }
        }
    }

    let mut partner: HashMap<End, End> = HashMap::new();
    for (_, ends) in &ends_at {
        let dirs: HashMap<End, Xy> = ends.iter().map(|&e| (e, end_dir(&edges[e.0].pts, e.1 == 0, span))).collect();
        let mut pool = ends.clone();
        while pool.len() >= 2 {
            let (mut best, mut score) = (None, -9.0);
            for u in 0..pool.len() {
                for v in u + 1..pool.len() {
                    let (eu, ev) = (pool[u], pool[v]);
                    if eu.0 == ev.0 && edges[eu.0].pts.len() < 6 {
                        continue;
                    }
                    let (a, b) = (dirs[&eu], dirs[&ev]);
                    // 1 is straight on; rounded, so that a symmetric fork is a tie
                    let s = -round_to(a.0 * b.0 + a.1 * b.1, 9);
                    if s > score {
                        (best, score) = (Some((u, v)), s);
                    }
                }
            }
            let Some((u, v)) = best else { break };
            let (eu, ev) = (pool[u], pool[v]);
            partner.insert(eu, ev);
            partner.insert(ev, eu);
            pool = pool.iter().enumerate().filter(|&(k, _)| k != u && k != v).map(|(_, &e)| e).collect();
        }
    }

    let mut seen: HashSet<End> = HashSet::new();
    let walk = |start: End, seen: &mut HashSet<End>| {
        let (mut out, mut pins, mut cur, mut last) = (Vec::new(), Vec::new(), start, start);
        while !seen.contains(&cur) {
            let (i, s) = cur;
            seen.insert(cur);
            let far = (i, 1 - s);
            seen.insert(far);
            last = far;
            let mut seq: Vec<Xy> = edges[i].pts.clone();
            if s == 1 {
                seq.reverse();
            }
            if !out.is_empty() {
                pins.push(out.len() - 1);
                seq.remove(0);
            }
            out.extend(seq);
            let Some(&next) = partner.get(&far) else { break };
            cur = next;
        }
        (out, pins, last)
    };

    let mut strokes = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        if e.a < 0 && e.b < 0 {
            strokes.push(Assembled { pts: e.pts.clone(), pins: Vec::new(), closed: true, free_start: false, free_end: false });
            seen.insert((i, 0));
            seen.insert((i, 1));
        }
    }
    let all_ends: Vec<End> = (0..edges.len()).flat_map(|i| [(i, 0), (i, 1)]).collect();
    for &e in &all_ends {
        // open strokes begin at ends nothing goes on from
        if !seen.contains(&e) && !partner.contains_key(&e) {
            let (pts, pins, last) = walk(e, &mut seen);
            strokes.push(Assembled { pts, pins, closed: false, free_start: free(e), free_end: free(last) });
        }
    }
    for &e in &all_ends {
        // the rest are closed chains through junctions
        if !seen.contains(&e) {
            let (pts, pins, _) = walk(e, &mut seen);
            let closed = distance(Point::new(pts[0].0, pts[0].1), Point::new(pts[pts.len() - 1].0, pts[pts.len() - 1].1)) < 1.5;
            strokes.push(Assembled { pts, pins, closed, free_start: false, free_end: false });
        }
    }
    strokes.retain(|s| s.pts.len() >= 2);
    strokes
}

/// Gaussian weights, rounded to 2^-40 so that their sum is exact and the `exp` of the computer does not matter.
fn kernel(r: usize, sigma: f64) -> Vec<f64> {
    let q = (1_u64 << 40) as f64;
    let k: Vec<f64> = (-(r as i64)..=r as i64)
        .map(|j| {
            let x = j as f64 / sigma;
            ((-0.5 * (x * x)).exp() * q).round_ties_even() / q
        })
        .collect();
    let sum = numpy_sum(&k);
    k.into_iter().map(|v| v / sum).collect()
}

/// `np.convolve(..., mode="valid")` of both coordinates, weight by weight.
fn convolved(ext: &[Xy], k: &[f64]) -> Vec<Xy> {
    let n = ext.len() - k.len() + 1;
    let mut out = vec![(0.0, 0.0); n];
    for (i, &v) in k.iter().enumerate() {
        for (o, p) in out.iter_mut().zip(&ext[i..i + n]) {
            o.0 += v * p.0;
            o.1 += v * p.1;
        }
    }
    out
}

/// Smoothed with both ends kept (reflected about them).
fn gauss_open(p: &[Xy], sigma: f64) -> Vec<Xy> {
    let n = p.len();
    if n < 4 || sigma <= 0.0 {
        return p.to_vec();
    }
    let r = (3.0 * sigma).min((n - 1) as f64) as usize;
    if r < 1 {
        return p.to_vec();
    }
    let k = kernel(r, sigma);
    let (first, last) = (p[0], p[n - 1]);
    let mut ext: Vec<Xy> = (0..r).map(|j| (2.0 * first.0 - p[r - j].0, 2.0 * first.1 - p[r - j].1)).collect();
    ext.extend_from_slice(p);
    ext.extend((0..r).map(|j| (2.0 * last.0 - p[n - 2 - j].0, 2.0 * last.1 - p[n - 2 - j].1)));
    let mut out = convolved(&ext, &k);
    out[0] = first;
    out[n - 1] = last;
    out
}

/// Smoothed round a closed stroke, whose last point is its first.
fn gauss_closed(p: &[Xy], sigma: f64) -> Vec<Xy> {
    let q = &p[..p.len() - 1];
    let n = q.len();
    let r = (3.0 * sigma).min((n / 2) as f64) as usize;
    if r < 1 {
        return p.to_vec();
    }
    let k = kernel(r, sigma);
    let mut ext = q[n - r..].to_vec();
    ext.extend_from_slice(q);
    ext.extend_from_slice(&q[..r]);
    let mut out = convolved(&ext, &k);
    out.push(out[0]);
    out
}

fn smooth_stroke(pts: &[Xy], pins: &[usize], closed: bool, sigma: f64) -> Vec<Xy> {
    if closed && pins.is_empty() {
        return gauss_closed(pts, sigma);
    }
    let mut cuts: Vec<usize> = pins.iter().copied().filter(|&i| 0 < i && i < pts.len() - 1).collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.insert(0, 0);
    cuts.push(pts.len() - 1);
    let mut out = vec![pts[0]];
    for w in cuts.windows(2) {
        out.extend_from_slice(&gauss_open(&pts[w[0]..=w[1]], sigma)[1..]);
    }
    out
}

/// Ramer, Douglas and Peucker.
fn rdp(points: &[Xy], eps: f64) -> Vec<Xy> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let d = (b.0 - a.0, b.1 - a.1);
    let n = (d.0 * d.0 + d.1 * d.1).sqrt();
    let dist: Vec<f64> = points
        .iter()
        .map(|p| {
            let rel = (p.0 - a.0, p.1 - a.1);
            let v = if n == 0.0 { (rel.0 * rel.0 + rel.1 * rel.1).sqrt() } else { (d.0 * rel.1 - d.1 * rel.0).abs() / n };
            // the farthest point of a symmetric arc is a tie, not a matter of the last bit
            (v * 1e6).round_ties_even() / 1e6
        })
        .collect();
    let mut i = 0;
    for (j, &v) in dist.iter().enumerate() {
        if v > dist[i] {
            i = j;
        }
    }
    if dist[i] > eps {
        let mut out = rdp(&points[..=i], eps);
        out.pop();
        out.extend(rdp(&points[i..], eps));
        return out;
    }
    vec![a, b]
}

/// Thinning stops short of the tip of a stroke: on to where the middle of the pen was there.
fn extend_tip(pts: Vec<Xy>, at_start: bool, mask: &Mask, dist: &[f32], span: usize) -> Vec<Xy> {
    let end = if at_start { pts[0] } else { pts[pts.len() - 1] };
    let v = end_dir(&pts, at_start, span);
    if v.0 == 0.0 && v.1 == 0.0 {
        return pts;
    }
    let w = mask.width();
    let r = f64::from(dist[end.1.round_ties_even() as usize * w + end.0.round_ties_even() as usize]);
    let mut t = 0.0;
    loop {
        let q = (end.0 + v.0 * (t + 1.0), end.1 + v.1 * (t + 1.0));
        if !mask.at(q.0.round_ties_even() as isize, q.1.round_ties_even() as isize) {
            break;
        }
        t += 1.0;
    }
    let ext = t - r;
    if ext < 1.0 {
        return pts;
    }
    let tip = (end.0 + v.0 * ext, end.1 + v.1 * ext);
    if at_start {
        let mut out = vec![tip];
        out.extend(pts);
        out
    } else {
        let mut out = pts;
        out.push(tip);
        out
    }
}

/// `np.median` of single floats.
fn median(values: &mut [f32]) -> f32 {
    values.sort_by(f32::total_cmp);
    let n = values.len();
    if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 }
}

impl Mask {
    /// `trace_centerline`: strokes along the middle of the ink, in pixels from the top left corner.
    pub fn centerlines(&self, how: Tracing) -> Vec<Vec<Xy>> {
        if !self.any() {
            return Vec::new();
        }
        let (w, h) = (self.width(), self.height());
        let dist = self.half_width();
        let sk = self.thinned().minimal_skeleton();
        let (edges, node_xy) = skeleton_graph(&sk);
        if edges.is_empty() {
            return Vec::new();
        }
        let node_r: Vec<f64> = node_xy
            .iter()
            .map(|&(x, y)| {
                let (yi, xi) = ((y.round_ties_even() as usize).min(h - 1), (x.round_ties_even() as usize).min(w - 1));
                f64::from(dist[yi * w + xi])
            })
            .collect();
        let edges = prune_spurs(edges, how.min_spur, &node_r, how.spur);
        let mut on_skeleton: Vec<f32> = sk.ink().iter().zip(&dist).filter(|&(&v, _)| v).map(|(_, &d)| d).collect();
        let r_med = if on_skeleton.is_empty() { 1.0 } else { f64::from(median(&mut on_skeleton)) };
        let span = ((1.5 * r_med).round_ties_even() as usize).max(3);
        let mut strokes = Vec::new();
        for s in assemble_strokes(&edges, span, node_xy.len()) {
            let (mut pts, mut pins) = (s.pts, s.pins);
            if how.extend_tips && s.free_start {
                let n0 = pts.len();
                pts = extend_tip(pts, true, self, &dist, span);
                pins = pins.into_iter().map(|i| i + pts.len() - n0).collect();
            }
            if how.extend_tips && s.free_end {
                pts = extend_tip(pts, false, self, &dist, span);
            }
            let smooth = smooth_stroke(&pts, &pins, s.closed, how.sigma);
            strokes.push(rdp(&smooth, how.eps));
        }
        strokes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_as_numpy() {
        let a: Vec<f64> = (0..300).map(|i| 1.0 / f64::from(i + 1)).collect();
        // pairwise: not the same as one after another
        assert_ne!(numpy_sum(&a), a.iter().sum::<f64>());
        assert_eq!(numpy_sum(&[1.0, 2.0, 3.0]), 6.0);
    }

    #[test]
    fn kernel_weights_add_up_to_one() {
        let k = kernel(12, 4.0);
        assert_eq!(k.len(), 25);
        assert!((numpy_sum(&k) - 1.0).abs() < 1e-15);
        assert_eq!(k[12], k.iter().copied().fold(0.0, f64::max));
    }
}
