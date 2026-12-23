//! Ink -> the way the pen went, one point after another along the middle of the ink.
//!
//! Thinning alone leaves marks of its own: where two strokes meet, the thin line is pulled aside; where they cross, it
//! makes two forks with a bridge between them; at the end of a stroke it stops short or turns into a corner. So the line
//! is taken from the skeleton only away from such places, and the pen goes through them as a hand does, straight on.

use std::collections::HashMap;

use vecscribe_imaging::Mask;

/// A place in pixels: x to the right, y down.
pub(crate) type Xy = (f64, f64);

/// Where edges of the skeleton meet, or one ends.
#[derive(Debug, Clone, Copy)]
struct Node {
    at: Xy,
    /// Half the width of the ink there.
    half: f64,
    /// How far around the skeleton is not the way of the pen.
    spoiled: f64,
    /// The farthest the ink comes out of it in a point too short for a stroke: the tip of a sharp corner.
    tip: Option<Xy>,
    /// The same where the pen went far out of it and back over its own ink, as in the middle of a "B".
    turn: Option<Xy>,
}

/// The skeleton between two nodes; a ring without any has none.
#[derive(Debug, Clone)]
struct Edge {
    points: Vec<Xy>,
    nodes: Option<[usize; 2]>,
    /// Half the width of the ink along it, on the whole.
    half: f64,
}

/// One end of an edge: the edge, and 0 for its first point or 1 for its last.
type End = (usize, usize);

pub(crate) fn minus(a: Xy, b: Xy) -> Xy {
    (a.0 - b.0, a.1 - b.1)
}

pub(crate) fn plus(a: Xy, b: Xy, k: f64) -> Xy {
    (a.0 + b.0 * k, a.1 + b.1 * k)
}

pub(crate) fn far(a: Xy, b: Xy) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn dot(a: Xy, b: Xy) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// The direction from one place to another, 1 long; nought between a place and itself.
fn direction(from: Xy, to: Xy) -> Xy {
    let n = far(from, to);
    if n > 1e-9 { ((to.0 - from.0) / n, (to.1 - from.1) / n) } else { (0.0, 0.0) }
}

