"""Pictures in a text: the line that mentions one, the store of them, and how they stand on a sheet."""

import io
import itertools
import math
import os
import time

import ezdxf
import pytest
from PIL import Image, ImageDraw

from test_app import http, multipart     # noqa: F401  (the fixture and the form of an upload)

from vecscribe import cli
from vecscribe.document import Align, DocumentError, Kind, load_document, parse_markdown, to_markdown
from vecscribe.document import picture as pictures
from vecscribe.document.model import Block, Picture, Span
from vecscribe.document.picture import PictureStore, PictureStrokes, draw_picture, picture_line, write_picture
from vecscribe.fonts import FontLibrary
from vecscribe.layout.notebook import layout_note
from vecscribe.layout.sheets import SHEETS, HandStyle, make_sheet
from vecscribe.notes import with_pictures
from vecscribe.profile import ProfileStore
from vecscribe.studio import Studio

FONT = FontLibrary().get("caveat")
CALM = HandStyle(jitter=0.0, variety=0.0, hyphenate=False)


def image(width=400, height=300, line=6, fmt="PNG"):
    im = Image.new("RGB", (width, height), "white")
    d = ImageDraw.Draw(im)
    d.ellipse((width // 8, height // 6, width * 7 // 8, height * 5 // 6), outline="black", width=line)
    d.line((0, 0, width - 1, height - 1), fill="black", width=line)
    out = io.BytesIO()
    im.save(out, fmt)
    return out.getvalue()


def svg(width="100mm", height="80mm", box="0 0 100 80"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{box}">'
            f'<g fill="none" stroke="black" stroke-width="0.3"><rect x="0" y="0" width="100" height="80"/></g></svg>').encode()


def dxf():
    doc = ezdxf.new("R2010", setup=True)
    doc.units = 4
    doc.modelspace().add_lwpolyline([(0, 0), (100, 0), (100, 80), (0, 80)], close=True)
    out = io.StringIO()
    doc.write(out)
    return out.getvalue().encode()


@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    pictures._cache.clear()
    yield s
    s.disconnect()


def ink(note, sheet=0):
    return note.sheets[sheet]


def flat(strokes):
    return [p for s in strokes for p in s]


def box(strokes):
    xs, ys = zip(*(p for s in strokes for p in s))
    return min(xs), min(ys), max(xs), max(ys)


def length(strokes):
    return sum(math.dist(a, b) for s in strokes for a, b in zip(s, s[1:]))


def stored(studio):
    folder = studio.pictures.folder
    return sorted(p.name for p in folder.iterdir()) if folder.exists() else []


# ---- the line ------------------------------------------------------------------------------- #
@pytest.mark.parametrize("caption, name, width, options, align", [
    ("", "a.png", None, (), "center"), ("подпись", "Мой-рисунок.JPG", 60.0, (), "left"), ("c", "a.svg", 12.5, (("thick", "false"),), "right"),
    ("c", "a.dxf", None, (("rotate", "90"),), "center"), ("c", "dir/a.webp", 100.0, (("dark", "-20"), ("detail", "fine"), ("mode", "shade"),
                                                                                     ("rotate", "270"), ("thick", "true")), "right"),
    ("a b c", "a.tiff", 1000.0, (("mode", "waves"),), "left"),
])
def test_a_picture_written_is_read_as_it_was(caption, name, width, options, align):
    p = Picture(name, b"", width, options)
    line = write_picture(p, caption, align)
    assert picture_line(line) == (caption, p, align)
    assert write_picture(picture_line(line)[1], caption, align) == line


@pytest.mark.parametrize("line, found", [
    ("![](a.png)", ("", "a.png")), ("  ![cap](a.PNG)  ", ("cap", "a.PNG")), ("![c](dir/a.png)", ("c", "dir/a.png")),
    ("![c](a.png){}", ("c", "a.png")), ("![c](Мой-рисунок.png)", ("c", "Мой-рисунок.png")),
    ("![c](a.heic)", None), ("![c](a.pdf)", None), ("![c](a.txt)", None), ("![c](a)", None), ("![c](http://x/a.jpg)", None),
    ("![c](my file.png)", None), ("![c [x]](a.png)", None), ("text ![c](a.png)", None), ("![c](a.png) text", None),
    ("![c](a.png){width=60}{x}", None), ("[c](a.png)", None), ("![c]( a.png)", None), ("", None),
])
def test_what_is_a_picture_line(line, found):
    got = picture_line(line)
    assert (got and (got[0], got[1].name)) == found


@pytest.mark.parametrize("options, width, known, align", [
    ("width=60", 60.0, (), "center"), ("width=60mm", 60.0, (), "center"), ("width=6,5", 6.5, (), "center"), ("width=-3", None, (), "center"),
    ("width=0", None, (), "center"), ("width=nan", None, (), "center"), ("width=inf", None, (), "center"), ("width=1e9", 1000.0, (), "center"),
    ("width=abc", None, (), "center"), ("width=", None, (), "center"), ("align=right", None, (), "right"), ("align=up", None, (), "center"),
    ("mode=", None, (), "center"), ("bogus=1 thick=true", None, (("thick", "true"),), "center"), ("dark=10 dark=20", None, (("dark", "20"),), "center"),
    (" width = 5 ", None, (), "center"), ("rotate=90 detail=fine", None, (("detail", "fine"), ("rotate", "90")), "center"),
])
def test_the_options_of_a_picture(options, width, known, align):
    _, p, a = picture_line(f"![c](a.png){{{options}}}")
    assert (p.width, p.options, a) == (width, known, align)


def test_the_line_has_the_same_meaning_in_a_text_and_in_a_picture_block():
    blocks = parse_markdown("до\n\n![подпись **x**](a.png){width=60 align=right}\n\nпосле")
    pic = [b for b in blocks if b.kind is Kind.PICTURE]
    assert len(pic) == 1 and pic[0].picture.name == "a.png" and pic[0].picture.width == 60 and pic[0].align.value == "right"
    assert pic[0].text == "подпись x" and not pic[0].picture.data
    assert parse_markdown("![x](a.png)")[0].kind is Kind.PICTURE
    assert parse_markdown("текст ![x](a.png)")[0].kind is Kind.PARAGRAPH
    again = to_markdown(parse_markdown("![подпись](a.png){width=60 mode=waves align=right}"))
    assert again.strip() == "![подпись](a.png){width=60 mode=waves align=right}"
    block = Block(Kind.PICTURE, [Span("a [b]")], align=Align.CENTER, picture=Picture("a.png"))
    assert to_markdown([block]).strip() == "![a b](a.png)"          # brackets of a caption would end it
    assert parse_markdown("![a [b]](a.png)")[0].kind is Kind.PARAGRAPH


# ---- names ------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("given, kept", [
    ("Мой рисунок 1.png", "Мой-рисунок-1.png"), ("a.PNG", "a.png"), ("../../x.png", "x.png"), ("..\\..\\x.png", "x.png"),
    ("C:\\Users\\me\\x.png", "x.png"), ("/etc/x.png", "x.png"), ("a b&c#d.jpeg", "a-b-c-d.jpeg"),
    ("!!!.png", "picture.png"), ("x" * 100 + ".png", "x" * 40 + ".png"), ("фото.JPG", "фото.jpg"),
])
def test_a_picture_gets_a_name_a_text_can_mention(studio, given, kept):
    assert studio.add_picture(image(40, 30), given) == kept
    assert stored(studio) == [kept]
    assert picture_line(f"![]({kept})")


