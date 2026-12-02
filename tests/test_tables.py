"""Tables: the text form, spreadsheets, Word and PDF, the layout, and the editor of the page."""

import io
import json
import random
import zipfile

import pytest

from test_web import node

from vecscribe.document import Align, DocumentError, Kind, file_as_text, load_document, to_markdown
from vecscribe.document.markdown import parse_markdown
from vecscribe.document.model import Cell, Span
from vecscribe.document.plain import parse_plain
from vecscribe.document.scan import Line, paragraphs
from vecscribe.document.spreadsheet import format_number
from vecscribe.document.tables import make_table
from vecscribe.fonts import FontLibrary
from vecscribe.layout.notebook import layout_note
from vecscribe.layout.sheets import HandStyle, make_sheet


def table(source, parse=parse_markdown):
    found = [b for b in parse(source) if b.kind is Kind.TABLE]
    assert len(found) == 1
    return found[0]


def texts(block):
    return [[c.text if c else None for c in row] for row in block.rows]


def spans(block):
    return {(r, c): (x.down, x.across) for r, row in enumerate(block.rows) for c, x in enumerate(row) if x and (x.down, x.across) != (1, 1)}


# ---- the text form ----------------------------------------------------------------------------- #
FULL = ("<!-- table: 20 * 35 noheader -->\n| a | b | c |\n|---|:-:|--:|\n| one<br>two | << | x\\|y |\n| ^^ | << | 5 |")


@pytest.mark.parametrize("parse", [parse_markdown, parse_plain])
def test_everything_a_table_can_say(parse):
    b = table(FULL, parse)
    assert texts(b) == [["a", "b", "c"], ["one\ntwo", None, "x|y"], [None, None, "5"]]
    assert spans(b) == {(1, 0): (2, 2)} and b.widths == [20, None, 35] and b.header == 0
    assert [c.align for c in b.rows[0]] == [Align.LEFT, Align.CENTER, Align.RIGHT]


def test_ordinary_markdown_tables_stay_as_they_were():
    b = table("text\n\n| a | **b** |\n|---|---|\n| 1 |\n\nmore")
    assert texts(b) == [["a", "b"], ["1", ""]] and b.header == 1 and b.rows[0][1].spans[0].underline
    assert not any(b.kind is Kind.TABLE for b in parse_markdown("a | b\nc | d\n\n```\n| a | b |\n|---|---|\n```"))


def test_merges_that_make_no_rectangle_are_ignored():
    b = table("| a | b | c |\n|---|---|---|\n| x | << | y |\n| ^^ | z | w |")
    assert spans(b) == {} and texts(b)[1:] == [["x", "", "y"], ["", "z", "w"]]


@pytest.mark.parametrize("grid", [
    [[Cell([Span("a")], across=9, down=9), Cell()], [Cell(), Cell()]],
    [[Cell([Span("a")], down=2), Cell([Span("b")], across=2), None], [Cell([Span("c")], across=3), Cell(), Cell()]],
    [[None, None], [Cell([Span("x")])]]])
def test_impossible_merges_are_clipped(grid):
    b = make_table(grid)
    covered = [(r + i, c + j) for r, row in enumerate(b.rows) for c, x in enumerate(row) if x
               for i in range(x.down) for j in range(x.across)]
    assert sorted(covered) == [(r, c) for r in range(len(b.rows)) for c in range(len(b.rows[0]))]


def test_text_and_back():
    source = ("# Тема\n\nАбзац с **жирным** и *курсивом*, 2\\*3 и a\\_b.\n\n-> По центру <-\n\n-> Справа ->\n\n- раз\n   1. два\n- [x] три\n\n"
              "> цитата\n\n```\nкод  тут\n```\n\n---\n\n&nbsp;\n\n\\newpage\n\n1\\. не список\n\n" + FULL + "\n")
    blocks = parse_markdown(source)
    again = parse_markdown(to_markdown(blocks))

    def plain(bs):
        return [(b.kind, b.text, b.align, b.level, b.marker, b.checked, texts(b), spans(b), b.widths, b.header,
                 [(ch, s.underline, s.wavy) for s in b.spans for ch in s.text if ch != " "]) for b in bs if b.kind is not Kind.BLANK]
    assert plain(again) == plain(blocks) and any(b.kind is Kind.BLANK for b in again)