pub(crate) fn length(points: &[Xy]) -> f64 {
    points.windows(2).map(|w| far(w[0], w[1])).sum()
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// The skeleton of some ink, and how wide the ink is around it.
pub(crate) struct Skeleton {
    mask: Mask,
    thin: Mask,
    half: Vec<f32>,
}

impl Skeleton {
    pub(crate) fn of(mask: Mask) -> Self {
        let thin = mask.thinned().minimal_skeleton();
        let half = mask.half_width();
        Self { mask, thin, half }
    }

    /// Half the width of the ink along the whole skeleton, for every pixel of it.
    pub(crate) fn halves(&self) -> impl Iterator<Item = f64> {
        self.thin.ink().iter().zip(&self.half).filter(|&(&thin, _)| thin).map(|(_, &half)| f64::from(half))
    }

    fn half_at(&self, p: Xy) -> f64 {
        let x = (p.0.round() as usize).min(self.mask.width() - 1);
        let y = (p.1.round() as usize).min(self.mask.height() - 1);
        f64::from(self.half[y * self.mask.width() + x])
    }

    pub(crate) fn inked(&self, p: Xy) -> bool {
        self.mask.at(p.0.round() as isize, p.1.round() as isize)
    }

    /// The strokes of a pen that is `pen` pixels from its middle to its edge.
    pub(crate) fn strokes(&self, pen: f64) -> Vec<Vec<Xy>> {
        let (mut edges, mut nodes) = self.graph();
        self.cut_spurs(&mut edges, &mut nodes, pen);
        close_bridges(&mut edges, &mut nodes, pen);
        let mut ends_at: Vec<Vec<End>> = vec![Vec::new(); nodes.len()];
        for (i, e) in edges.iter().enumerate() {
            for (side, node) in e.nodes.into_iter().flatten().enumerate() {
                ends_at[node].push((i, side));
            }
        }
        let clean: Vec<Clean> = edges.iter().map(|e| self.cleaned(e, &nodes, &ends_at, pen)).collect();
        let next = partners(&clean, &ends_at);
        self.drawn(&edges, &nodes, &clean, &next).into_iter().map(|s| self.sharpened(s, pen)).collect()
    }

    /// The skeleton as edges between ends and forks.
    fn graph(&self) -> (Vec<Edge>, Vec<Node>) {
        let w = self.thin.width() as isize;
        let around = |i: usize| {
            let (x, y) = (i as isize % w, i as isize / w);
            let near = [(0, -1), (1, 0), (0, 1), (-1, 0), (1, -1), (1, 1), (-1, 1), (-1, -1)];
            let near = near.into_iter().map(move |(dx, dy)| (x + dx, y + dy));
            near.filter(|&(x, y)| self.thin.at(x, y)).map(move |(x, y)| (y * w + x) as usize)
        };
        let xy = |i: usize| ((i as isize % w) as f64, (i as isize / w) as f64);
        let pixels: Vec<usize> = (0..self.thin.ink().len()).filter(|&i| self.thin.ink()[i]).collect();
        let is_node = |i: usize| around(i).count() != 2;

        // pixels of a fork that touch are one node
        let mut node_of: HashMap<usize, usize> = HashMap::new();
        let mut nodes = Vec::new();
        for &first in pixels.iter().filter(|&&i| is_node(i)) {
            if node_of.contains_key(&first) {
                continue;
            }
            let (mut open, mut members) = (vec![first], Vec::new());
            node_of.insert(first, nodes.len());
            while let Some(i) = open.pop() {
                members.push(xy(i));
                for j in around(i).filter(|&j| is_node(j)) {
                    if node_of.insert(j, nodes.len()).is_none() {
                        open.push(j);
                    }
                }
            }
            let n = members.len() as f64;
            let at = members.iter().fold((0.0, 0.0), |sum, &p| plus(sum, p, 1.0 / n));
            let half = self.half_at(at);
            nodes.push(Node { at, half, spoiled: 1.4 * half, tip: None, turn: None });
        }

        let mut edges = Vec::new();
        let mut taken = vec![false; self.thin.ink().len()];
        let mut edge = |chain: Vec<usize>, nodes: Option<[usize; 2]>| {
            let points: Vec<Xy> = chain.into_iter().map(xy).collect();
            let half = median(points.iter().map(|&p| self.half_at(p)).collect());
            edges.push(Edge { points, nodes, half });
        };
        for &start in pixels.iter().filter(|&&i| is_node(i)) {
            for next in around(start).filter(|&j| !is_node(j)) {
                if taken[next] {
                    continue;
                }
                let (mut chain, mut before, mut now) = (vec![start, next], start, next);
                taken[next] = true;
                while let Some(j) = around(now).find(|&j| j != before) {
                    chain.push(j);
                    if is_node(j) || taken[j] {
                        break;
                    }
                    taken[j] = true;
                    (before, now) = (now, j);
                }
                let end = chain[chain.len() - 1];
                if let Some(&to) = node_of.get(&end) {
                    edge(chain, Some([node_of[&start], to]));
                }
            }
        }
        for &start in &pixels {
            // what is left are rings without a fork
            if taken[start] || is_node(start) {
                continue;
            }
            let (mut chain, mut now) = (vec![start], start);
            taken[start] = true;
            while let Some(j) = around(now).find(|&j| !taken[j]) {
                taken[j] = true;
                chain.push(j);
                now = j;
            }
            chain.push(start);
            edge(chain, None);
        }
        (edges, nodes)
    }

    /// Without the short dead ends that thinning sprouts at corners and at the ends of strokes: they hardly come out of the
    /// ink they branch off from.
    fn cut_spurs(&self, edges: &mut Vec<Edge>, nodes: &mut [Node], pen: f64) {
        loop {
            let degree = degrees(edges, nodes.len());
            let spurs: Vec<bool> = (0..edges.len())
                .map(|i| {
                    let Some([a, b]) = edges[i].nodes else { return false };
                    if a == b {
                        return length(&edges[i].points) <= 3.0 * pen;
                    }
                    let (end, fork) = if degree[a] == 1 { (a, b) } else { (b, a) };
                    if degree[end] != 1 || degree[fork] < 3 {
                        return false;
                    }
                    let (end, at) = (nodes[end], nodes[fork].at);
                    // a stroke that comes round to its own fork is longer than that
                    let turn = Turn::at(edges, i, fork, at, pen);
                    let sharp = turn == Turn::Sharp && length(&edges[i].points) < 5.0 * pen;
                    let most = if sharp { 5.0 * pen } else { 1.3 * pen };
                    // nor is one a dead end that comes round to where it began and all but meets itself
                    let round = length(&edges[i].points) > 3.0 * most;
                    if round || far(end.at, at) + end.half - nodes[fork].half > most {
                        return false;
                    }
                    let tip = self.tip(end.at, direction(at, end.at), pen).unwrap_or(end.at);
                    if turn != Turn::None && far(tip, at) > 1.3 * pen {
                        nodes[fork].turn = Some(tip);
                    }
                    if nodes[fork].tip.is_none_or(|other| far(other, at) < far(tip, at)) {
                        nodes[fork].tip = Some(tip);
                    }
                    true
                })
                .collect();
            if !spurs.contains(&true) {
                return;
            }
            let mut spurs = spurs.into_iter();
            edges.retain(|_| !spurs.next().unwrap_or(false));
        }
    }

    /// An edge without what its nodes spoiled; where it ends freely, it goes on to where the pen was.
    fn cleaned(&self, edge: &Edge, nodes: &[Node], ends_at: &[Vec<End>], pen: f64) -> Clean {
        /// An edge so many times longer than the way between its ends is most of a ring, and no more than this share of it is
        /// taken off at either end.
        const ROUND: f64 = 1.8;
        const LOOP_KEPT: f64 = 0.14;
        let mut points = edge.points.clone();
        let Some(ends) = edge.nodes else { return Clean { points, out: [(0.0, 0.0); 2] } };
        let look = (2.5 * pen).ceil() as usize;
        let middle = points[points.len() / 2];
        let whole = [nodes[ends[0]].at, nodes[ends[1]].at];
        // of a small loop its fork would spoil nearly all
        let long = length(&points);
        let most = if long > ROUND * far(whole[0], whole[1]) { LOOP_KEPT * long } else { f64::INFINITY };
        // the last point first, so that the end at hand is always the last one
        for side in [1, 0] {
            let node = &nodes[ends[side]];
            let free = ends_at[ends[side]].len() == 1;
            let cut = if free { 0.8 * node.half } else { node.spoiled.min(most) };
            let kept = points.iter().rposition(|&p| far(p, node.at) > cut).map_or(0, |i| i + 1);
            points.truncate(kept);
            if points.is_empty() {
                points.push(middle);
            }
            if free {
                let last = points.len() - 1;
                // Trimming a short arm at a junction can leave just its midpoint.
                // Its original endpoints still give the direction of the pen.
                let way = if last == 0 {
                    direction(whole[1 - side], whole[side])
                } else {
                    direction(points[last.saturating_sub(look)], points[last])
                };
                let tip = self.tip(points[last], way, pen);
                points.extend(tip);
            }
            points.reverse();
        }
        let last = points.len() - 1;
        let mut out = [direction(points[last.min(look)], points[0]), direction(points[last.saturating_sub(look)], points[last])];
        if last < 3 {
            out = [direction(whole[1], whole[0]), direction(whole[0], whole[1])];
        }
        Clean { points, out }
    }

    /// Where the middle of the pen was at the end of a stroke that is followed up to `from`.
    fn tip(&self, from: Xy, way: Xy, pen: f64) -> Option<Xy> {
        if way == (0.0, 0.0) {
            return None;
        }
        let mut ink = 0.0;
        while self.inked(plus(from, way, ink + 1.0)) {
            ink += 1.0;
        }
        let on = ink - pen.min(self.half_at(from));
        (on > 0.5).then(|| plus(from, way, on))
    }

    /// The edges put together to strokes.
    fn drawn(&self, edges: &[Edge], nodes: &[Node], clean: &[Clean], next: &HashMap<End, End>) -> Vec<Vec<Xy>> {
        let node = |(i, side): End| edges[i].nodes.map(|n| n[side]);
        let mut done = vec![false; edges.len()];
        let mut strokes: Vec<Vec<Xy>> = Vec::new();
        // where strokes pass a node; ends that go no further are led there afterwards
        let mut passes: HashMap<usize, Vec<Xy>> = HashMap::new();
        let mut loose: Vec<(usize, bool, End)> = Vec::new();
        let all = || (0..edges.len()).flat_map(|i| [(i, 0), (i, 1)]);
        // open strokes begin at an end nothing goes on from; what is left after them are closed ones
        let starts: Vec<End> = all().filter(|e| node(*e).is_some() && !next.contains_key(e)).chain(all()).collect();
        for start in starts {
            if done[start.0] {
                continue;
            }
            let mut points: Vec<Xy> = Vec::new();
            let mut now = start;
            let last = loop {
                done[now.0] = true;
                points.extend(clean[now.0].from(now.1));
                let end = (now.0, 1 - now.1);
                let Some(&other) = next.get(&end) else { break Some(end) };
                let from = (clean[end.0].end(end.1), clean[end.0].out[end.1]);
                let to = (clean[other.0].end(other.1), clean[other.0].out[other.1]);
                let at = node(end).unwrap_or_default();
                let corner = self.corner(from, to, nodes[at].tip);
                // where the pen went far out, a way that does not is wrong
                let bridge = match (corner, nodes[at].turn) {
                    (Some(way), Some(tip)) if way.iter().any(|&p| far(p, tip) < 2.0) => way,
                    (_, Some(tip)) => vec![nodes[at].at, tip, nodes[at].at],
                    (Some(way), None) => way,
                    (None, None) => curve(from, to),
                };
                passes.entry(at).or_default().extend(&bridge);
                points.extend(bridge);
                if other == start {
                    points.push(points[0]);
                    break None;
                }
                now = other;
            };
            if let Some(last) = last.filter(|&l| node(l).is_some()) {
                loose.push((strokes.len(), false, last));
                loose.push((strokes.len(), true, start));
            }
            strokes.push(points);
        }
        for (stroke, first, end) in loose {
            let Some(pass) = node(end).and_then(|n| passes.get(&n)) else { continue };
            let (from, way) = (clean[end.0].end(end.1), clean[end.0].out[end.1]);
            let miss = |&&p: &&Xy| {
                let to = minus(p, from);
                let ahead = dot(to, way);
                (to.0 * way.1 - to.1 * way.0).abs() + if ahead < 0.0 { 3.0 * -ahead } else { 0.1 * ahead }
            };
            if let Some(&to) = pass.iter().min_by(|p, q| miss(p).total_cmp(&miss(q))) {
                if first { strokes[stroke].insert(0, to) } else { strokes[stroke].push(to) }
            }
        }
        strokes
    }

    /// A stroke with its sharp turns taken out to the tip of the ink: the skeleton turns back before it gets there.
    fn sharpened(&self, points: Vec<Xy>, pen: f64) -> Vec<Xy> {
        /// A turn sharper than this is taken out to its tip (the cosine between the ways to it and from it).
        const SHARP: f64 = -0.2;
        let points = evenly(&points, 1.0);
        let n = points.len();
        let (near, look) = (pen.ceil() as usize, (3.0 * pen).ceil() as usize);
        let ways = |i: usize| {
            let there = direction(points[i.saturating_sub(look)], points[i - near]);
            (there, direction(points[i + near], points[(i + look).min(n - 1)]))
        };
        let mut turns: Vec<(f64, usize)> = (2 * near..n.saturating_sub(2 * near))
            .map(|i| (dot(ways(i).0, ways(i).1), i))
            .filter(|&(straight, _)| straight < SHARP)
            .collect();
        turns.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut tips: Vec<(usize, Xy)> = Vec::new();
        for (_, i) in turns {
            if tips.iter().any(|&(j, _)| i.abs_diff(j) < look) {
                continue;
            }
            let (there, back) = ways(i);
            let out = direction(back, there);
            let turn = &points[i - near..=i + near];
            let Some(&farthest) = turn.iter().max_by(|a, b| dot(**a, out).total_cmp(&dot(**b, out))) else { continue };
            let tip = self.tip(farthest, out, pen).unwrap_or(farthest);
            let whole = |from: Xy| evenly(&[from, tip], 1.0).into_iter().all(|p| self.inked(p));
            if whole(points[i - near]) && whole(points[i + near]) {
                tips.push((i, tip));
            }
        }
        tips.sort_by_key(|t| t.0);
        let (mut out, mut at) = (Vec::new(), 0);
        for (i, tip) in tips {
            out.extend_from_slice(&points[at..=i - near]);
            out.push(tip);
            at = i + near;
        }
        out.extend_from_slice(&points[at..]);
        out
    }

    /// The way round a sharp corner, where the skeleton takes the short cut: by the tip of the ink there, or on in both
    /// directions to where they meet. Each end is given with the direction it leaves in.
    fn corner(&self, (from, out): (Xy, Xy), (to, back): (Xy, Xy), tip: Option<Xy>) -> Option<Vec<Xy>> {
        /// Two directions that are less than this from opposite are no corner (the cosine of the angle between them).
        const BENT: f64 = -0.6;
        if dot(out, back) < BENT {
            return None;
        }
        let ahead = |tip: &Xy| dot(minus(*tip, from), out) > 0.0 && dot(minus(*tip, to), back) > 0.0;
        let tip = tip.filter(ahead).or_else(|| {
            let (across, way) = (out.0 * back.1 - out.1 * back.0, minus(to, from));
            let on = (way.0 * back.1 - way.1 * back.0) / across;
            Some(plus(from, out, on)).filter(|tip| across.abs() > 0.1 && ahead(tip))
        })?;
        let mut way = evenly(&[from, tip], 1.0);
        way.extend(evenly(&[tip, to], 1.0).into_iter().skip(1));
        way.iter().all(|&p| self.inked(p)).then(|| way[1..way.len() - 1].to_vec())
    }
}

/// An edge as the pen went, and the directions in which it leaves at its first and its last point.
#[derive(Debug, Clone)]
struct Clean {
    points: Vec<Xy>,
    out: [Xy; 2],
}

impl Clean {
    /// Its points on the way in at one side and out at the other.
    fn from(&self, side: usize) -> Vec<Xy> {
        if side == 0 { self.points.clone() } else { self.points.iter().rev().copied().collect() }
    }

    fn end(&self, side: usize) -> Xy {
        if side == 0 { self.points[0] } else { self.points[self.points.len() - 1] }
    }
}

/// How many ends there are at every node.
fn degrees(edges: &[Edge], nodes: usize) -> Vec<usize> {
    let mut out = vec![0; nodes];
    for node in edges.iter().filter_map(|e| e.nodes).flatten() {
        out[node] += 1;
    }
    out
}

/// How the pen went at a fork of three where one edge ends freely.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// To a sharp corner and back over its own ink: the two others both go on from it, close to each other.
    Sharp,
    /// The same, but the two others part, as the bows of a "B" do.
    Wide,
    /// It did not turn there.
    None,
}

