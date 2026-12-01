"""Math and technical signs: every one has a neat single-line glyph in any bundled font."""

import pytest

from vecscribe.fonts import FontLibrary
from vecscribe.layout.typeface import Typeface

SIGNS = ("ζηικνξυχψΓΘΛΞΠΦΨΥΔΣΩ∏∐∮∬∭⋃⋂⨁⨂∑∫∇∂∝∼≡≅≪≫⊂⊃⊆⊇∪∩∉∋∄∧∨¬⇔⇐↦⇄∓⊕⊗∘∴∵⋯⋮⋱"
         "ℏℓℝℕℤℚℂ⟨⟩⌊⌋⌈⌉′″‴℃№·°"
         "ΑΒΕΖΗΙΚΜΝΟΡΤΧοςϑϱϰ∣∖⟹⟸⟺⟵⇌△≃⋆〈〉‒")
FONT_IDS = ["caveat", "neucha", "pangolin", "shantell", "technical"]


@pytest.mark.parametrize("font_id", FONT_IDS)
def test_every_sign_has_a_glyph(font_id):
    lib = FontLibrary()
    face = Typeface(lib.chain(font_id))
    missing = [c for c in SIGNS if face.glyph(c) is None]
    assert not missing


def test_shapes_are_sane():
    face = Typeface([FontLibrary().get("technical")])
    for c in SIGNS:
        shape = face.glyph(c)
        assert shape is not None, c
        assert shape.width > 0, c
        for stroke in shape.strokes:
            assert len(stroke) >= 2, c
            for x, y in stroke:
                assert -2.4 <= y <= 0.8, (c, y)
                assert -0.01 <= x <= 3.0, (c, x)