def test_any_text_survives_editing():
    rnd = random.Random(3)
    for _ in range(400):
        text = "".join(rnd.choice("ab *_~`$[]()#-+.>|\\1") for _ in range(rnd.randint(1, 14))).strip()
        b = make_table([[Cell([Span(text)] if text else []), Cell([Span("k")])], [Cell(), Cell()]], 1)
        back = table(to_markdown([b]))
        assert back.rows[0][0].text == " ".join(text.split()) or back.rows[0][0].text == text, text


# ---- spreadsheets ---------------------------------------------------------------------------------- #
def xlsx(rows, extra="", styles="", shared=(), book="", files=()):
    s = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    r = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("xl/workbook.xml", f'<workbook xmlns="{s}" xmlns:r="{r}"><sheets><sheet name="Лист" r:id="i1"/>{book}</sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   '<Relationship Id="i1" Target="worksheets/sheet1.xml"/><Relationship Id="i2" Target="/xl/worksheets/sheet2.xml"/></Relationships>')
        z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="{s}"><sheetData>{rows}</sheetData>{extra}</worksheet>')
        z.writestr("xl/sharedStrings.xml", f'<sst xmlns="{s}">' + "".join(f"<si>{t}</si>" for t in shared) + "</sst>")
        if styles:
            z.writestr("xl/styles.xml", f'<styleSheet xmlns="{s}">{styles}</styleSheet>')
        for name, data in files:
            z.writestr(name, data.replace("<worksheet", f'<worksheet xmlns="{s}"'))
    return buf.getvalue()


def test_xlsx():
    rows = ('<row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="inlineStr"><is><t>Кол-во</t></is></c><c r="D2" t="s"><v>1</v></c></row>'
            '<row r="3"><c r="B3" t="str"><v>Болт</v></c><c r="C3"><v>12</v></c><c r="D3" s="1"><v>1234.5</v></c></row>'
            '<row r="4" hidden="1"><c r="B4" t="str"><v>скрыто</v></c></row>'
            '<row r="5"><c r="B5" t="b"><v>1</v></c><c r="C5" t="e"><v>#DIV/0!</v></c><c r="D5" s="2"><v>45000</v></c></row>'
            '<row r="6"><c r="B6" t="str"><v>Итого</v></c></row>')
    data = xlsx(rows, '<mergeCells><mergeCell ref="B6:D6"/></mergeCells>',
                '<numFmts><numFmt numFmtId="170" formatCode="#,##0.00\\ &quot;₽&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/>'
                '<xf numFmtId="14"><alignment horizontal="center"/></xf></cellXfs>',
                ["<t>Имя</t>", "<r><t>Це</t></r><r><t>на</t></r><rPh><t>x</t></rPh>"])
    b, = load_document(data, "a.xlsx")
    assert texts(b) == [["Имя", "Кол-во", "Цена"], ["Болт", "12", "1\u202f234,50\u00a0₽"], ["ИСТИНА", "#ДЕЛ/0!", "15.03.2023"], ["Итого", None, None]]
    assert spans(b) == {(3, 0): (1, 3)} and b.header == 1
    assert b.rows[1][1].align is Align.RIGHT and b.rows[1][0].align is Align.LEFT and b.rows[2][2].align is Align.CENTER


def test_several_sheets():
    second = '<worksheet><sheetData><row><c t="str"><v>второй</v></c></row></sheetData></worksheet>'
    data = xlsx('<row><c><v>1</v></c></row>', book='<sheet name="Два" r:id="i2"/><sheet name="тайный" state="hidden" r:id="i1"/>',
                files=[("xl/worksheets/sheet2.xml", second)])
    kinds = [(b.kind, b.text) for b in load_document(data, "a.xlsx") if b.kind is not Kind.BLANK]
    assert kinds == [(Kind.HEADING, "Лист"), (Kind.TABLE, ""), (Kind.HEADING, "Два"), (Kind.TABLE, "")]
    assert texts(load_document(data, "a.xlsx", [2])[0]) == [["второй"]]
    with pytest.raises(DocumentError, match="no sheet 3"):
        load_document(data, "a.xlsx", [3])


@pytest.mark.parametrize("value, fmt, shown", [
    ("1234.5", "General", "1234,5"), ("0.1", "General", "0,1"), ("3", "0.00", "3,00"), ("1234567.891", "#,##0", "1\u202f234\u202f568"),
    ("-5.5", "#,##0.00", "-5,50"), ("-5.5", "0.0;(0.0)", "(5,5)"), ("0", "0;-0;нет", "нет"), ("0.256", "0%", "26%"), ("0.256", "0.0%", "25,6%"),
    ("1.5", "0.0##", "1,5"), ("1.23456", "0.0##", "1,235"), ("5", '0" шт."', "5\u00a0шт."), ("7", "000", "007"), ("12", '[$₽-419]#,##0', "₽12"),
    ("45000", "dd.mm.yyyy", "15.03.2023"), ("45000.5", "dd/mm/yy h:mm", "15/03/23 12:00"), ("0.75", "h:mm:ss", "18:00:00"),
    ("1.5", "[h]:mm", "36:00"), ("45000", "d mmmm yyyy", "15 марта 2023"), ("45000", "mmm.yy", "мар.23"), ("0.0423611", "mm:ss", "01:00"),
    ("1e20", "General", "1e+20"), ("abc", "0.00", "abc"), ("-0.001", "0.00", "0,00"), ("2", "@", "2")])
def test_numbers_look_like_in_the_spreadsheet(value, fmt, shown):
    assert format_number(value, fmt) == shown


@pytest.mark.parametrize("value", ["NaN", "-NaN", "sNaN", "Infinity", "-inf", "1e999999", "1e400"])
@pytest.mark.parametrize("fmt", ["General", "0.00", "#,##0", "0%", "dd.mm.yyyy", "0;-0;нет"])
def test_what_is_no_number_stays_as_it_is(value, fmt):
    assert format_number(value, fmt) == value


@pytest.mark.parametrize("value, fmt, shown", [
    ("0.0000001", "0.0000000", "0,0000001"), ("1.0E-10", "0.0000000", "0,0000000"), ("1e-10", "0.00000000000", "0,00000000010"),
    ("0.00000012", "#,##0.0000000", "0,0000001"), ("-0.0000001", "0.0000000", "-0,0000001"), ("0.000000049", "0.0000000", "0,0000000"),
    ("1e-9", "0.0%", "0,0%"), ("0.000000001", "0.000000000%", "0,000000100%"), ("1E+2", "0.0", "100,0")])
def test_small_numbers_are_written_without_an_exponent(value, fmt, shown):
    assert format_number(value, fmt) == shown


def test_many_figures():
    assert format_number("1234567890123456789.1234567891", "0.0000000000") == "1234567890123456789,1234567891"
    assert format_number("99999999999999999999.5", "0." + "0" * 20).startswith("99999999999999999999,5")


def test_dates_of_old_macs():
    assert format_number("0", "dd.mm.yyyy", True) == "01.01.1904"


def test_ods():
    ns = ('xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
          'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"')
    body = ('<table:table table:name="Л"><table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>Шапка</text:p></table:table-cell>'
            '<table:covered-table-cell/></table:table-row><table:table-row><table:table-cell><text:p>a<text:s text:c="2"/>b</text:p><text:p>c</text:p></table:table-cell>'
            '<table:table-cell><text:p>1,50</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1000"/></table:table-row>'
            '<table:table-row table:number-rows-repeated="1048000"><table:table-cell/></table:table-row></table:table>')
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("content.xml", f"<office:document-content {ns}><office:body>{body}</office:body></office:document-content>")
    b, = load_document(buf.getvalue(), "a.ods")
    assert texts(b) == [["Шапка", None], ["a  b\nc", "1,50"]] and spans(b) == {(0, 0): (1, 2)}


@pytest.mark.parametrize("data, name", [
    ("имя;цена\nБолт;1,5\n\nГайка;2\n".encode("cp1251"), "a.csv"), ("имя,цена\nБолт,\"1,5\"\n,\nГайка,2".encode(), "a.csv"),
    ("имя\tцена\nБолт\t1,5\n\t\nГайка\t2".encode("utf-16"), "a.tsv")])
def test_csv(data, name):
    b, = load_document(data, name)
    assert [r for r in texts(b) if any(r)] == [["имя", "цена"], ["Болт", "1,5"], ["Гайка", "2"]] and b.header == 1


@pytest.mark.parametrize("data, name", [
    (b"", "a.xlsx"), (b"junk", "a.xlsx"), (b"junk", "a.ods"), (b"", "a.csv"), (b" ;; \n;;", "a.csv"), (xlsx(""), "a.xlsx"),
    (xlsx('<row><c t="s"><v>9</v></c></row>'), "a.xlsx"), (b"x", "a.xls"), (b"x", "a.doc")])
def test_broken_spreadsheets_are_refused(data, name):
    with pytest.raises(DocumentError) as e:
        load_document(data, name)
    assert e.value.code in ("sheet_unreadable", "sheet_empty", "file_old")


def test_a_huge_sheet_is_refused():
    with pytest.raises(DocumentError) as e:
        load_document(("\n".join(["1;2;3;4;5"] * 5000)).encode(), "a.csv")
    assert e.value.code == "sheet_large"


# ---- Word and PDF ----------------------------------------------------------------------------------- #
def docx(body):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
                   f"<w:body>{body}</w:body></w:document>")
    return buf.getvalue()


