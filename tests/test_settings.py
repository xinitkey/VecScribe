"""Choosing a font, putting settings back, lines that are written already."""

import pytest
from test_app import http       # noqa: F401  (the fixture)

from vecscribe.fonts import FontLibrary
from vecscribe.layout.sheets import SheetError, make_sheet
from vecscribe.profile import MachineProfile
from vecscribe.studio import Studio, StudioError

RUSSIAN = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя"
BUNDLED = {"caveat", "neucha", "pangolin", "shantell", "propis", "playpen", "yomogi", "klee", "vibes", "technical"}


def tops(note):
    return [min((y for s in sheet for _, y in s), default=None) for sheet in note.sheets]


def test_every_bundled_font_has_the_letters_and_figures_itself():
    fonts = FontLibrary()
    assert {f.id for f in fonts.list() if f.bundled} == BUNDLED
    for font_id in BUNDLED:
        glyphs = fonts.get(font_id).glyphs
        assert not [c for c in RUSSIAN + "0123456789.,:;!?()+-=" if c not in glyphs and (font_id != "technical" or c.isalnum())], font_id
        assert fonts.get(font_id).license


@pytest.mark.parametrize("font_id", sorted(BUNDLED - {"technical"}))
def test_figures_are_not_drawn_as_letters(font_id):
    """Bad Script was removed for this: its 3 was its з."""
    glyphs = FontLibrary().get(font_id).glyphs
    for figure, letters in {"3": "зЗ", "6": "б", "0": "оО", "4": "ч", "1": "l"}.items():
        for letter in letters:
            assert glyphs[figure] != glyphs[letter], (font_id, figure, letter)


def test_samples_show_every_font():
    samples = Studio().font_samples("Съешь 123")
    assert {s["id"] for s in samples} == BUNDLED and all(s["strokes"] for s in samples)
    for s in samples:
        xs, ys = [v for st in s["strokes"] for v in st[::2]], [v for st in s["strokes"] for v in st[1::2]]
        assert 0 <= min(xs) and max(xs) <= s["width"] and 0 <= min(ys) and max(ys) <= s["height"]
    assert len({str(s["strokes"]) for s in samples}) == len(samples)
    assert Studio().font_samples("") and Studio().font_samples("а" * 5000)


def test_http_samples_and_resets(http):
    status, samples = http("GET", "/api/fonts/samples?text=abc")
    assert status == 200 and len(samples) == len(BUNDLED)
    http("PATCH", "/api/profile", {"travel_x": 120, "axes": {"calibrated": True}, "pen": {"z_down": 3.0, "calibrated": True},
                                   "motion": {"draw_feed": 900}})
    status, profile = http("POST", "/api/profile/reset", {"part": "axes"})
    assert status == 200 and not profile["axes"]["calibrated"] and profile["travel_x"] == MachineProfile().travel_x
    assert profile["pen"]["calibrated"] and profile["motion"]["draw_feed"] == 900       # the others stay
    profile = http("POST", "/api/profile/reset", {"part": "pen"})[1]
    assert not profile["pen"]["calibrated"] and profile["pen"]["z_down"] == MachineProfile().pen.z_down
    assert http("POST", "/api/profile/reset", {"part": "speed"})[1]["motion"]["draw_feed"] == MachineProfile().motion.draw_feed
    assert http("POST", "/api/profile/reset", {"part": "link"})[0] == 400


def test_after_a_reset_nothing_is_drawn_before_it_is_calibrated_again():
    st = Studio()
    st.profiles.update({"axes": {"calibrated": True}, "pen": {"calibrated": True}})
    st.connect("mock")
    try:
        st.command("zero")
        assert all(st.status()["readiness"].values())
        st.reset_profile("axes")
        ready = st.status()["readiness"]
        assert not ready["origin"] and not st.profiles.get().axes.calibrated        # the simulator needs no axes
        st.guard._simulated = False
        assert not st.guard.readiness()["axes"]
        with pytest.raises(StudioError):
            st.reset_profile("everything")
    finally:
        st.disconnect()


def test_skipped_lines_stay_free_on_the_first_sheet_only():
    st = Studio()
    text = "слово " * 500
    plain, skipped = (st.note_text(text, sheet="a5", overrides={"skip": n}) for n in (0, 6))
    step = make_sheet("a5", {}).line_step
    assert tops(skipped)[0] == pytest.approx(tops(plain)[0] + 6 * step, abs=1.5)
    assert tops(skipped)[1] == pytest.approx(tops(plain)[1], abs=1.5) and len(skipped.sheets) >= len(plain.sheets)


@pytest.mark.parametrize("block", ["|а|б|\n|-|-|\n" + "|1|2|\n" * 8, "# Тема", "$$\\sum_{i=1}^n\\frac{a}{b}$$", "- пункт\n- ещё"])
@pytest.mark.parametrize("skip", [3, 12, 17, 60])
def test_nothing_is_drawn_into_the_skipped_lines_or_below_the_sheet(block, skip):
    note = Studio().note_text(block + "\n\nтекст", sheet="notebook", overrides={"skip": skip})
    spec = make_sheet("notebook", {})
    for n, sheet in enumerate(note.sheets):
        ys = [y for s in sheet for _, y in s]
        if ys:
            assert max(ys) <= spec.height - spec.bottom + 3
            assert n or min(ys) >= min(spec.top + skip * spec.line_step, spec.height) - 1.5


def test_skipped_lines_have_limits():
    for bad in (-1, 201, "x"):
        with pytest.raises(SheetError):
            make_sheet("notebook", {"skip": bad})