impl Turn {
    fn at(edges: &[Edge], stem: usize, fork: usize, at: Xy, pen: f64) -> Self {
        let look = (4.0 * pen) as usize;
        let mut ways = Vec::new();
        let mut short = false;
        // the bows of a "B" whose middle does not reach the stem are one edge
        let ring = edges.iter().any(|e| e.nodes == Some([fork, fork]));
        for (i, e) in edges.iter().enumerate() {
            for side in (0..2).filter(|&side| e.nodes.is_some_and(|n| n[side] == fork)) {
                let last = e.points.len() - 1;
                let there = e.points[if side == 0 { look.min(last) } else { last - look.min(last) }];
                ways.push((i == stem, direction(at, there)));
                short |= i != stem && last < look;
            }
        }
        let (out, others): (Vec<_>, Vec<_>) = ways.into_iter().partition(|w| w.0);
        let (&[(_, out)], &[(_, a), (_, b)]) = (&out[..], &others[..]) else { return Self::None };
        let back = dot(out, a).max(dot(out, b));
        if dot(a, b) > 0.3 && back < -0.5 {
            Self::Sharp
        } else if !short && back < if ring { 0.6 } else { 0.2 } && dot(out, direction((0.0, 0.0), plus(a, b, 1.0))) < -0.7 {
            Self::Wide
        } else {
            Self::None
        }
    }
}