def tc(text, props="", jc=""):
    align = f'<w:pPr><w:jc w:val="{jc}"/></w:pPr>' if jc else ""
    paragraphs_ = "".join(f"<w:p>{align}<w:r><w:t>{t}</w:t></w:r></w:p>" for t in text.split("/"))
    return f"<w:tc><w:tcPr>{props}</w:tcPr>{paragraphs_}</w:tc>"


def test_word_tables():
    data = docx("<w:sdt><w:sdtContent><w:tbl>"
                f'<w:tr><w:trPr><w:tblHeader/></w:trPr>{tc("Имя", "<w:vMerge w:val=" + chr(34) + "restart" + chr(34) + "/>")}{tc("Оценки", "<w:gridSpan w:val=" + chr(34) + "2" + chr(34) + "/>", "center")}</w:tr>'
                f'<w:tr><w:trPr><w:tblHeader/></w:trPr>{tc("", "<w:vMerge/>")}{tc("1")}{tc("2")}</w:tr>'
                f'<w:tr>{tc("Иван/Петров")}{tc("5", jc="right")}</w:tr></w:tbl></w:sdtContent></w:sdt>')
    b, = load_document(data, "a.docx")
    assert texts(b) == [["Имя", "Оценки", None], [None, "1", "2"], ["Иван\nПетров", "5", ""]]
    assert spans(b) == {(0, 0): (2, 1), (0, 1): (1, 2)} and b.header == 2
    assert b.rows[0][1].align is Align.CENTER and b.rows[2][1].align is Align.RIGHT


