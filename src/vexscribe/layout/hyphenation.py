"""Russian (and fallback Latin) word breaks, after P. Khristov's rules."""

from __future__ import annotations

import re
from typing import List

_V = "аеёиоуыэюяіїє" + "aeiouy"
_C = "бвгджзклмнпрстфхцчшщ" + "bcdfghjklmnpqrstvwxz"
_X = "йьъ"
_ANY = _V + _C + _X
_RULES = [re.compile(p, re.IGNORECASE) for p in (
    f"([{_X}])([{_ANY}][{_ANY}])",
    f"([{_V}])([{_V}][{_ANY}])",
    f"([{_V}][{_C}])([{_C}][{_V}])",
    f"([{_C}][{_V}])([{_C}][{_V}])",
    f"([{_V}][{_C}])([{_C}][{_C}][{_V}])",
    f"([{_V}][{_C}][{_C}])([{_C}][{_C}][{_V}])",
)]
_WORD = re.compile(f"[{_ANY}]+", re.IGNORECASE)
_HAS_VOWEL = re.compile(f"[{_V}]", re.IGNORECASE)
_MIN_PART = 2


def break_points(word: str) -> List[int]:
    """Indices where "word[:i]-" / "word[i:]" may be split."""
    if word.isupper():      # abbreviations stay whole
        return []
    points = set()
    for m in _WORD.finditer(word):
        part, base = m.group(), m.start()
        for rule in _RULES:
            pos = 0
            while True:
                hit = rule.search(part, pos)
                if not hit:
                    break
                points.add(base + hit.end(1))
                pos = hit.start() + 1
        # both halves need two letters and a vowel
        points -= {base + i for i in range(len(part) + 1)
                   if i < _MIN_PART or len(part) - i < _MIN_PART
                   or not _HAS_VOWEL.search(part[:i]) or not _HAS_VOWEL.search(part[i:])
                   or part[i:i + 1].lower() in _X}
    return sorted(points)