def test_a_picture_stays_inside_its_folder(studio):
    folder = studio.pictures.folder
    name = studio.add_picture(image(40, 30), "../../x.png")
    assert name == "x.png" and (folder / "x.png").is_file()
    assert os.listdir(folder.parent) == [folder.name] and os.listdir(folder) == ["x.png"]
    assert studio.pictures.get("../x.png") is None and studio.pictures.get("sub/x.png") is None
    assert studio.pictures.get("..\\x.png") is None and studio.pictures.get(str(folder / "x.png")) is None
    assert studio.pictures.get("x.png") is not None and studio.pictures.get("nothing.png") is None
    assert studio.pictures.get("") is None and studio.pictures.get(".") is None


def test_the_same_name_with_other_content_is_another_picture_and_the_same_content_is_one(studio):
    a, b = image(40, 30), image(50, 30)
    first = studio.add_picture(a, "Мой рисунок.png")
    assert studio.add_picture(a, "Мой рисунок.png") == first == studio.add_picture(a, "../другое/Мой рисунок.png")
    second = studio.add_picture(b, "Мой рисунок.png")
    assert second == "Мой-рисунок-2.png" and studio.add_picture(b, "Мой рисунок.png") == second
    assert studio.add_picture(a, "Мой рисунок.png") == first
    assert studio.pictures.get(first) == a and studio.pictures.get(second) == b and stored(studio) == sorted([first, second])
    assert studio.add_picture(image(60, 30), "Мой рисунок.png") == "Мой-рисунок-3.png"


def test_what_is_not_a_picture_is_refused_and_nothing_is_kept(studio):
    for name in ("a.txt", "a.exe", "a", "a.pdf", "a.heic", "a.png.exe", ".png", ""):
        with pytest.raises(DocumentError) as e:
            studio.add_picture(image(40, 30), name)
        assert e.value.code == "not_a_picture", name
    for name, data in (("a.png", b"not a picture"), ("a.jpg", b""), ("a.png", image(40, 30)[:60]), ("a.gif", b"GIF89a")):
        with pytest.raises(DocumentError) as e:
            studio.add_picture(data, name)
        assert e.value.code == "photo_unreadable", name
    with pytest.raises(DocumentError) as e:
        studio.add_picture(b"x" * 20, "a.heic")
    assert stored(studio) == []


def test_a_picture_that_is_too_large_is_refused(studio, monkeypatch):
    monkeypatch.setattr(pictures, "MAX_PICTURE", 5000)
    data = image(200, 100)
    assert len(data) < 5000
    studio.add_picture(data, "small.png")
    with pytest.raises(DocumentError, match="too large"):
        studio.add_picture(data + b"\0" * 5000, "big.png")
    assert stored(studio) == ["small.png"]