def pdf_page(draw):
    from matplotlib import rcParams
    from matplotlib.figure import Figure
    rcParams["pdf.fonttype"] = 42
    f = Figure((8, 6))
    ax = f.add_axes([0, 0, 1, 1])
    ax.set_xlim(0, 8)
    ax.set_ylim(0, 6)
    ax.axis("off")
    draw(ax)
    out = io.BytesIO()
    f.savefig(out, format="pdf")
    return out.getvalue()


def ruled(ax):
    ax.text(1, 5.5, "Before the table there is a line of text.", fontsize=12)
    for y in (5, 4.5, 4, 3.5):
        ax.plot([1, 7], [y, y], "k", lw=0.7)
    for x in (1, 7):
        ax.plot([x, x], [5, 3.5], "k", lw=0.7)
    ax.plot([3, 3], [5, 3.5], "k", lw=0.7)
    ax.plot([5, 5], [4.5, 3.5], "k", lw=0.7)       # the second cell of the header is wide
    for x, y, s in ((1.1, 4.7, "Name"), (3.1, 4.7, "Both values"), (1.1, 4.2, "Alpha"), (3.1, 4.2, "10"), (5.1, 4.2, "20"), (1.1, 3.7, "Beta"), (5.1, 3.7, "40")):
        ax.text(x, y, s, fontsize=12)
    ax.text(1, 3, "After the table there is another line of text.", fontsize=12)


def test_pdf_tables():
    blocks = load_document(pdf_page(ruled), "a.pdf")
    assert [b.kind for b in blocks] == [Kind.PARAGRAPH, Kind.TABLE, Kind.PARAGRAPH]
    assert texts(blocks[1]) == [["Name", "Both values", None], ["Alpha", "10", "20"], ["Beta", "", "40"]] and spans(blocks[1]) == {(0, 1): (1, 2)}
    assert blocks[0].text.startswith("Before") and blocks[2].text.startswith("After")


def test_a_frame_around_a_page_is_no_table():
    def framed(ax):
        ax.plot([0.2, 7.8, 7.8, 0.2, 0.2], [0.2, 0.2, 5.8, 5.8, 0.2], "k", lw=1)
        ax.plot([0.2, 7.8], [0.8, 0.8], "k", lw=1)
        ax.text(1, 5, "Only text in a frame.", fontsize=12)
        ax.text(1, 0.4, "Foot", fontsize=12)
    assert Kind.TABLE not in [b.kind for b in load_document(pdf_page(framed), "a.pdf")]


