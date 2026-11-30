"""Text from photos: putting lines together, and reading for real where the system can."""

import io
import sys

import pytest
from PIL import Image, ImageDraw, ImageFont

from vecscribe.document import DocumentError, scan
from vecscribe.document.scan import Line, paragraphs, read_photo

H = 20


def page(*rows, skew=0.0):
    """rows: (top, left, right, text); skew moves a row sideways by its depth, as a slanted photo does."""
    return [Line(text, left + skew * top, top, right + skew * top, top + H) for top, left, right, text in rows]


BODY = [(0, 140, 900, "Цель работы в том, чтобы измерить сопро-"), (30, 100, 900, "тивление проводника и сравнить его с"),
        (60, 100, 500, "табличным значением."), (90, 140, 900, "По наклону графика нашли сопротивление и"),
        (120, 100, 700, "сделали вывод.")]


@pytest.mark.parametrize("skew", [0.0, 0.08, -0.15])
def test_lines_become_paragraphs(skew):
    assert paragraphs(page(*BODY, skew=skew)) == [
        "Цель работы в том, чтобы измерить сопротивление проводника и сравнить его с табличным значением.",
        "По наклону графика нашли сопротивление и сделали вывод."]


@pytest.mark.parametrize("skew", [0.0, 0.08])
def test_alignment_is_kept(skew):
    rows = [(0, 600, 900, "Заведующему кафедрой"), (30, 640, 900, "П. П. Петрову"), (120, 430, 570, "ОТЧЁТ")]
    rows += [(top + 180, left, right, text) for top, left, right, text in BODY]
    assert paragraphs(page(*rows, skew=skew))[:6] == [
        "-> Заведующему кафедрой ->", "-> П. П. Петрову ->", "", "-> ОТЧЁТ <-", "",
        "Цель работы в том, чтобы измерить сопротивление проводника и сравнить его с табличным значением."]


def test_pieces_of_a_line_are_joined_in_order():
    rows = BODY + [(243, 500, 700, "подпись"), (240, 100, 200, "Дата")]
    assert paragraphs(page(*rows))[-1] == "Дата подпись"


def test_lists():
    rows = [(0, 100, 900, "Оборудование, которое понадобится для опыта:"), (30, 100, 500, "• вольтметр"), (60, 100, 480, "• амперметр"),
            (90, 100, 420, "1. собрать цепь")]
    assert paragraphs(page(*rows))[1:] == ["- вольтметр", "- амперметр", "1. собрать цепь"]


def test_a_single_line():
    assert paragraphs([Line("Привет", 10, 10, 90, 30)]) == ["Привет"]


def test_tesseract_output():
    head = "level page_num block_num par_num line_num word_num left top width height conf text".replace(" ", "\t")
    rows = [head, "1\t1\t0\t0\t0\t0\t0\t0\t100\t100\t-1\t", "5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t96\tДва",
            "5\t1\t1\t1\t1\t2\t50\t20\t40\t12\t91\tслова", "5\t1\t1\t1\t2\t1\t10\t50\t30\t12\t90\t "]
    assert scan._tesseract_lines("\n".join(rows)) == [Line("Два слова", 10, 20, 90, 32)]


def printed(*lines):
    image = Image.new("RGB", (1200, 120 + 70 * len(lines)), (240, 240, 236))
    for n, text in enumerate(lines):
        ImageDraw.Draw(image).text((80, 60 + 70 * n), text, (25, 25, 30), ImageFont.load_default(44))
    out = io.BytesIO()
    image.save(out, "PNG")
    return out.getvalue()


@pytest.mark.skipif(sys.platform != "darwin", reason="Vision is part of macOS")
def test_macos_reads_a_photo():
    text = read_photo(printed("The current is proportional to the voltage", "and does not depend on the weather."))
    assert text == "The current is proportional to the voltage and does not depend on the weather."


@pytest.mark.skipif(sys.platform != "win32" or sys.version_info < (3, 11), reason="Windows OCR")
def test_windows_reads_a_photo():
    try:
        text = read_photo(printed("The current is proportional to the voltage"))
    except DocumentError as e:
        if "has no text recognition" in str(e):
            pytest.skip(str(e))
        raise
    assert text == "The current is proportional to the voltage"


def test_a_photo_without_text(monkeypatch):
    monkeypatch.setattr(scan, "_recognise", lambda image: [Line("  ", 0, 0, 1, 1)])
    with pytest.raises(DocumentError, match="no text"):
        read_photo(printed("x"))


def test_rotation_and_size_before_reading(monkeypatch):
    seen = []
    monkeypatch.setattr(scan, "_recognise", lambda image: seen.append(image.size) or [Line("a", 0, 0, 9, 9)])
    read_photo(printed("x"), 90)                    # 1200 x 190, standing
    assert seen[0][0] < seen[0][1] and max(seen[0]) == scan.MIN_SIDE
    with pytest.raises(DocumentError):
        read_photo(b"no photo")


def test_linux_tells_what_to_install(monkeypatch):
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.setattr(scan.shutil, "which", lambda name: None)
    with pytest.raises(DocumentError, match="tesseract-ocr-rus"):
        read_photo(printed("x"))