/// Two forks where strokes cross become one: between them the ink is of both strokes.
fn close_bridges(edges: &mut Vec<Edge>, nodes: &mut [Node], pen: f64) {
    loop {
        let degree = degrees(edges, nodes.len());
        let bridge = edges.iter().enumerate().filter_map(|(i, e)| {
            let [a, b] = e.nodes?;
            let long = length(&e.points);
            let shared = long < 2.2 * pen || e.half > 1.12 * pen && long < 5.0 * pen;
            (a != b && degree[a] >= 3 && degree[b] >= 3 && shared).then_some((i, long))
        });
        let Some((i, long)) = bridge.min_by(|p, q| p.1.total_cmp(&q.1)) else { return };
        let [a, b] = edges[i].nodes.unwrap_or_default();
        edges.remove(i);
        let (p, q) = (nodes[a], nodes[b]);
        let at = ((p.at.0 + q.at.0) / 2.0, (p.at.1 + q.at.1) / 2.0);
        nodes[a] = Node {
            at,
            half: p.half.max(q.half),
            spoiled: long / 2.0 + p.spoiled.max(q.spoiled),
            tip: p.tip.or(q.tip),
            turn: p.turn.or(q.turn),
        };
        for node in edges.iter_mut().filter_map(|e| e.nodes.as_mut()).flatten() {
            if *node == b {
                *node = a;
            }
        }
        edges.retain(|e| e.nodes.is_none_or(|[a, b]| a != b) || length(&e.points) > 3.0 * pen);
    }
}

