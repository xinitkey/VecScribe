"""Skeleton and ink half-width of a binary mask, in plain NumPy."""

from __future__ import annotations

from typing import List

import numpy as np

# neighbours clockwise from north: P2..P9 in Zhang and Suen's notation
_THIN_END = 6       # ink in the 5 x 5 pixels around the end of a line that is thin already
_RING = ((-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1))


def _neighbours(img: np.ndarray) -> List[np.ndarray]:
    padded = np.pad(img, 1)
    h, w = img.shape
    return [padded[1 + dy:1 + dy + h, 1 + dx:1 + dx + w] for dy, dx in _RING]


def _removable(img: np.ndarray, second: bool) -> np.ndarray:
    n = _neighbours(img)
    count = np.zeros(img.shape, np.int8)
    rises = np.zeros(img.shape, np.int8)
    for a, b in zip(n, n[1:] + n[:1]):
        count += a
        rises += (~a & b)
    north, east, south, west = n[0], n[2], n[4], n[6]
    if second:
        edges = ~(north & east & west) & ~(north & south & west)
    else:
        edges = ~(north & east & south) & ~(east & south & west)
    drop = img & (count >= 2) & (count <= 6) & (rises == 1) & edges
    # the end of a slanted line two pixels wide looks like a corner: without this
    # such lines are eaten up from their ends
    ys, xs = np.nonzero(drop & (count == 2))
    if len(ys):
        padded = np.pad(img, 2)
        around = sum(padded[ys + dy, xs + dx].astype(np.int8) for dy in range(5) for dx in range(5))
        drop[ys[around < _THIN_END], xs[around < _THIN_END]] = False
    return drop


def thin(mask: np.ndarray) -> np.ndarray:
    """One-pixel skeleton (Zhang & Suen, 1984); connectivity is preserved."""
    img = np.asarray(mask, bool).copy()
    while True:
        changed = False
        for second in (False, True):
            drop = _removable(img, second)
            if drop.any():
                img &= ~drop
                changed = True
        if not changed:
            return img


def half_width(mask: np.ndarray) -> np.ndarray:
    """Approximate distance from each ink pixel to the paper.

    Alternating 4- and 8-neighbour erosions make the structuring element an
    octagon; the factor spreads its error to both sides of the true distance.
    """
    img = np.asarray(mask, bool).copy()
    out = np.zeros(img.shape, np.float32)
    step = 0
    while img.any():
        out += img
        n = _neighbours(img)
        keep = img & n[0] & n[2] & n[4] & n[6]
        if step % 2:
            keep &= n[1] & n[3] & n[5] & n[7]
        img = keep
        step += 1
    return out * 1.05