def test_the_table_of_a_photo():
    def at(text, left, top):
        return Line(text, left, top, left + 14 * len(text), top + 20)
    lines = [Line("Результаты измерений приведены в таблице, которая идёт ниже", 100, 0, 900, 20),
             at("Опыт", 100, 60), at("Ток, А", 400, 60), at("Путь, м", 700, 60), at("1", 100, 100), at("0,5", 400, 100), at("2", 700, 101),
             at("2", 100, 140), at("0,7", 400, 141), at("3", 100, 180), at("0,9", 400, 180), at("6", 700, 180),
             Line("Отсюда видно, что ток растёт вместе с путём почти линейно", 100, 240, 900, 260)]
    out = paragraphs(lines)
    assert out[0].startswith("Результаты") and out[-1].startswith("Отсюда")
    assert texts(table("\n".join(out), parse_plain)) == [["Опыт", "Ток, А", "Путь, м"], ["1", "0,5", "2"], ["2", "0,7", ""], ["3", "0,9", "6"]]


# ---- layout -------------------------------------------------------------------------------------------- #
FONTS = FontLibrary().chain(None)


def lay(source, sheet="notebook", jitter=0.0, **sheet_values):
    spec = make_sheet(sheet, sheet_values)
    return spec, layout_note(parse_markdown(source), spec, FONTS, HandStyle(jitter=jitter))


def rules(page):
    """Ruled lines: (across or down, where, from, to)."""
    out = []
    for mark in page.marks:
        if len(mark) == 1 and len(mark[0]) == 2:
            (x0, y0), (x1, y1) = mark[0]
            if abs(y1 - y0) < 1e-6 and abs(x1 - x0) > 4:
                out.append(("h", round(y0, 3), round(min(x0, x1), 3), round(max(x0, x1), 3)))
            elif abs(x1 - x0) < 1e-6 and abs(y1 - y0) > 4:
                out.append(("v", round(x0, 3), round(min(y0, y1), 3), round(max(y0, y1), 3)))
    return out


def pipes(rows, options=""):
    lines = ["| " + " | ".join(r) + " |" for r in rows]
    return (f"<!-- table: {options} -->\n" if options else "") + "\n".join([lines[0], "|" + "---|" * len(rows[0]), *lines[1:]])


def test_every_line_is_drawn_once():
    _, r = lay(pipes([["а", "б", "в"], ["г", "д", "е"], ["ж", "з", "и"]]))
    lines = rules(r.pages[0])
    assert len(lines) == 8 and len(set(lines)) == 8           # 4 across, 4 down


def test_merged_cells_have_no_lines_inside():
    _, r = lay(FULL.replace("<br>two", ""))
    down = sorted((ln for ln in rules(r.pages[0]) if ln[0] == "v"), key=lambda ln: ln[1])
    across = [ln for ln in rules(r.pages[0]) if ln[0] == "h"]
    assert down[1][3] - down[1][2] < down[0][3] - down[0][2] and len(across) == 4
    assert sum(ln[3] - ln[2] for ln in across) < 4 * max(ln[3] - ln[2] for ln in across) - 10


def test_column_widths_are_kept():
    _, r = lay(pipes([["а", "б", "в"], ["г", "д", "е"]], "30 * 50"))
    xs = sorted(ln[1] for ln in rules(r.pages[0]) if ln[0] == "v")
    assert xs[1] - xs[0] == pytest.approx(30) and xs[3] - xs[2] == pytest.approx(50)


def test_wider_columns_than_the_sheet_shrink():
    spec, r = lay(pipes([["а", "б"], ["г", "д"]], "300 100"))
    xs = sorted(ln[1] for ln in rules(r.pages[0]) if ln[0] == "v")
    assert xs[-1] <= spec.width and (xs[1] - xs[0]) / (xs[2] - xs[1]) == pytest.approx(3, rel=0.05)


def test_alignment_in_columns():
    _, r = lay("| а |\n|:-:|\n| ш |\n".replace("| а |", "| aaaaaaaaaaaaaaaaaa | b |").replace("|:-:|", "|:-:|--:|").replace("| ш |", "| ш | ш |"))
    xs = sorted(ln[1] for ln in rules(r.pages[0]) if ln[0] == "v")
    y = sorted(ln[1] for ln in rules(r.pages[0]) if ln[0] == "h")[1]
    letters = [[p[0] for s in m for p in s] for m in r.pages[0].marks if len(m) > 1 or len(m[0]) > 2]
    second = [(min(x), max(x)) for m, x in ((m, [p[0] for s in m for p in s]) for m in r.pages[0].marks if len(m) > 1 or len(m[0]) > 2)
              if min(p[1] for s in m for p in s) > y]
    assert letters and abs(sum(second[0]) / 2 - (xs[0] + xs[1]) / 2) < 1.5 and xs[2] - second[1][1] < 3.5