/// Which end a stroke goes on with after each end: the pen goes as straight on as it can.
fn partners(clean: &[Clean], ends_at: &[Vec<End>]) -> HashMap<End, End> {
    /// Beyond the straightest two, ends that turn more than this are strokes of their own (the cosine).
    const TURN: f64 = 0.2;
    let mut next = HashMap::new();
    for ends in ends_at {
        let mut left = ends.clone();
        while left.len() >= 2 {
            let straight = |a: End, b: End| -dot(clean[a.0].out[a.1], clean[b.0].out[b.1]);
            let all = (0..left.len()).flat_map(|i| (i + 1..left.len()).map(move |j| (i, j)));
            let (i, j) = if left.len() == 4 {
                // of two strokes that cross, both should go straight on
                let others = |i, j| (0..4).filter(move |&k| k != i && k != j);
                let both = |(i, j): (usize, usize)| {
                    let mut rest = others(i, j);
                    let (k, l) = (rest.next().unwrap_or(0), rest.next().unwrap_or(0));
                    let angle = |a: usize, b: usize| straight(left[a], left[b]).clamp(-1.0, 1.0).acos();
                    (angle(i, j).powi(2) + angle(k, l).powi(2), angle(i, j))
                };
                all.min_by(|&p, &q| both(p).0.total_cmp(&both(q).0).then(both(p).1.total_cmp(&both(q).1)))
            } else {
                all.max_by(|&p, &q| straight(left[p.0], left[p.1]).total_cmp(&straight(left[q.0], left[q.1])))
            }
            .unwrap_or((0, 1));
            let (b, a) = (left.remove(j), left.remove(i));
            if left.len() + 2 < ends.len() && straight(a, b) < TURN {
                break;
            }
            next.insert(a, b);
            next.insert(b, a);
        }
    }
    next
}