def test_a_picture_with_too_many_pixels_is_refused(studio, monkeypatch):
    from vecscribe.document import photo
    monkeypatch.setattr(photo, "MAX_PIXELS", 1000)
    with pytest.raises(DocumentError) as e:
        studio.add_picture(image(100, 100), "big.png")
    assert e.value.code == "photo_large" and stored(studio) == []


def test_drawings_are_pictures_too(studio):
    assert studio.add_picture(dxf(), "План 1.DXF") == "План-1.dxf"
    assert studio.add_picture(svg(), "a b.svg") == "a-b.svg"


def test_a_part_file_never_stays(studio):
    studio.add_picture(image(40, 30), "a.png")
    assert not [n for n in os.listdir(studio.pictures.folder) if n.endswith(".part")]


def test_old_pictures_nobody_mentions_are_forgotten_and_the_others_kept(studio):
    names = {k: studio.add_picture(image(40 + n, 30), f"{k}.png") for n, k in enumerate(("old-used", "old-free", "new-free"))}
    long_ago = time.time() - (pictures.KEPT_DAYS + 5) * 86400
    for k in ("old-used", "old-free"):
        os.utime(studio.pictures.folder / names[k], (long_ago, long_ago))
    studio.draft.update({"text": f"![]({names['old-used']})", "format": "markdown"})
    studio.add_picture(image(99, 30), "another.png")             # tidying goes with adding
    assert stored(studio) == sorted([names["old-used"], names["new-free"], "another.png"])
    PictureStore(studio.pictures.folder.parent / "not-there").tidy("x")           # no folder: nothing to do


def test_adding_the_same_picture_again_makes_it_recent(studio):
    data = image(40, 30)
    name = studio.add_picture(data, "a.png")
    long_ago = time.time() - (pictures.KEPT_DAYS + 5) * 86400
    os.utime(studio.pictures.folder / name, (long_ago, long_ago))
    assert studio.add_picture(data, "a.png") == name
    studio.add_picture(image(41, 30), "other.png")
    assert name in stored(studio)


# ---- on a sheet: the real thing --------------------------------------------------------------------- #
def note_of(studio, text, **kw):
    return studio.note_text(text, sheet=kw.pop("sheet", "notebook"), style={"jitter": 0, "variety": 0}, **kw)


def test_width_alignment_and_caption_are_respected(studio):
    name = studio.add_picture(image(), "p.png")
    spec = SHEETS["notebook"]
    for width in (30, 60, 100):
        got = box(ink(note_of(studio, f"![]({name}){{width={width} thick=false}}")))
        assert 0.95 * width <= got[2] - got[0] <= width + 0.1 and 0.9 * width * 0.75 <= got[3] - got[1] <= width * 0.75 + 0.1
    left, right, centre = (box(ink(note_of(studio, f"![]({name}){{width=60 align={a}}}"))) for a in ("left", "right", "center"))
    assert left[0] == pytest.approx(15, abs=1.0) and right[2] == pytest.approx(spec.width - 8, abs=1.0)
    assert (centre[0] + centre[2]) / 2 == pytest.approx((15 + spec.width - 8) / 2, abs=1.0)
    plain, captioned = note_of(studio, f"![]({name}){{width=60}}"), note_of(studio, f"![подпись внизу]({name}){{width=60}}")
    assert len(ink(captioned)) > len(ink(plain))
    top = box(ink(plain))[3]
    below = [s for s in captioned.sheets[0] if min(y for _, y in s) > top]
    assert below and (box(below)[0] + box(below)[2]) / 2 == pytest.approx((15 + spec.width - 8) / 2, abs=4)
    low = box(ink(note_of(studio, f"![подпись внизу]({name}){{width=60 align=left}}")))
    assert low[0] == pytest.approx(15, abs=1.0)                 # the caption is aligned like the picture


def test_a_wider_picture_than_the_sheet_is_made_to_fit_and_a_tall_one_is_made_smaller(studio):
    wide, tall = studio.add_picture(image(), "w.png"), studio.add_picture(image(300, 1200), "t.png")
    got = box(ink(note_of(studio, f"![]({wide}){{width=900}}")))
    assert got[2] - got[0] <= 165 - 15 - 8 + 0.5
    note = note_of(studio, f"![]({tall})")
    x0, y0, x1, y1 = box(ink(note))
    assert len(note.sheets) == 1 and y1 - y0 <= 205 - 10 - 8 + 1 and y1 <= 205 - 8 + 1 and x1 - x0 < 60
    captioned = note_of(studio, f"![подпись]({tall})")
    assert len(captioned.sheets) == 1 and max(y for _, y in flat(ink(captioned))) <= 205 - 8 + 1