def test_long_tables_go_on_with_their_header():
    rows = [["Номер", "Слово"]] + [[str(i), "слово"] for i in range(40)]
    spec, r = lay(pipes(rows))
    first = [len([m for m in p.marks if len(m) > 1 or len(m[0]) > 2]) for p in r.pages]
    assert len(r.pages) >= 2 and all(first)
    for p in r.pages:
        assert all(0 <= x <= spec.width and 0 <= y <= spec.height - spec.bottom + 1e-6 for s in (m[0] for m in p.marks if len(m) == 1 and len(m[0]) == 2) for x, y in s)

    def top_row(page):
        ys = sorted({ln[1] for ln in rules(page) if ln[0] == "h"})
        return len([m for m in page.marks if (len(m) > 1 or len(m[0]) > 2) and ys[0] < sum(p[1] for p in m[0]) / len(m[0]) < ys[1]])
    assert top_row(r.pages[0]) == top_row(r.pages[1]) == 10
    _, r = lay(pipes(rows, "noheader"))
    assert top_row(r.pages[1]) < 10


def test_a_row_higher_than_a_sheet_is_continued():
    words = "слово " * 260
    spec, r = lay(pipes([["а", "б"], [words, "в"]], "noheader"))
    assert len(r.pages) >= 2
    letters = sum(len(p.marks) for p in r.pages)
    assert letters > 260 * 5
    for p in r.pages:
        assert max(y for m in p.marks for s in m for _, y in s) <= spec.height - spec.bottom + 3


def test_merged_rows_stay_together_and_too_tall_ones_do_not():
    rows = [["а", "б"]] + [["в", str(i)] for i in range(11)] + [["г", "1"], ["^^", "2"], ["^^", "3"], ["^^", "4"]]
    _, r = lay(pipes(rows, "noheader"))
    assert len(r.pages) == 1 or any(ln[0] == "h" for ln in rules(r.pages[1]))
    tall = [["г", "0"]] + [["^^", str(i)] for i in range(60)]
    _, r = lay(pipes(tall, "noheader"))
    assert len(r.pages) >= 3


def test_wide_tables_get_smaller_letters_before_words_break():
    names = ["Наименование", "Количество", "Производитель", "Ответственный", "Примечание"]
    _, big = lay(pipes([names[:2], ["а", "б"]]))
    spec, small = lay(pipes([names, list("абвгд")]))

    def size(result):
        return max(max(p[1] for s in m for p in s) - min(p[1] for s in m for p in s) for m in result.pages[0].marks if len(m) > 1 or len(m[0]) > 2)
    assert size(small) < 0.9 * size(big)
    xs = [ln[1] for ln in rules(small.pages[0]) if ln[0] == "v"]
    assert max(xs) <= spec.width - spec.margins(0)[1] + 1e-6


@pytest.mark.parametrize("sheet", ["notebook", "a4", "ruled", "spiral-a5"])
@pytest.mark.parametrize("from_zero", [True, False])
def test_no_table_leaves_the_sheet(sheet, from_zero):
    rnd = random.Random(7)
    for _ in range(12):
        n, m = rnd.randint(1, 7), rnd.randint(1, 30)
        rows = [[rnd.choice(["", "слово", "долгое слово тут", "12,5", "^^", "<<", "а<br>б"]) for _ in range(n)] for _ in range(m)]
        rows[0] = [c if c not in ("^^", "<<") else "ш" for c in rows[0]]
        options = " ".join(rnd.choice(["*", "20", "45"]) for _ in range(n)) if rnd.random() < 0.5 else ""
        spec, r = lay("до\n\n" + pipes(rows, options) + "\n\nпосле", sheet, from_zero=from_zero)
        for p in r.pages:
            for mark in p.marks:
                for s in mark:
                    for x, y in s:
                        assert -1e-6 <= x <= spec.width + 1e-6 and -1e-6 <= y <= spec.height + 1e-6