/// The way from the end of one edge to that of another, leaving each in its direction; without both ends.
fn curve((from, out): (Xy, Xy), (to, back): (Xy, Xy)) -> Vec<Xy> {
    let long = far(from, to);
    let steps = long.ceil().max(1.0);
    (1..steps as usize)
        .map(|i| {
            let t = i as f64 / steps;
            let (a, b) = ((1.0 + 2.0 * t) * (1.0 - t).powi(2), t * t * (3.0 - 2.0 * t));
            let (c, d) = (t * (1.0 - t).powi(2) * long, t * t * (1.0 - t) * long);
            (a * from.0 + b * to.0 + c * out.0 + d * back.0, a * from.1 + b * to.1 + c * out.1 + d * back.1)
        })
        .collect()
}

/// A stroke without the shake of the pixels: points one pixel apart, each the mean of those around it; its ends stay.
pub(crate) fn smoothed(points: &[Xy], sigma: f64) -> Vec<Xy> {
    let even = evenly(points, 1.0);
    let n = even.len();
    let closed = n > 8 && far(even[0], even[n - 1]) < 1e-6;
    let reach = ((3.0 * sigma) as usize).min(if closed { n / 2 } else { n - 1 });
    if n < 4 || reach == 0 {
        return even;
    }
    let weights: Vec<f64> = (0..=reach).map(|j| (-0.5 * (j as f64 / sigma).powi(2)).exp()).collect();
    let all = weights[0] + 2.0 * weights[1..].iter().sum::<f64>();
    // beyond an end the stroke goes on as its mirror image, so that the end stays where it is
    let at = |i: isize| -> Xy {
        let last = n as isize - 1;
        match i {
            _ if closed => even[i.rem_euclid(last) as usize],
            _ if i < 0 => minus(plus(even[0], even[0], 1.0), even[(-i) as usize]),
            _ if i > last => minus(plus(even[n - 1], even[n - 1], 1.0), even[(2 * last - i) as usize]),
            _ => even[i as usize],
        }
    };
    (0..n as isize)
        .map(|i| {
            let around = (1..=reach as isize).fold((0.0, 0.0), |sum, j| {
                let w = weights[j as usize];
                plus(plus(sum, at(i - j), w), at(i + j), w)
            });
            let sum = plus(around, at(i), weights[0]);
            (sum.0 / all, sum.1 / all)
        })
        .collect()
}