def test_text_after_a_picture_starts_below_it(studio):
    name = studio.add_picture(image(), "p.png")
    alone = ink(note_of(studio, f"![]({name}){{width=60}}"))
    before = ink(note_of(studio, "до"))
    strokes = ink(note_of(studio, f"до\n\n![]({name}){{width=60}}\n\nпосле"))
    drawn, text_after = strokes[len(before):len(before) + len(alone)], strokes[len(before) + len(alone):]
    assert box(drawn)[2] - box(drawn)[0] == pytest.approx(box(alone)[2] - box(alone)[0], abs=0.01) and len(text_after) >= 5
    assert box(before)[3] < box(drawn)[1] and box(drawn)[3] < box(text_after)[1]


def test_a_picture_that_does_not_fit_goes_to_the_next_page(studio):
    name = studio.add_picture(image(), "p.png")
    sizes = set()
    for filler in range(1, 14):
        note = note_of(studio, "\n\n".join(["ом"] * filler) + f"\n\n![]({name}){{width=100}}\n\nконец")
        found = [(i, box([s for s in sheet if len(s) > 60])) for i, sheet in enumerate(note.sheets) if [s for s in sheet if len(s) > 60]]
        assert len(found) == 1, filler           # the whole picture is on one sheet
        (page, got), = found
        sizes.add(round(got[3] - got[1]))
        assert got[3] <= 205 - 8 + 1
    assert len(sizes) == 1


def test_missing_and_unreadable_pictures_are_counted_not_drawn(studio):
    note = studio.note_text("до\n\n![](нет.png)\n\n![a](нет.png)\n\nпосле")
    assert note.left_out == {"file": 2} and len(note.sheets) == 1 and not note.missing
    (studio.pictures.folder).mkdir(parents=True, exist_ok=True)
    (studio.pictures.folder / "bad.png").write_bytes(b"not a picture")
    note = studio.note_text("![](bad.png)\n\n![](нет.png)")
    assert note.left_out == {"picture": 1, "file": 1}
    assert studio.note_text("текст").left_out == {}


@pytest.mark.parametrize("options", [
    "width=abc", "width=-5", "mode=zzz", "rotate=7", "rotate=abc", "dark=999", "dark=nan", "dark=x", "detail=x", "mode=", "bogus=1",
    "size=1", "width=60 mode=zzz", "fit=zzz", "=1", "mode==", "width=1e999", "align=zzz",
])
def test_bad_options_never_raise_out_of_a_note(studio, options):
    name = studio.add_picture(image(120, 90), "p.png")
    note = studio.note_text(f"до\n\n![]({name}){{{options}}}\n\nпосле")
    assert len(note.sheets) == 1 and note.left_out in ({}, {"picture": 1})


@pytest.mark.parametrize("options", ["rotate=7", "rotate=abc", "scale=0", "thick=maybe", "mode=zzz", "width=-1", "rotate=45"])
def test_bad_options_of_a_drawing_never_raise_either(studio, options):
    name = studio.add_picture(svg(), "d.svg")
    note = studio.note_text(f"до\n\n![]({name}){{{options}}}\n\nпосле")
    assert len(note.sheets) == 1 and note.left_out in ({}, {"picture": 1})


def test_options_change_how_a_photo_is_drawn(studio):
    name = studio.add_picture(image(200, 150), "p.png")
    got = {m: ink(note_of(studio, f"![]({name}){{width=60 mode={m}}}")) for m in ("lines", "waves", "hatch", "shade")}
    assert all(got.values())
    for a, b in itertools.combinations(got, 2):
        assert got[a] != got[b], (a, b)
    plain, turned = box(ink(note_of(studio, f"![]({name}){{width=60}}"))), box(ink(note_of(studio, f"![]({name}){{width=60 rotate=90}}")))
    assert plain[2] - plain[0] > plain[3] - plain[1] and turned[3] - turned[1] > turned[2] - turned[0]
    flat = box(ink(note_of(studio, f"![]({name}){{rotate=180 width=60}}")))
    assert (flat[2] - flat[0], flat[3] - flat[1]) == pytest.approx((plain[2] - plain[0], plain[3] - plain[1]), abs=1.0)
    dark, light = (ink(note_of(studio, f"![]({name}){{width=60 dark={d}}}")) for d in (40, -40))
    assert dark and light and length(dark) != length(light)


def test_a_darker_photo_has_more_ink(studio):
    gradient = Image.linear_gradient("L").resize((200, 150)).convert("RGB")
    out = io.BytesIO()
    gradient.save(out, "PNG")
    name = studio.add_picture(out.getvalue(), "g.png")
    ink_of = lambda d: length(note_of(studio, f"![]({name}){{width=60 mode=hatch dark={d}}}").sheets[0])
    assert ink_of(40) > ink_of(0) > ink_of(-40)