def test_numbers_are_not_broken():
    spec, r = lay(pipes([["а", "б"], ["слово " * 12, "45\u202f000,00\u00a0₽"]]))
    letters = [m for m in r.pages[0].marks if len(m) > 1 or len(m[0]) > 2]
    xs = sorted(ln[1] for ln in rules(r.pages[0]) if ln[0] == "v")
    last = [sum(p[1] for s in m for p in s) / sum(len(s) for s in m) for m in letters if min(p[0] for s in m for p in s) > xs[1]][1:]
    assert len(last) >= 9 and max(last) - min(last) < spec.line_step / 2


def test_a_formula_wider_than_its_column_does_not_stop_the_note():
    """0.3.12 fell over the empty rest of the formula when a word followed it in its cell."""
    long = "электромагнитный" * 3
    spec = make_sheet("a5", {})
    r = layout_note(parse_markdown(pipes([[r"$\frac{abcdefgh}{x}$ слово", long, long]])), spec, FONTS, HandStyle(x_height=3.0))
    (word,) = [w for w in r.words if w.text == "слово"]
    (table,) = r.elements
    assert table.x < word.x < table.x + table.columns[0] and table.y < word.y < table.y + table.height
    bars = [m for m in r.pages[0].marks if len(m) == 1 and len(m[0]) == 2 and m[0][0][1] == m[0][1][1] and table.x < m[0][0][0] < word.x + 5]
    assert len(bars) == 1 and bars[0][0][0][1] < word.y, "the fraction is drawn above the word"


# ---- the editor of the page ------------------------------------------------------------------------------- #
def js(code):
    return node(code)


def test_the_page_reads_and_writes_tables_like_the_server():
    rnd = random.Random(11)
    sources = [FULL]
    for _ in range(40):
        n, m = rnd.randint(1, 5), rnd.randint(1, 5)
        rows = [[rnd.choice(["a", "b c", "x\\|y", "1", "", "<<", "^^", "q<br>w"]) for _ in range(n)] for _ in range(m)]
        sources.append(pipes(rows, rnd.choice(["", "noheader", " ".join(["20"] * n)])))
    read = js(f"const all = {json.dumps(sources)}; console.log(JSON.stringify(all.map((s) => {{ const m = tablesOf(s)[0].model; return [m, tablesOf(writeTable(m).join('\\n'))[0].model]; }})))")
    for source, (first, again) in zip(sources, read):
        b = table(source, parse_plain)
        assert again == first, source
        assert [[c["text"] if c else None for c in row] for row in first["rows"]] == [[c and c.text for c in row] for row in b.rows], source
        assert {(r, c): (x["down"], x["across"]) for r, row in enumerate(first["rows"]) for c, x in enumerate(row) if x and (x["down"], x["across"]) != (1, 1)} == spans(b)
        assert first["widths"] == b.widths and first["header"] == bool(b.header)


def test_columns_and_rows_are_edited():
    m = js("""
      const start = tablesOf("| a | b | c |\\n|---|:-:|--:|\\n| d | << | f |\\n| g | h | i |")[0].model;
      const show = (x) => writeTable(x).join("\\n");
      console.log(JSON.stringify([insertColumn(start, 1), insertColumn(start, 0), deleteColumn(start, 0), deleteColumn(start, 2), insertRow(start, 2), deleteRow(start, 1),
        moveColumn(deleteRow(start, 1), 0, 1), moveRow(start, 1, 2), mergeArea(start, { r0: 1, c0: 1, r1: 2, c1: 1 }), splitArea(start, { r0: 1, c0: 0, r1: 1, c1: 0 }),
        mergeArea(start, { r0: 0, c0: 2, r1: 2, c1: 2 }), fillCells(start, 2, 2, [["1", "2"], ["3", "4"]])].map(show)));""")
    assert m == [
        "| a |   | b | c |\n| --- | --- | :-: | --: |\n| d | << | << | f |\n| g |   | h | i |",
        "|   | a | b | c |\n| --- | --- | :-: | --: |\n|   | d | << | f |\n|   | g | h | i |",
        "| b | c |\n| :-: | --: |\n| d | f |\n| h | i |",
        "| a | b |\n| --- | :-: |\n| d | << |\n| g | h |",
        "| a | b | c |\n| --- | :-: | --: |\n| d | << | f |\n|   |   |   |\n| g | h | i |",
        "| a | b | c |\n| --- | :-: | --: |\n| g | h | i |",
        "| b | a | c |\n| :-: | --- | --: |\n| h | g | i |",
        "| a | b | c |\n| --- | :-: | --: |\n| g | h | i |\n| d | << | f |",
        "| a | b | c |\n| --- | :-: | --: |\n| d<br>g<br>h | << | f |\n| ^^ | << | i |",
        "| a | b | c |\n| --- | :-: | --: |\n| d |   | f |\n| g | h | i |",
        "| a | b | c<br>f<br>i |\n| --- | :-: | --: |\n| d | << | ^^ |\n| g | h | ^^ |",
        "| a | b | c |   |\n| --- | :-: | --: | --- |\n| d | << | f |   |\n| g | h | 1 | 2 |\n|   |   | 3 | 4 |"]