/// Points about `step` apart along a line, with both its ends.
pub(crate) fn evenly(points: &[Xy], step: f64) -> Vec<Xy> {
    let long = length(points);
    let count = (long / step).round() as usize;
    if points.len() < 2 || count == 0 {
        return points.to_vec();
    }
    let step = long / count as f64;
    let mut out = vec![points[0]];
    let mut gone = 0.0;
    for w in points.windows(2) {
        let part = far(w[0], w[1]);
        while out.len() < count && out.len() as f64 * step <= gone + part {
            let k = (out.len() as f64 * step - gone) / part;
            out.push(plus(w[0], minus(w[1], w[0]), k));
        }
        gone += part;
    }
    out.push(points[points.len() - 1]);
    out
}

/// Only the points without which the line would be more than `most` off (Ramer, Douglas and Peucker).
pub(crate) fn simplified(points: &[Xy], most: f64) -> Vec<Xy> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let (first, last) = (points[0], points[n - 1]);
    let way = direction(first, last);
    let off = |&p: &Xy| {
        let to = minus(p, first);
        if way == (0.0, 0.0) { to.0.hypot(to.1) } else { (to.0 * way.1 - to.1 * way.0).abs() }
    };
    let (i, farthest) = points.iter().map(off).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
    if farthest <= most {
        return vec![first, last];
    }
    let mut out = simplified(&points[..=i], most);
    out.pop();
    out.extend(simplified(&points[i..], most));
    out
}