@pytest.mark.parametrize("ext, make", [("svg", svg), ("dxf", dxf)])
def test_a_drawing_stands_in_a_text(studio, ext, make):
    name = studio.add_picture(make(), f"plan.{ext}")
    note = note_of(studio, f"![]({name}){{width=50 thick=false align=left}}")
    x0, y0, x1, y1 = box(ink(note))
    assert (x1 - x0, y1 - y0) == pytest.approx((50, 40), abs=0.5) and x0 == pytest.approx(15, abs=0.5)
    assert not note.left_out and not note.missing
    with_text = note_of(studio, f"текст\n\n![чертёж]({name}){{width=50}}\n\nпосле")
    assert not with_text.left_out and len(ink(with_text)) > len(ink(note)) + 10
    whole = note_of(studio, f"![]({name}){{thick=false}}")
    x0, y0, x1, y1 = box(ink(whole))
    assert x1 - x0 == pytest.approx(165 - 15 - 8, abs=1.0) and y1 - y0 == pytest.approx((x1 - x0) * 0.8, abs=1.0)


def test_a_drawing_too_large_for_the_sheet_is_made_to_fit_not_refused(studio):
    name = studio.add_picture(svg("400mm", "300mm", "0 0 100 80"), "big.svg")
    note = note_of(studio, f"![]({name})")
    assert not note.left_out and box(ink(note))[2] <= 165


def test_a_picture_is_cached_and_the_cache_is_bounded(monkeypatch):
    pictures._cache.clear()
    data = image(60, 45)
    calls = []
    real = pictures._draw
    monkeypatch.setattr(pictures, "_draw", lambda *a: calls.append(a) or real(*a))
    p = Picture("a.png", data, 50.0, (("mode", "lines"),))
    first = draw_picture(p, [FONT], 142.0, 180.0)
    again = draw_picture(Picture("a.png", data, 50.0, (("mode", "lines"),)), [FONT], 142.04, 180.0)
    assert again is first or again == first
    assert len(calls) == 1
    for other in (Picture("a.png", data, 40.0), Picture("a.png", data, 50.0, (("dark", "10"),)), Picture("a.png", data + b"\0", 50.0, (("mode", "lines"),)),
                  Picture("a.jpg", data, 50.0, (("mode", "lines"),))):
        draw_picture(other, [FONT], 142.0, 180.0)           # another width, option, content or kind: not the one that was kept
    assert len(calls) == 5
    draw_picture(p, [FONT], 100.0, 180.0)
    assert len(calls) == 6                                  # another room is another picture
    monkeypatch.setattr(pictures, "_draw", lambda *a: PictureStrokes([], 1.0, 1.0, []))
    for n in range(60):
        draw_picture(Picture("a.png", data, 20.0 + n), [FONT], 142.0, 180.0)
    assert len(pictures._cache) <= 32


def test_a_picture_that_cannot_be_drawn_is_not_cached():
    pictures._cache.clear()
    with pytest.raises(DocumentError):
        draw_picture(Picture("a.png", b"junk"), [FONT], 100.0, 100.0)
    with pytest.raises(DocumentError):
        draw_picture(Picture("a.txt", b"junk"), [FONT], 100.0, 100.0)
    assert not pictures._cache


def test_the_same_note_gives_the_same_strokes(studio):
    name = studio.add_picture(image(200, 150), "p.png")
    a, b = (note_of(studio, f"до\n\n![]({name}){{width=70}}\n\nпосле") for _ in range(2))
    assert a.sheets == b.sheets


# ---- on a sheet: the layout alone, with a rectangle for a picture ------------------------------------------ #
def rectangle(picture, width, height):
    w = min(width, picture.width or width)
    h = w * 0.75
    if h > height:
        w, h = height / 0.75, height
    return PictureStrokes([[(0, 0), (w, 0), (w, h), (0, h), (0, 0)]], w, h, [])


def laid(text, sheet="notebook", sizes=None, **kw):
    """The sheets of a note whose pictures are rectangles named x.png."""
    blocks = parse_markdown(text)
    for b in blocks:
        if b.picture:
            b.picture = Picture(b.picture.name, b"data", b.picture.width, b.picture.options)
    return layout_note(blocks, make_sheet(sheet, kw), [FONT], CALM, rectangle)


def rectangles(page):
    return [m for m in page.marks if len(m) == 1 and len(m[0]) == 5 and m[0][0] == m[0][-1]]


@pytest.mark.parametrize("sheet", ["notebook", "notebook-dense", "ruled", "a5", "a4", "spiral-a5"])
def test_every_picture_stays_on_its_sheet_whatever_comes_before(sheet):
    spec = SHEETS[sheet]
    for filler in range(0, 40, 3):
        r = laid("\n\n".join(["ом"] * filler) + "\n\n![](x.png){width=90}\n\nконец\n\n![](x.png)\n\n![подпись](x.png){width=40}", sheet)
        found = [rect for page in r.pages for rect in rectangles(page)]
        assert len(found) == 3, (sheet, filler)
        for page in r.pages:
            for x, y in (p for m in page.marks for s in m for p in s):
                assert 0 <= x <= spec.width and 0 <= y <= spec.height
            for rect in rectangles(page):
                assert rect[0][0][1] >= spec.top - 1e-6 or page is not r.pages[0] or filler == 0


