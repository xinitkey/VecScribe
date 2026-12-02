"""Binary mask -> single-line pen strokes along the centre of the ink.

A pen plotter should draw every stroke once, down its middle, with as few pen
lifts as possible.  Thinning gives a 1-px skeleton; this module turns that
skeleton into clean polylines:

1. ``minimal_skeleton`` drops redundant staircase pixels (topology kept), so
   line pixels have exactly two neighbours and junctions are real.
2. ``skeleton_graph`` splits it into edges between end points / junctions.
3. ``prune_spurs`` removes short dead ends that thinning sprouts at corners,
   stroke ends and serifs.
4. ``assemble_strokes`` glues edges at junctions, straightest continuation
   first, so a stroke runs through crossings instead of stopping at each one.
5. Free ends are extended back to the ink tip, strokes are smoothed with
   junction points pinned (other strokes end there) and simplified (RDP).

``trace_centerline`` runs the whole chain.  Coordinates are (x, y) pixels.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Dict, List, Optional, Sequence, Tuple

import numpy as np

from .thinning import half_width, thin

# Yokoi ring order: E, NE, N, NW, W, SW, S, SE
_RING = [(0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1)]
_N8 = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)]


def minimal_skeleton(sk: np.ndarray) -> np.ndarray:
    """Drop redundant skeleton pixels (staircase corners) without changing
    topology or shortening lines, so every line pixel has exactly 2
    neighbours and junctions are real junctions."""
    sk = np.pad(sk.astype(np.uint8), 1)
    changed = True
    while changed:
        changed = False
        ys, xs = np.nonzero(sk)
        for y, x in zip(ys.tolist(), xs.tolist()):
            n = [int(sk[y + dy, x + dx]) for dy, dx in _RING]
            if sum(n) < 2:
                continue  # end point: keep the full length
            c = [1 - v for v in n]
            n8 = sum(c[k] - c[k] * c[(k + 1) % 8] * c[(k + 2) % 8]
                     for k in (0, 2, 4, 6))
            if n8 == 1:  # simple point
                sk[y, x] = 0
                changed = True
    return sk[1:-1, 1:-1]


@dataclass
class Edge:
    pts: np.ndarray      # (n, 2) as (x, y)
    a: int               # node id at pts[0]  (-1: closed loop)
    b: int               # node id at pts[-1]

    @property
    def length(self) -> float:
        d = np.diff(self.pts, axis=0)
        return float(np.sqrt(d[:, 0] * d[:, 0] + d[:, 1] * d[:, 1]).sum())


def skeleton_graph(sk: np.ndarray):
    """Split a minimal skeleton into edges between end points / junctions."""
    ys, xs = np.nonzero(sk)
    pix = set(zip(xs.tolist(), ys.tolist()))
    nb = {p: [(p[0] + dx, p[1] + dy) for dy, dx in _N8
              if (p[0] + dx, p[1] + dy) in pix] for p in pix}
    pix = sorted(pix, key=lambda p: (p[1], p[0]))       # row by row: an order not of Python's hashing
    is_node = dict.fromkeys(p for p in pix if len(nb[p]) != 2)

    node_of: Dict[Tuple[int, int], int] = {}
    node_xy = []
    for p in is_node:
        if p in node_of:
            continue
        nid = len(node_xy)
        stack, members = [p], []
        node_of[p] = nid
        while stack:
            q = stack.pop()
            members.append(q)
            for r in nb[q]:
                if r in is_node and r not in node_of:
                    node_of[r] = nid
                    stack.append(r)
        node_xy.append(np.mean(members, axis=0))

    edges: List[Edge] = []
    owned = set()
    direct = set()
    for p in is_node:
        for q in nb[p]:
            if q in is_node:
                if node_of[q] != node_of[p]:
                    key = frozenset((p, q))
                    if key not in direct:
                        direct.add(key)
                        edges.append(Edge(np.array([p, q], float),
                                          node_of[p], node_of[q]))
                continue
            if q in owned:
                continue
            chain, prev, cur = [p, q], p, q
            owned.add(q)
            end = -1
            while True:
                nxt = [r for r in nb[cur] if r != prev]
                if not nxt:
                    break
                r = nxt[0]
                chain.append(r)
                if r in is_node:
                    end = node_of[r]
                    break
                if r in owned:
                    break
                owned.add(r)
                prev, cur = cur, r
            edges.append(Edge(np.array(chain, float), node_of[p], end))

    for p in pix:  # rings without any junction ("о", "0")
        if p in is_node or p in owned:
            continue
        chain, prev, cur = [p], None, p
        owned.add(p)
        while True:
            nxt = [r for r in nb[cur] if r != prev and (r not in owned or r == p)]
            if not nxt or (nxt[0] == p and len(chain) > 2):
                break
            r = nxt[0]
            if r == p:
                break
            chain.append(r)
            owned.add(r)
            prev, cur = cur, r
        if len(chain) >= 6:
            chain.append(chain[0])
            edges.append(Edge(np.array(chain, float), -1, -1))
    return edges, node_xy


def _degrees(edges: Sequence[Edge]) -> Dict[int, int]:
    deg: Dict[int, int] = {}
    for e in edges:
        for v in (e.a, e.b):
            if v >= 0:
                deg[v] = deg.get(v, 0) + 1
    return deg


def prune_spurs(edges: List[Edge], min_len: float,
                node_r: Optional[Sequence[float]] = None,
                k: float = 0.0) -> List[Edge]:
    """Remove short dead ends hanging off a junction (thinning noise at
    corners and stroke ends, serifs), plus tiny junction self-loops.

    A dead end is short when it is under ``min_len``, or under ``k`` times
    the ink half-width ``node_r`` at its junction."""
    def limit(node: int) -> float:
        if node_r is None or node < 0:
            return min_len
        return max(min_len, k * node_r[node])

    edges = [e for e in edges
             if not (e.a == e.b and e.a >= 0 and e.length < 1.5 * limit(e.a))]
    for _ in range(8):
        deg = _degrees(edges)
        keep, changed = [], False
        for e in edges:
            da, db = deg.get(e.a, 0), deg.get(e.b, 0)
            spur = (da == 1 and db >= 3) or (db == 1 and da >= 3)
            junction = e.b if da == 1 else e.a
            if spur and e.length < limit(junction):
                changed = True
                continue
            keep.append(e)
        edges = keep
        if not changed:
            break
    return edges


def drop_serifs(edges: List[Edge], max_arm: float, span: int) -> List[Edge]:
    """Remove slab serifs: at a three-way junction, two short dead ends that
    leave in roughly opposite directions are the serif's two arms, not
    strokes.  The stem then simply ends there, as a pen stroke would."""
    deg = _degrees(edges)
    at: Dict[int, List[Tuple[int, int]]] = {}
    for i, e in enumerate(edges):
        if e.a >= 0:
            at.setdefault(e.a, []).append((i, 0))
        if e.b >= 0:
            at.setdefault(e.b, []).append((i, 1))
    drop = set()
    for node, ends in at.items():
        if len(ends) != 3:
            continue
        arms = []
        for i, s in ends:
            e = edges[i]
            other = e.b if s == 0 else e.a
            if other != node and deg.get(other, 0) == 1 and e.length < max_arm:
                # chord junction -> tip: bracketed serifs leave the stem
                # almost parallel and only then turn outwards
                p = e.pts if s == 0 else e.pts[::-1]
                v = p[-1] - p[0]
                arms.append((i, v / max(float(np.hypot(*v)), 1e-9)))
        best = None
        for u in range(len(arms)):
            for v in range(u + 1, len(arms)):
                c = float(arms[u][1] @ arms[v][1])
                if c < -0.35 and (best is None or c < best[0]):
                    best = (c, arms[u][0], arms[v][0])
        if best:
            drop.update(best[1:])
    return [e for i, e in enumerate(edges) if i not in drop]


def _end_dir(pts: np.ndarray, at_start: bool, span: int) -> np.ndarray:
    """Unit vector pointing out of the edge at this end."""
    if at_start:
        p, q = pts[0], pts[min(len(pts) - 1, span)]
    else:
        p, q = pts[-1], pts[max(0, len(pts) - 1 - span)]
    v = p - q
    n = np.sqrt(v[0] * v[0] + v[1] * v[1])
    return v / n if n > 1e-9 else np.zeros(2)


def assemble_strokes(edges: List[Edge], span: int):
    """Glue edges at junctions, straightest continuation first.

    Returns [(points, pinned_indices, closed, free_start, free_end)].
    Pinned indices are the junction passages, which smoothing must not move
    (other strokes end there); a free end is a real stroke tip, not a
    junction."""
    deg = _degrees(edges)

    def node_at(end):
        i, s = end
        return edges[i].a if s == 0 else edges[i].b

    def free(end):
        return deg.get(node_at(end), 0) == 1

    ends_at: Dict[int, List[Tuple[int, int]]] = {}
    for i, e in enumerate(edges):
        if e.a >= 0:
            ends_at.setdefault(e.a, []).append((i, 0))
        if e.b >= 0:
            ends_at.setdefault(e.b, []).append((i, 1))

    partner: Dict[Tuple[int, int], Tuple[int, int]] = {}
    for node, ends in ends_at.items():
        dirs = {e: _end_dir(edges[e[0]].pts, e[1] == 0, span) for e in ends}
        pool = list(ends)
        while len(pool) >= 2:
            best, score = None, -9.0
            for u in range(len(pool)):
                for v in range(u + 1, len(pool)):
                    eu, ev = pool[u], pool[v]
                    if eu[0] == ev[0] and len(edges[eu[0]].pts) < 6:
                        continue
                    # 1 = straight on; rounded, so that a symmetric fork is a tie
                    s = -round(float(dirs[eu][0] * dirs[ev][0] + dirs[eu][1] * dirs[ev][1]), 9)
                    if s > score:
                        best, score = (u, v), s
            if best is None:
                break
            eu, ev = pool[best[0]], pool[best[1]]
            partner[eu], partner[ev] = ev, eu
            pool = [e for k, e in enumerate(pool) if k not in best]

    seen = set()

    def walk(start):
        out, pins, cur, last = [], [], start, start
        while cur not in seen:
            i, s = cur
            seen.add(cur)
            far = (i, 1 - s)
            seen.add(far)
            last = far
            seq = edges[i].pts if s == 0 else edges[i].pts[::-1]
            if out:
                pins.append(len(out) - 1)
                seq = seq[1:]
            out.extend(seq)
            nxt = partner.get(far)
            if nxt is None:
                break
            cur = nxt
        return np.array(out), pins, last

    strokes = []
    for i, e in enumerate(edges):
        if e.a < 0 and e.b < 0:
            strokes.append((e.pts, [], True, False, False))
            seen.add((i, 0))
            seen.add((i, 1))
    all_ends = [(i, s) for i in range(len(edges)) for s in (0, 1)]
    for e in all_ends:  # open strokes start at unpaired ends
        if e not in seen and e not in partner:
            pts, pins, last = walk(e)
            strokes.append((pts, pins, False, free(e), free(last)))
    for e in all_ends:  # the rest are closed chains through junctions
        if e not in seen:
            pts, pins, last = walk(e)
            closed = math.dist(pts[0], pts[-1]) < 1.5
            strokes.append((pts, pins, closed, False, False))
    return [s for s in strokes if len(s[0]) >= 2]


def _kernel(r: int, sigma: float) -> np.ndarray:
    """Gaussian weights.  Rounded to 2^-40, so that their sum is exact and exp of the computer does not matter."""
    q = float(1 << 40)
    k = np.rint(np.exp(-0.5 * (np.arange(-r, r + 1) / sigma) ** 2) * q) / q
    return k / k.sum()


def _convolved(ext: np.ndarray, k: np.ndarray) -> np.ndarray:
    """np.convolve(..., mode="valid") of both columns, in a fixed order: numpy hands it to BLAS, which adds up
    in an order of its own on every computer."""
    n = len(ext) - len(k) + 1
    out = np.zeros((n, 2))
    for i, v in enumerate(k.tolist()):
        out += v * ext[i:i + n]
    return out


def _gauss_open(p: np.ndarray, sigma: float) -> np.ndarray:
    """Gaussian smoothing with both end points fixed (odd reflection)."""
    n = len(p)
    if n < 4 or sigma <= 0:
        return p.copy()
    r = int(min(3 * sigma, n - 1))
    if r < 1:
        return p.copy()
    k = _kernel(r, sigma)
    head = 2 * p[0] - p[1:r + 1][::-1]
    tail = 2 * p[-1] - p[-r - 1:-1][::-1]
    ext = np.vstack([head, p, tail])
    out = _convolved(ext, k)
    out[0], out[-1] = p[0], p[-1]
    return out


def _gauss_closed(p: np.ndarray, sigma: float) -> np.ndarray:
    q = p[:-1]
    n = len(q)
    r = int(min(3 * sigma, n // 2))
    if r < 1:
        return p.copy()
    k = _kernel(r, sigma)
    ext = np.vstack([q[-r:], q, q[:r]])
    out = _convolved(ext, k)
    return np.vstack([out, out[:1]])


def smooth_stroke(pts: np.ndarray, pins: List[int], closed: bool,
                  sigma: float) -> np.ndarray:
    if closed and not pins:
        return _gauss_closed(pts, sigma)
    cuts = [0] + sorted(set(i for i in pins if 0 < i < len(pts) - 1)) + [len(pts) - 1]
    out = [pts[:1]]
    for a, b in zip(cuts[:-1], cuts[1:]):
        out.append(_gauss_open(pts[a:b + 1], sigma)[1:])
    return np.vstack(out)


def rdp(points: np.ndarray, eps: float) -> np.ndarray:
    if len(points) < 3:
        return points
    a, b = points[0], points[-1]
    d = b - a
    n = np.sqrt(d[0] * d[0] + d[1] * d[1])
    rel = points - a
    if n == 0:
        dist = np.sqrt(rel[:, 0] * rel[:, 0] + rel[:, 1] * rel[:, 1])
    else:
        dist = np.abs(d[0] * rel[:, 1] - d[1] * rel[:, 0]) / n
    dist = np.rint(dist * 1e6) / 1e6        # the farthest of a symmetric arc is a tie, not a matter of the last bit
    i = int(np.argmax(dist))
    if dist[i] > eps:
        return np.vstack([rdp(points[:i + 1], eps)[:-1], rdp(points[i:], eps)])
    return np.array([a, b])


def _extend_tip(pts: np.ndarray, at_start: bool, mask: np.ndarray,
                dist: np.ndarray, span: int) -> np.ndarray:
    """Thinning stops short of a stroke tip; walk on to where the pen
    centre was (ink edge minus the local half width)."""
    end = pts[0] if at_start else pts[-1]
    v = _end_dir(pts, at_start, span)
    if not v.any():
        return pts
    h, w = mask.shape
    r = float(dist[int(round(end[1])), int(round(end[0]))])
    t = 0.0
    while True:
        q = end + v * (t + 1.0)
        xi, yi = int(round(q[0])), int(round(q[1]))
        if not (0 <= xi < w and 0 <= yi < h) or not mask[yi, xi]:
            break
        t += 1.0
    ext = t - r
    if ext < 1.0:
        return pts
    tip = end + v * ext
    return np.vstack([tip, pts]) if at_start else np.vstack([pts, tip])


def trace_centerline(mask: np.ndarray, spur: float = 2.2, min_spur: float = 0.0,
                     sigma: float = 4.0, eps: float = 0.5,
                     extend_tips: bool = True,
                     serif_arm: float = 0.0) -> List[np.ndarray]:
    """Single-line strokes along the centre of the ink in ``mask``.

    spur: a dead end hanging off a junction is dropped when it is shorter
        than ``spur`` times the ink half-width at that junction (thinning
        noise scales with the stroke it sits on).
    min_spur: absolute floor for that length, px.
    serif_arm: when > 0, slab serifs with arms up to this long (px) are
        removed (see ``drop_serifs``).
    sigma: smoothing along the stroke, px.  eps: RDP tolerance, px.
    Returns (n, 2) float arrays of (x, y) pixel coordinates.
    """
    mask = np.asarray(mask) > 0
    if not mask.any():
        return []
    h, w = mask.shape
    dist = half_width(mask)
    sk = minimal_skeleton(thin(mask))
    edges, node_xy = skeleton_graph(sk)
    if not edges:
        return []
    node_r = [float(dist[min(h - 1, int(round(y))), min(w - 1, int(round(x)))])
              for x, y in node_xy]
    edges = prune_spurs(edges, min_spur, node_r=node_r, k=spur)
    r_med = float(np.median(dist[sk > 0])) if sk.any() else 1.0
    span = max(3, int(round(1.5 * r_med)))
    if serif_arm > 0:
        edges = drop_serifs(edges, serif_arm, span)

    strokes = []
    for pts, pins, closed, free_a, free_b in assemble_strokes(edges, span):
        if extend_tips and free_a:
            n0 = len(pts)
            pts = _extend_tip(pts, True, mask, dist, span)
            pins = [i + len(pts) - n0 for i in pins]
        if extend_tips and free_b:
            pts = _extend_tip(pts, False, mask, dist, span)
        sm = smooth_stroke(pts, pins, closed, sigma)
        strokes.append(rdp(sm, eps))
    return strokes