/// Strokes the pen skipped in: ends that face each other across a gap of at most `reach` with `faint` ink all the way
/// become one.
pub(crate) fn joined(mut strokes: Vec<Vec<Xy>>, reach: f64, faint: impl Fn(Xy) -> bool) -> Vec<Vec<Xy>> {
    let turned = |s: &[Xy], side: usize| -> Vec<Xy> { if side == 1 { s.to_vec() } else { s.iter().rev().copied().collect() } };
    'again: loop {
        for i in 0..strokes.len() {
            for j in i + 1..strokes.len() {
                for (a, b) in [(1, 1), (1, 0), (0, 1), (0, 0)] {
                    // both with the end at hand last
                    let (p, q) = (turned(&strokes[i], a), turned(&strokes[j], b));
                    let (Some(&from), Some(&to)) = (p.last(), q.last()) else { continue };
                    let gap = far(from, to);
                    if gap > reach || p.len() < 2 || q.len() < 2 || length(&p) < reach || length(&q) < reach {
                        continue;
                    }
                    let way = direction(from, to);
                    let along = |s: &[Xy]| direction(s[s.len().saturating_sub(1 + reach as usize)], s[s.len() - 1]);
                    let faces = gap < 1.0 || dot(along(&p), way) > 0.8 && dot(along(&q), way) < -0.8;
                    let steps = gap.ceil() as usize;
                    if faces && (0..=steps).all(|k| faint(plus(from, way, gap * k as f64 / steps.max(1) as f64))) {
                        let mut one = p;
                        one.extend(q.into_iter().rev());
                        strokes[i] = one;
                        strokes.remove(j);
                        continue 'again;
                    }
                }
            }
        }
        return strokes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ink of a round pen of radius `pen` on 200 x 200 pixels.
    fn inked(strokes: &[&[Xy]], pen: f64) -> Mask {
        let near = |p: Xy| {
            strokes.iter().flat_map(|s| s.windows(2)).any(|w| {
                let along = minus(w[1], w[0]);
                let k = (dot(minus(p, w[0]), along) / dot(along, along)).clamp(0.0, 1.0);
                far(p, plus(w[0], along, k)) <= pen
            })
        };
        Mask::new(200, 200, (0..200 * 200).map(|i| near(((i % 200) as f64, (i / 200) as f64))).collect())
    }

    fn traced(strokes: &[&[Xy]], pen: f64) -> Vec<Vec<Xy>> {
        Skeleton::of(inked(strokes, pen)).strokes(pen).iter().map(|s| smoothed(s, 3.0)).collect()
    }

    /// How far the points of a traced stroke are from the true line at most.
    fn off(traced: &[Xy], truth: &[Xy]) -> f64 {
        let to_line = |p: Xy| {
            let part = |w: &[Xy]| {
                let along = minus(w[1], w[0]);
                far(p, plus(w[0], along, (dot(minus(p, w[0]), along) / dot(along, along)).clamp(0.0, 1.0)))
            };
            truth.windows(2).map(part).fold(f64::INFINITY, f64::min)
        };
        traced.iter().map(|&p| to_line(p)).fold(0.0, f64::max)
    }

    #[test]
    fn two_strokes_that_cross_go_straight_on() {
        for slant in [80.0, 60.0, 35.0] {
            let (a, b) = ([(100.0 - slant, 20.0), (100.0 + slant, 180.0)], [(100.0 + slant, 20.0), (100.0 - slant, 180.0)]);
            let found = traced(&[&a, &b], 6.0);
            assert_eq!(found.len(), 2, "{slant}: {found:?}");
            for s in &found {
                let worst = off(s, &a).min(off(s, &b));
                assert!(worst < 1.6, "{slant}: {worst} pixels off");
                assert!((length(s) - far(a[0], a[1])).abs() < 5.0, "{slant}: {} long", length(s));
            }
        }
    }

    #[test]
    fn a_stroke_that_ends_on_another_leaves_it_straight() {
        let (stem, arm) = ([(60.0, 20.0), (60.0, 180.0)], [(60.0, 100.0), (170.0, 90.0)]);
        let found = traced(&[&stem, &arm], 6.0);
        assert_eq!(found.len(), 2, "{found:?}");
        let (s, a) = if length(&found[0]) > length(&found[1]) { (&found[0], &found[1]) } else { (&found[1], &found[0]) };
        assert!(off(s, &stem) < 1.3, "{}", off(s, &stem));
        assert!(off(a, &arm) < 1.3, "{}", off(a, &arm));
        let touches = [a[0], a[a.len() - 1]].iter().map(|&p| off(&[p], &stem)).fold(f64::INFINITY, f64::min);
        assert!(touches < 1.0, "it ends {touches} pixels from the stem");
    }

    #[test]
    fn a_sharp_corner_is_not_cut() {
        for wide in [45.0, 70.0, 90.0] {
            let roof = [(100.0 - wide, 170.0), (100.0, 40.0), (100.0 + wide, 170.0)];
            let found = traced(&[&roof], 6.0);
            assert_eq!(found.len(), 1, "{wide}: {found:?}");
            let nearest = found[0].iter().map(|&p| far(p, roof[1])).fold(f64::INFINITY, f64::min);
            assert!(nearest < 5.0, "{wide}: {nearest} pixels from the corner");
            assert!(off(&found[0], &roof) < 2.0, "{wide}: {}", off(&found[0], &roof));
        }
    }

    #[test]
    fn a_ring_is_one_closed_stroke_and_a_blunt_end_no_fork() {
        let ring: Vec<Xy> = (0..=60)
            .map(|i| f64::from(i) / 60.0 * std::f64::consts::TAU)
            .map(|a| (100.0 + 50.0 * a.cos(), 100.0 + 60.0 * a.sin()))
            .collect();
        let found = traced(&[&ring], 6.0);
        assert_eq!(found.len(), 1);
        assert!(far(found[0][0], found[0][found[0].len() - 1]) < 1e-6 && off(&found[0], &ring) < 1.2);
        // a bar with square ends
        let bar = Mask::new(
            200,
            200,
            (0..200 * 200).map(|i| (30..170).contains(&(i % 200)) && (90..104).contains(&(i / 200))).collect(),
        );
        let found = Skeleton::of(bar).strokes(7.0);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((length(&found[0]) - 126.0).abs() < 5.0, "{}", length(&found[0]));
    }

    #[test]
    fn a_line_the_pen_skipped_in_is_one_stroke_only_where_there_is_faint_ink() {
        let halves = || vec![vec![(10.0, 50.0), (60.0, 50.0)], vec![(120.0, 52.0), (68.0, 51.0)]];
        let one = joined(halves(), 12.0, |_| true);
        assert_eq!(one, [vec![(10.0, 50.0), (60.0, 50.0), (68.0, 51.0), (120.0, 52.0)]]);
        assert_eq!(joined(halves(), 12.0, |_| false), halves());
        assert_eq!(joined(halves(), 5.0, |_| true), halves());
        let bars = vec![vec![(10.0, 50.0), (60.0, 50.0)], vec![(10.0, 58.0), (60.0, 58.0)]];
        assert_eq!(joined(bars.clone(), 12.0, |_| true), bars, "both bars of an equals sign stay");
    }
}