def test_a_picture_goes_to_the_next_page_when_it_does_not_fit():
    first_top = {}
    for filler in range(1, 16):
        r = laid("\n\n".join(["ом"] * filler) + "\n\n![](x.png){width=120}\n\nконец")
        rects = [(i, rect[0]) for i, p in enumerate(r.pages) for rect in rectangles(p)]
        assert len(rects) == 1
        page, stroke = rects[0]
        ys = [y for _, y in stroke]
        assert max(ys) <= 205 - 8 + 1e-6
        first_top[filler] = (page, min(ys))
    assert {p for p, _ in first_top.values()} == {0, 1}
    assert all(abs(top - 10) < 1e-6 for p, top in first_top.values() if p == 1)
    assert min(top for p, top in first_top.values() if p == 0) > 10


def test_a_picture_higher_than_a_page_is_made_smaller_and_alone_on_its_page():
    r = laid("текст\n\n![](x.png){width=500}\n\nпосле", width=165, height=205)
    rect, = (rect for p in r.pages for rect in rectangles(p))
    ys = [y for _, y in rect[0]]
    assert max(ys) - min(ys) <= 205 - 10 - 8 + 1e-6
    r = laid("![подпись](x.png){width=500}")
    rect, = (rect for p in r.pages for rect in rectangles(p))
    ys = [y for _, y in rect[0]]
    assert len(r.pages) == 1 and max(ys) <= 205 - 8 and max(y for p in r.pages for m in p.marks for s in m for _, y in s) <= 205 - 8 + 1


def test_text_after_a_picture_starts_below_its_bottom_edge():
    r = laid("![](x.png){width=60}\n\nомом")
    page = r.pages[0]
    rect, = rectangles(page)
    bottom = max(y for _, y in rect[0])
    letters = [m for m in page.marks if m is not rect]
    assert len(letters) == 4 and min(y for m in letters for s in m for _, y in s) > bottom


def test_a_picture_in_the_middle_of_a_text_keeps_the_order_of_what_is_written():
    r = laid("первая\n\n![](x.png){width=40}\n\nвторая")
    marks = r.pages[0].marks
    at = marks.index(rectangles(r.pages[0])[0])
    rows = lambda ms: max(y for m in ms for s in m for _, y in s)
    assert 0 < at < len(marks) - 1 and rows(marks[:at]) < rows(marks[at:at + 1]) < rows(marks[at + 1:])


@pytest.mark.parametrize("align, where", [("left", 15), ("center", (15 + 157) / 2), ("right", 157)])
def test_the_alignment_of_a_picture_in_the_layout(align, where):
    rect, = rectangles(laid(f"![](x.png){{width=50 align={align}}}").pages[0])
    xs = [x for x, _ in rect[0]]
    got = {"left": min(xs), "center": (min(xs) + max(xs)) / 2, "right": max(xs)}[align]
    assert got == pytest.approx(where, abs=0.01) and max(xs) - min(xs) == pytest.approx(50)


def test_a_caption_is_under_the_picture_and_centred_with_it():
    r = laid("![подпись внизу](x.png){width=50 align=right}")
    page = r.pages[0]
    rect, = rectangles(page)
    letters = [m for m in page.marks if m is not rect]
    assert letters and min(y for m in letters for s in m for _, y in s) > max(y for _, y in rect[0])
    assert max(x for m in letters for s in m for x, _ in s) <= 157 + 1


def test_a_picture_without_data_is_left_out_and_the_text_goes_on():
    r = layout_note(parse_markdown("до\n\n![](x.png)\n\nпосле"), make_sheet("notebook", {}), [FONT], CALM, rectangle)
    assert r.left_out == {"file": 1} and not rectangles(r.pages[0]) and len(r.pages[0].marks) == 7
    nobody = layout_note(parse_markdown("до\n\n![](x.png)"), make_sheet("notebook", {}), [FONT], CALM)
    assert nobody.left_out == {"file": 1}


# ---- documents ------------------------------------------------------------------------------------------------ #
def a_pdf_with_a_picture():
    pdfium = pytest.importorskip("pypdfium2")
    import ctypes
    import pypdfium2.raw as raw
    doc = pdfium.PdfDocument.new()
    page = doc.new_page(595, 842)
    font = raw.FPDFText_LoadStandardFont(doc.raw, b"Helvetica")

    def text(t, x, y):
        o = raw.FPDFPageObj_CreateTextObj(doc.raw, font, 12.0)
        buf = ctypes.create_string_buffer((t + "\0").encode("utf-16-le"))
        raw.FPDFText_SetText(o, ctypes.cast(buf, raw.FPDF_WIDESTRING))
        raw.FPDFPageObj_Transform(o, 1, 0, 0, 1, x, y)
        raw.FPDFPage_InsertObject(page.raw, o)
    text("Text above the picture", 60, 780)
    text("Text below the picture", 60, 400)
    jpeg = image(400, 300, fmt="JPEG")
    try:
        for w, h, x, y in ((200, 150, 100, 500), (10, 10, 20, 20)):           # and a speck
            o = pdfium.PdfImage.new(doc)
            o.load_jpeg(io.BytesIO(jpeg), inline=True)
            o.set_matrix(pdfium.PdfMatrix().scale(w, h).translate(x, y))
            page.insert_obj(o)
    except (AttributeError, TypeError) as e:         # another pypdfium2 than the one this was written for
        pytest.skip(f"cannot make a PDF with a picture: {e}")
    page.gen_content()
    out = io.BytesIO()
    doc.save(out)
    return out.getvalue()