def test_editing_never_breaks_a_table():
    ok = js("""
      let seed = 5; const rnd = (n) => { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % n; };
      let bad = 0, m = newTable(3, 3);
      for (let i = 0; i < 1500; i++) {
        const h = m.rows.length, w = columns(m), r = rnd(h), c = rnd(w), r1 = Math.min(h - 1, r + rnd(3)), c1 = Math.min(w - 1, c + rnd(3));
        const ops = [() => insertColumn(m, rnd(w + 1)), () => deleteColumn(m, c), () => insertRow(m, rnd(h + 1)), () => deleteRow(m, r),
          () => mergeArea(m, { r0: r, c0: c, r1, c1 }), () => splitArea(m, { r0: r, c0: c, r1, c1 }), () => moveColumn(m, c, c + 1), () => moveRow(m, r, r - 1)];
        try { m = ops[rnd(ops.length)](); } catch (e) { if (e.message !== t("tableSplitFirst")) throw e; }
        const own = ownersOf(m), seen = m.rows.map((row) => row.map(() => 0));
        m.rows.forEach((row, a) => row.forEach((x, b) => { if (x) for (let i = 0; i < x.down; i++) for (let j = 0; j < x.across; j++) seen[a + i][b + j] += 1; }));
        if (seen.flat().some((n) => n !== 1) || m.aligns.length !== columns(m) || m.widths.length !== columns(m) || own.flat().some((o) => !o)) bad += 1;
        if (JSON.stringify(tablesOf(writeTable(m).join("\\n"))[0].model.rows) !== JSON.stringify(m.rows)) bad += 1;
        if (m.rows.length > 8) m = deleteRow(m, 0); if (columns(m) > 8) m = deleteColumn(m, 0);
      }
      console.log(JSON.stringify(bad));""")
    assert ok == 0


@pytest.mark.parametrize("pasted, tables", [
    ("a\tb\n1\t2\n", [["a", "b"], ["1", "2"]]), ("Имя\tЦена\r\nБолт\t1,5\r\nГайка\t2", [["Имя", "Цена"], ["Болт", "1,5"], ["Гайка", "2"]]),
    ('"две\nстроки"\tx\ny\t"он сказал ""да"""', [["две\nстроки", "x"], ["y", 'он сказал "да"']]), ("a\tb\tc", [["a", "b", "c"]]),
    ("Текст до\na\tb\n1\t2\nпосле", [["a", "b"], ["1", "2"]]), ("\tx\n1\t2", [["", "x"], ["1", "2"]])])
def test_pasting_from_a_spreadsheet(pasted, tables):
    got = js(f"console.log(JSON.stringify(pastedText({json.dumps(pasted)})))")
    assert got["tables"] == 1 and texts(table(got["text"], parse_plain)) == tables
    if "до" in pasted:
        assert got["text"].startswith("Текст до\n\n<!-- table: noheader -->\n|") and got["text"].endswith("|\n\nпосле")


@pytest.mark.parametrize("pasted", ["просто текст", "1.\tпервый\n2.\tвторой", "•\tраз\n•\tдва", "\tотступ\n\tещё", "один\tтаб"[:4]])
def test_lists_are_no_tables(pasted):
    assert js(f"console.log(JSON.stringify(pastedText({json.dumps(pasted)})))") is None


# ---- application ----------------------------------------------------------------------------------------------- #
def test_a_file_becomes_a_text_that_gives_the_same_note():
    data = docx(f'<w:p><w:r><w:t>До 2*3*4</w:t></w:r></w:p><w:tbl><w:tr>{tc("a|b")}{tc("в/г")}</w:tr></w:tbl>')
    text, fmt = file_as_text(data, "a.docx")
    assert fmt == "markdown" and texts(table(text)) == [["a|b", "в\nг"]] and parse_markdown(text)[0].text == "До 2*3*4"
    assert file_as_text("a\r\nb".encode(), "a.txt") == ("a\nb", "plain") and file_as_text(b"# x", "a.md")[1] == "markdown"