@pytest.fixture(scope="module")
def pdf_with_a_picture():
    return a_pdf_with_a_picture()


def test_a_picture_in_a_pdf_stands_between_the_texts_around_it(pdf_with_a_picture):
    blocks = load_document(pdf_with_a_picture, "a.pdf")
    assert [b.kind for b in blocks] == [Kind.PARAGRAPH, Kind.PICTURE, Kind.PARAGRAPH]      # the speck is not a picture
    assert blocks[0].text == "Text above the picture" and blocks[2].text == "Text below the picture"
    p = blocks[1].picture
    assert p.name == "picture-1.png" and p.data.startswith(b"\x89PNG") and p.width == pytest.approx(70.56, abs=0.1)
    assert Image.open(io.BytesIO(p.data)).size == (400, 300)


def test_a_pdf_becomes_a_text_with_its_pictures_kept(studio, pdf_with_a_picture):
    text, fmt = studio.file_text(pdf_with_a_picture, "a.pdf")
    lines = [ln for ln in text.splitlines() if ln.strip()]
    assert fmt == "markdown" and lines[0] == "Text above the picture" and lines[2] == "Text below the picture"
    name = picture_line(lines[1])[1].name
    assert picture_line(lines[1])[1].width == pytest.approx(70.6, abs=0.1) and studio.pictures.get(name)
    assert studio.note_text(text).left_out == {}
    without, _ = studio.file_text(pdf_with_a_picture, "a.pdf", pictures=False)
    assert "![" not in without and "Text below the picture" in without and stored(studio) == [name]


def test_a_note_of_a_pdf_draws_the_text_the_picture_and_the_text(studio, pdf_with_a_picture):
    note = studio.note_file(pdf_with_a_picture, "a.pdf", sheet="notebook", style={"jitter": 0})
    assert len(note.sheets) == 1 and not note.left_out
    strokes = note.sheets[0]
    drawn = [s for s in strokes if len(s) > 60]
    assert drawn
    top, bottom = box(drawn)[1], box(drawn)[3]
    above = [s for s in strokes if s not in drawn and max(y for _, y in s) < top]
    below = [s for s in strokes if s not in drawn and min(y for _, y in s) > bottom]
    assert len(above) > 10 and len(below) > 10
    flat = studio.note_file(pdf_with_a_picture, "a.pdf", sheet="notebook", style={"jitter": 0}, draw_pictures=False)
    assert len(flat.sheets[0]) == len(above) + len(below) and not flat.left_out


def test_pictures_can_be_left_out_of_a_note_of_a_file(studio):
    name = studio.add_picture(image(), "p.png")
    text = f"# Тема\n\nтекст\n\n![]({name}){{width=60}}\n\n![](нет.png)\n\nещё".encode()
    kept = studio.note_file(text, "a.md", pictures=studio.pictures.get)
    dropped = studio.note_file(text, "a.md", pictures=studio.pictures.get, draw_pictures=False)
    assert kept.left_out == {"file": 1} and dropped.left_out == {}
    assert len(ink(kept)) > len(ink(dropped)) and box(ink(kept))[3] > box(ink(dropped))[3] - 40
    assert not [s for s in dropped.sheets[0] if len(s) > 60 and box([s])[2] - box([s])[0] > 40]
    assert [b.kind for b in with_pictures(parse_markdown(text.decode()), False)].count(Kind.PICTURE) == 0
    assert [b.kind for b in with_pictures(parse_markdown(text.decode()), True)].count(Kind.PICTURE) == 2


def test_a_file_asks_its_pictures_from_the_function_it_is_given(studio):
    name = studio.add_picture(image(), "p.png")
    seen = []
    note = studio.note_file(f"![]({name}){{width=50}}\n\n![](../x.png)".encode(), "a.md", pictures=lambda n: seen.append(n) or (
        studio.pictures.get(n) if n == name else None))
    assert seen == [name, "../x.png"] and note.left_out == {"file": 1}


# ---- the command line ----------------------------------------------------------------------------------------- #
def test_the_command_line_finds_pictures_only_beside_the_text(tmp_path):
    folder = tmp_path / "notes"
    (folder / "sub").mkdir(parents=True)
    (folder / "a.md").write_text("x")
    (folder / "pic.png").write_bytes(b"inside")
    (folder / "sub" / "deep.png").write_bytes(b"deeper")
    (tmp_path / "secret.png").write_bytes(b"outside")
    find = cli._beside(folder / "a.md")
    assert find("pic.png") == b"inside" and find("sub/deep.png") == b"deeper" and find("./pic.png") == b"inside"
    assert find("sub/../pic.png") == b"inside"
    for name in ("../secret.png", "sub/../../secret.png", str(tmp_path / "secret.png"), "..\\secret.png", "sub", "", ".", "nothing.png"):
        assert find(name) is None, name


def test_the_command_line_does_not_follow_a_link_out_of_the_folder(tmp_path):
    folder = tmp_path / "notes"
    folder.mkdir()
    (tmp_path / "secret.png").write_bytes(b"outside")
    try:
        (folder / "link.png").symlink_to(tmp_path / "secret.png")
    except (OSError, NotImplementedError):
        pytest.skip("no symbolic links here")
    assert cli._beside(folder / "a.md")("link.png") is None


def test_a_note_from_the_command_line_draws_the_pictures_beside_it_and_counts_the_others(tmp_path, monkeypatch, capsys):
    (tmp_path / "notes").mkdir()
    (tmp_path / "notes" / "pic.png").write_bytes(image(200, 150))
    (tmp_path / "secret.png").write_bytes(image(200, 150))
    src = tmp_path / "notes" / "a.md"
    src.write_text("до\n\n![](pic.png){width=50}\n\n![](../secret.png)\n\nпосле", "utf-8")
    monkeypatch.setattr(Studio, "connect", lambda *a, **k: pytest.fail("a dry run touched the port"))
    assert cli.main(["write", str(src), "--dry-run", "--out", str(tmp_path / "o")]) == 0
    err = capsys.readouterr().err
    assert "not drawn: 1 file" in err
    assert (tmp_path / "o" / "a-1.gcode").read_text().startswith("G21")


# ---- over http ------------------------------------------------------------------------------------------------ #
def test_a_picture_is_sent_and_then_mentioned_in_a_note(http):
    status, got = http("POST", "/api/pictures", **multipart("Мой рисунок.png", image(), {}))
    assert status == 200 and got == {"name": "Мой-рисунок.png"}
    assert http("POST", "/api/pictures", **multipart("Мой рисунок.png", image(), {}))[1] == got        # the same one
    status, note = http("POST", "/api/note", {"text": f"до\n\n![подпись]({got['name']}){{width=60}}\n\nпосле"})
    assert status == 200 and note["left_out"] == {} and len(note["sheets"]) == 1
    status, alone = http("POST", "/api/note", {"text": f"![]({got['name']}){{width=60}}"})
    x0, y0, x1, y1 = box([[(s[i], s[i + 1]) for i in range(0, len(s), 2)] for s in alone["sheets"][0]])
    assert status == 200 and x1 - x0 == pytest.approx(60, abs=1.0) and len(note["sheets"][0]) > len(alone["sheets"][0])
    status, note = http("POST", "/api/note", {"text": "![](нет.png)"})
    assert status == 200 and note["left_out"] == {"file": 1}


def test_http_refuses_what_is_not_a_picture(http):
    for name, data in (("a.txt", b"text"), ("a.png", b"not a picture"), ("a.heic", b"xxxx")):
        status, err = http("POST", "/api/pictures", **multipart(name, data, {}))
        assert status == 400 and err["error"], name
    assert http("POST", "/api/pictures", **multipart("a.txt", b"text", {}))[1]["code"] == "not_a_picture"
    assert http("POST", "/api/pictures", **multipart("a.png", b"not a picture", {}))[1]["code"] == "photo_unreadable"


def test_http_files_may_leave_their_pictures_out(http):
    status, got = http("POST", "/api/pictures", **multipart("p.png", image(200, 150), {}))
    text = f"текст\n\n![]({got['name']}){{width=60}}".encode()
    status, kept = http("POST", "/api/note/file", **multipart("a.md", text, {}))
    status, dropped = http("POST", "/api/note/file", **multipart("a.md", text, {"pictures": False}))
    assert status == 200 and len(kept["sheets"][0]) > len(dropped["sheets"][0])
    status, as_text = http("POST", "/api/file/text", **multipart("a.csv", "а;б\n1;2".encode(), {}))
    assert status == 200 and "![" not in as_text["text"]


# ---- the text on a picture ------------------------------------------------------------------------------------- #
def test_http_the_text_on_a_picture_is_read_and_may_stand_in_its_place(http, monkeypatch):
    seen = []
    monkeypatch.setattr("vecscribe.studio.read_photo", lambda data, rotate: seen.append(rotate) or "# не тема\nдва *слова*")
    name = http("POST", "/api/pictures", **multipart("стр.png", image(), {}))[1]["name"]
    status, got = http("POST", "/api/pictures/text", {"name": name, "rotate": 90})
    assert status == 200 and seen == [90]
    blocks = parse_markdown(got["text"])
    assert all(b.kind in (Kind.PARAGRAPH, Kind.BLANK) for b in blocks)          # what was read is no markup
    assert "не тема" in got["text"] and "".join(b.text for b in blocks).endswith("два *слова*")
    status, err = http("POST", "/api/pictures/text", {"name": "нет.png"})
    assert status == 400 and err["code"] == "no_picture"
    assert http("POST", "/api/pictures/text", {"name": name, "rotate": 45})[0] == 400
