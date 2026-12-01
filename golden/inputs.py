"""Makes the input files of the cases.  Only ever run to add one: the files are the reference, not this script.

    python golden/inputs.py FONTS        FONTS: the "ofl" folder of https://github.com/google/fonts

A file that is there already is left as it is.
"""

from __future__ import annotations

import io
import math
import sys
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

import ezdxf
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent / "inputs"


def put(name, make):
    path = OUT / name
    if not path.exists():
        data = make()
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data.encode() if isinstance(data, str) else data)
        print(name, path.stat().st_size)


def zipped(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in files.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def encoded(image, fmt="PNG", **kw):
    out = io.BytesIO()
    image.save(out, fmt, **kw)
    return out.getvalue()


# ---- text ------------------------------------------------------------------------------------- #
LETTER = ("Дорогой дневник! Сегодня 1 сентября, и мы начали конспект по физике.\n"
          "Съешь ещё этих мягких французских булок, да выпей чаю.\n\n"
          "The quick brown fox jumps over the lazy dog — 0123456789.\n"
          "-> по середине <-\n-> справа ->\nЦена: 5$ за 10 шт., №7, 20 °C, «кавычки», “quotes”.\n")
MARKDOWN = """# Закон Ома

Ток **прямо пропорционален** напряжению и *обратно* — сопротивлению: $I = \\frac{U}{R}$.

## Опыт

1. Собрать цепь
2. Снять показания
   - вольтметр
   - амперметр
3) Записать

- [x] готово
- [ ] не готово

> Цитата, которая занимает больше одной строки и поэтому переносится на следующую.

| Опыт | U, В | I, А |
|------|-----:|-----:|
| 1 | 2,0 | 0,5 |
| 2 | 4,0 | 1,0 |

---

~~Зачёркнуто~~, `код`, [ссылка](https://example.org), ***всё сразу***.
"""

# ---- Word --------------------------------------------------------------------------------------- #
NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
      "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
      "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
      "pic": "http://schemas.openxmlformats.org/drawingml/2006/picture",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
      "wps": "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
      "mc": "http://schemas.openxmlformats.org/markup-compatibility/2006",
      "v": "urn:schemas-microsoft-com:vml", "o": "urn:schemas-microsoft-com:office:office"}
XMLNS = " ".join(f'xmlns:{k}="{v}"' for k, v in NS.items())
STYLES = (f'<w:styles {XMLNS}><w:style w:styleId="a5"><w:name w:val="caption"/></w:style><w:style w:styleId="T"><w:name w:val="Title"/></w:style>'
          + "".join(f'<w:style w:styleId="{n}"><w:name w:val="heading {n}"/></w:style>' for n in range(1, 5)) + "</w:styles>")
NUMBERING = (f'<w:numbering {XMLNS}>' + "".join(
    f'<w:abstractNum w:abstractNumId="{n}"><w:lvl w:ilvl="0"><w:numFmt w:val="{f}"/></w:lvl></w:abstractNum>' for n, f in ((0, "bullet"), (1, "decimal")))
    + "".join(f'<w:num w:numId="{n + 1}"><w:abstractNumId w:val="{n}"/></w:num>' for n in (0, 1)) + "</w:numbering>")


def word(body, pictures=()):
    rels = "".join(f"<Relationship Id='r{n}' Type='image' Target='media/{name}'/>" for n, (name, _) in enumerate(pictures, 1))
    return zipped({"word/document.xml": f"<w:document {XMLNS}><w:body>{body}</w:body></w:document>", "word/styles.xml": STYLES,
                   "word/numbering.xml": NUMBERING,
                   "word/_rels/document.xml.rels": f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>',
                   **{f"word/media/{name}": data for name, data in pictures}})


def t(text, props=""):
    return f'<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{escape(text)}</w:t></w:r>'


def p(inside, props=""):
    return f"<w:p><w:pPr>{props}</w:pPr>{inside}</w:p>"


def style(name):
    return f'<w:pStyle w:val="{name}"/>'


def listed(level, num):
    return f'<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="{num}"/></w:numPr>'


def jc(how):
    return f'<w:jc w:val="{how}"/>'


def run(text):
    return f'<m:r><m:t xml:space="preserve">{escape(text)}</m:t></m:r>'


def o(tag, **parts):
    props = "".join(f'<m:{k[1:]} m:val="{v}"/>' for k, v in parts.items() if k[0] == "_")
    out = f"<m:{tag}Pr>{props}</m:{tag}Pr>" if props else ""
    for k, v in parts.items():
        for one in () if k[0] == "_" else v if isinstance(v, list) else [v]:
            out += f"<m:{k}>{one if '<m:' in one else run(one) if one else ''}</m:{k}>"
    return f"<m:{tag}>{out}</m:{tag}>"


def math_(*inside):
    return "<m:oMath>" + "".join(x if "<" in x else run(x) for x in inside) + "</m:oMath>"


def display(*inside):
    return f"<m:oMathPara>{math_(*inside)}</m:oMathPara>"


def picture(rid, cx=1800000, cy=1350000):
    return (f'<w:r><w:drawing><wp:inline><wp:extent cx="{cx}" cy="{cy}"/><a:graphic><a:graphicData uri="x"><pic:pic><pic:blipFill>'
            f'<a:blip r:embed="{rid}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>')


def cell(text, props="", align=""):
    return f"<w:tc><w:tcPr>{props}</w:tcPr>" + "".join(p(t(x), jc(align) if align else "") for x in text.split("/")) + "</w:tc>"


def table(*rows, header=0):
    return "<w:tbl>" + "".join(f"<w:tr>{'<w:trPr><w:tblHeader/></w:trPr>' if n < header else ''}{''.join(r)}</w:tr>" for n, r in enumerate(rows)) + "</w:tbl>"


def word_text():
    return word(p(t("Конспект"), style("1")) + p(t("Введение"), style("2"))
                + p(t("Обычный текст с ") + t("жирным", "<w:b/>") + t(", ") + t("курсивом", "<w:i/>") + t(" и ") + t("зачёркнутым", "<w:strike/>")
                    + t(", x") + t("2", '<w:vertAlign w:val="superscript"/>') + t(" и H") + t("2", '<w:vertAlign w:val="subscript"/>') + t("O."))
                + p(t("первый"), listed(0, 2)) + p(t("второй"), listed(0, 2)) + p(t("вложенный"), listed(1, 1)) + p(t("третий"), listed(0, 2))
                + p(t("пункт"), listed(0, 1)) + p("") + p(t("по центру"), jc("center")) + p(t("справа"), jc("right"))
                + p(t("до разрыва") + '<w:r><w:br w:type="page"/></w:r>') + p(t("Мелкий заголовок"), style("3"))
                + p(t("Строка с ") + "<w:r><w:br/></w:r>" + t("переносом и") + "<w:r><w:tab/></w:r>" + t("табуляцией.")))


def word_formulas():
    matrix = "<m:m>" + "".join(f"<m:mr>{''.join(f'<m:e>{run(c)}</m:e>' for c in line)}</m:mr>" for line in ("ab", "cd")) + "</m:m>"
    return word(p(t("Дробь ") + math_(o("f", num="a+b", den="2")) + t(" в строке и степень ") + math_(o("sSup", e="x", sup="2")) + t("."))
                + p(display(o("rad", deg="3", e="x+1"), "=", o("rad", _degHide="1", deg="", e=o("f", num="1", den="y"))))
                + p(display(o("nary", _chr="∑", _limLoc="undOvr", sub="i=1", sup="n", e=o("sSubSup", e="x", sub="i", sup="2"))))
                + p(display(o("nary", sub="0", sup="1", e="xdx"), "=", o("f", num="1", den="2")))
                + p(display(o("d", e=matrix), "+", o("d", _begChr="|", _endChr="|", e=matrix)))
                + p(display(o("d", _begChr="{", _endChr="", e=o("eqArr", e=["x=1", "y=2"]))))
                + p(display(o("func", fName=o("limLow", e=run("lim"), lim="x→0"), e=o("f", num="sin x", den="x")), "=1"))
                + p(display(o("acc", _chr="⃗", e="a"), "+", o("bar", _pos="top", e="AB"), "+", o("groupChr", e="x+y"), "+", o("borderBox", e="z"))))


def word_tables():
    quote = chr(34)
    merge, span = f"<w:vMerge w:val={quote}restart{quote}/>", f"<w:gridSpan w:val={quote}2{quote}/>"
    return word(p(t("Перед таблицей.")) + table([cell("Имя", merge), cell("Оценки", span, "center")], [cell("", "<w:vMerge/>"), cell("1"), cell("2")],
                                                [cell("Иван/Петров"), cell("5", align="right"), cell("4", align="right")],
                                                [cell("Анна"), cell("3"), cell("5")], header=2) + p(t("После таблицы.")))


def word_pictures():
    return word(p(t("Снимок прибора:")) + p(picture("r1"), jc("center")) + p(t("Рисунок 1 — шкала"), style("a5")) + p(t("А вот тон:"))
                + p(picture("r2", 1200000, 1200000)), [("scale.png", encoded(lined((300, 225), 5))), ("tone.png", encoded(face((240, 240))))])


def word_boxes():
    inside = f"<wps:txbx><w:txbxContent>{p(t('в рамке'))}</w:txbxContent></wps:txbx>"
    shape = ('<w:drawing><wp:anchor><wp:extent cx="1800000" cy="900000"/><a:graphic><a:graphicData uri="x"><wps:wsp><wps:spPr/>'
             f"{inside}</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing>")
    return word(p(t("до ") + f'<w:r><mc:AlternateContent><mc:Choice Requires="wps">{shape}</mc:Choice></mc:AlternateContent></w:r>' + t("после"))
                + p(t("угол ") + '<w:r><w:sym w:font="Symbol" w:char="F061"/></w:r>' + t(" и ") + '<w:r><w:sym w:font="Symbol" w:char="F0B0"/></w:r>')
                + p("<w:ins>" + t("вставлено ") + "</w:ins><w:del><w:r><w:delText>удалено</w:delText></w:r></w:del>" + t("осталось")))


def word_rare_formulas():
    r = lambda text, *props: "<m:r><m:rPr>" + "".join(f'<m:{k} m:val="{v}"/>' if v else f"<m:{k}/>" for k, v in (x.split("=") for x in props)) + f"</m:rPr><m:t>{escape(text)}</m:t></m:r>"
    wide = "<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val='1'/><m:mcJc m:val='left'/></m:mcPr></m:mc><m:mc><m:mcPr><m:count m:val='1'/><m:mcJc m:val='right'/></m:mcPr></m:mc></m:mcs></m:mPr>"
    wide += "".join(f"<m:mr>{''.join(f'<m:e>{run(c)}</m:e>' for c in line)}</m:mr>" for line in (("aaa", "b"), ("c", "ddd"))) + "</m:m>"
    lines = [o("sPre", sub="2", sup="4", e="He"), o("limUpp", e="=", lim="def"), o("limUpp", e="→", lim="t"), o("limUpp", e=o("limLow", e="∑", lim="i"), lim="n"), o("f", num="a+1", den="b", _type="skw"),
             o("f", num="a", den="b", _type="lin"), o("f", num="n", den="k", _type="noBar"), o("func", fName=r("erf"), e="x"), o("func", fName=o("sSup", e=r("cos"), sup="2"), e="x"), o("d", _sepChr=";", e=["0", "1"]),
             o("d", e=["a", "b"]), o("d", _begChr="⌊", _endChr="⌋", e="x"), o("eqArr", e=["a&=b", "cc&=d"]), o("eqArr", e=["E=m#1"]), o("nary", _chr="∮", _subHide="on", _supHide="true", sub="1", sup="2", e="F"),
             o("acc", _chr="\u0307", e="x"), o("bar", e="x"), o("borderBox", _hideTop="1", _hideBot="1", _hideLeft="1", _hideRight="1", _strikeBLTR="1", e="x"), o("groupChr", _chr="⏞", _pos="top", _vertJc="bot", e="x"),
             o("groupChr", _chr="→", _vertJc="bot", e="t"), o("phant", _show="0", e="x") + run("+y"), r("если", "nor=") + r(" x", "nor="), r("N", "scr=double-struck"), r("𝑥+𝜶=ℎ"), r("a\u0304+b\u20d7"), r("a=\u0338b"), wide,
             "<m:unknown>" + run("x") + o("f", num="1", den="2") + "</m:unknown>", o("sSup", e="90", sup="∘"), r("2,5+f(1, 2)")]
    return word("".join(p(t(f"{n}. ") + math_(x)) for n, x in enumerate(lines, 1)))


def word_old():
    """What old versions of Word write, and nested things."""
    vml = lambda rid, css: f'<w:r><w:pict><v:shape style="{css}"><v:imagedata r:id="{rid}"/></v:shape></w:pict></w:r>'
    fallback = ('<w:r><mc:AlternateContent><mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent>' + p(t("старая рамка"))
                + "</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>")
    inner = table([cell("внутри"), cell("таблицы")])
    nested = f"<w:tbl><w:tr><w:tc>{p(t('снаружи'))}{inner}</w:tc>{cell('рядом')}</w:tr></w:tbl>"
    return word(p(t("Картинка старого вида:")) + p(vml("r1", "width:72pt;height:54pt")) + p(vml("r1", "position:absolute;width:3cm;height:2.25cm")) + p(fallback) + nested
                + p(t("первый"), listed(0, 2)) + p(t("глубже"), listed(1, 2)) + p(t("ещё глубже"), listed(2, 2)) + p(t("второй"), listed(0, 2)) + p(t("ссылка ") + "<w:hyperlink>" + t("с текстом") + "</w:hyperlink>")
                + p(t("скрытое", "<w:vanish/>") + t("видимое")) + p(t("ЗАГОЛОВОК ЗАГЛАВНЫМИ", "<w:caps/>"), style("4")), [("old.png", encoded(lined((200, 150), 4)))])


# ---- spreadsheets ---------------------------------------------------------------------------------- #
SHEET = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def xlsx(sheets, styles="", shared=()):
    names = "".join(f'<sheet name="{name}" sheetId="{n}" r:id="i{n}"/>' for n, (name, _) in enumerate(sheets, 1))
    return zipped({"xl/workbook.xml": f'<workbook xmlns="{SHEET}" xmlns:r="{RELS}"><sheets>{names}</sheets></workbook>',
                   "xl/_rels/workbook.xml.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                   + "".join(f'<Relationship Id="i{n}" Target="worksheets/sheet{n}.xml"/>' for n in range(1, len(sheets) + 1)) + "</Relationships>",
                   "xl/sharedStrings.xml": f'<sst xmlns="{SHEET}">' + "".join(f"<si>{s}</si>" for s in shared) + "</sst>",
                   "xl/styles.xml": f'<styleSheet xmlns="{SHEET}">{styles}</styleSheet>',
                   **{f"xl/worksheets/sheet{n}.xml": f'<worksheet xmlns="{SHEET}">{body}</worksheet>' for n, (_, body) in enumerate(sheets, 1)}})


def xlsx_prices():
    rows = ('<row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="inlineStr"><is><t>Кол-во</t></is></c><c r="D2" t="s"><v>1</v></c></row>'
            '<row r="3"><c r="B3" t="str"><v>Болт</v></c><c r="C3"><v>12</v></c><c r="D3" s="1"><v>1234.5</v></c></row>'
            '<row r="4" hidden="1"><c r="B4" t="str"><v>скрыто</v></c></row>'
            '<row r="5"><c r="B5" t="b"><v>1</v></c><c r="C5" t="e"><v>#DIV/0!</v></c><c r="D5" s="2"><v>45000</v></c></row>'
            '<row r="6"><c r="B6" t="str"><v>Итого</v></c></row>')
    return xlsx([("Лист", f'<sheetData>{rows}</sheetData><mergeCells><mergeCell ref="B6:D6"/></mergeCells>')],
                '<numFmts><numFmt numFmtId="170" formatCode="#,##0.00\\ &quot;₽&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/>'
                '<xf numFmtId="14"><alignment horizontal="center"/></xf></cellXfs>', ["<t>Имя</t>", "<r><t>Це</t></r><r><t>на</t></r>"])


def xlsx_book():
    def data(rows):
        return "<sheetData>" + "".join("<row>" + "".join(f'<c t="str"><v>{v}</v></c>' if isinstance(v, str) else f"<c><v>{v}</v></c>" for v in r) + "</row>"
                                       for r in rows) + "</sheetData>"
    return xlsx([("Лето", data([["месяц", "дней"], ["июнь", 30], ["июль", 31], ["август", 31]])), ("Зима", data([["месяц", "дней"], ["январь", 31], ["февраль", 28]])),
                 ("Длинный", data([["№", "значение", "квадрат"]] + [[n, n / 8, n * n] for n in range(1, 46)]))])


def xlsx_dates():
    styles = ("<numFmts>" + "".join(f'<numFmt numFmtId="{170 + n}" formatCode="{f}"/>' for n, f in enumerate(("d mmmm yyyy", "[h]:mm", "0.0%", "0.00E+00", "# ?/?", "dddd", "&quot;№&quot;000"))) + "</numFmts>"
              + "<cellXfs><xf numFmtId='0'/>" + "".join(f"<xf numFmtId='{n}'/>" for n in (170, 171, 172, 173, 174, 175, 176, 14, 22, 10)) + "</cellXfs>")
    cells = [("45000.5", 1), ("1.5", 2), ("0.256", 3), ("12345.678", 4), ("0.75", 5), ("45000", 6), ("7", 7), ("0", 8), ("45000.25", 9), ("-0.5", 10)]
    rows = "".join(f'<row r="{n}"><c r="A{n}" t="str"><v>строка {n}</v></c><c r="B{n}" s="{style_}"><v>{value}</v></c><c r="C{n}" t="e"><v>{e}</v></c></row>'
                   for n, ((value, style_), e) in enumerate(zip(cells, ("#REF!", "#N/A", "#NAME?", "#NUM!", "#VALUE!", "#NULL!", "#DIV/0!", "#REF!", "#N/A", "#NUM!")), 1))
    return xlsx([("Даты", f'<cols><col min="3" max="3" hidden="1"/></cols><sheetData>{rows}</sheetData>'), ("Видно", f"<sheetData>{rows}</sheetData>")], styles)


def ods():
    ns = ('xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
          'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"')
    body = ('<table:table table:name="Л"><table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>Шапка</text:p></table:table-cell>'
            '<table:covered-table-cell/></table:table-row><table:table-row><table:table-cell><text:p>a<text:s text:c="2"/>b</text:p><text:p>c</text:p></table:table-cell>'
            '<table:table-cell><text:p>1,50</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1000"/></table:table-row></table:table>')
    return zipped({"content.xml": f"<office:document-content {ns}><office:body>{body}</office:body></office:document-content>"})


# ---- PDF -------------------------------------------------------------------------------------------- #
def pdf_figure(*pages, size=(8, 6)):
    from matplotlib import rcParams
    from matplotlib.backends.backend_pdf import PdfPages
    from matplotlib.figure import Figure
    rcParams["pdf.fonttype"] = 42
    out = io.BytesIO()
    with PdfPages(out, metadata={"CreationDate": None}) as book:
        for draw in pages:
            f = Figure(size)
            ax = f.add_axes([0, 0, 1, 1])
            ax.set_xlim(0, size[0])
            ax.set_ylim(0, size[1])
            ax.axis("off")
            draw(ax)
            book.savefig(f)
    return out.getvalue()


def lines_of_text(ax, first=0):
    for n, line in enumerate(("Physics of the direct current", "", "The current is proportional to the voltage and inversely", "proportional to the resistance, "
                              "as every school-", "book says. It was found in 1827.", "", "• first point", "• second point", "1. a numbered one", "2. another one")):
        ax.text(1 if n else 2.5, 5.5 - 0.35 * n, line.replace("school", f"school{first or ''}"), fontsize=16 if not n else 12)


def ruled(ax):
    ax.text(1, 5.5, "Before the table there is a line of text.", fontsize=12)
    for y in (5, 4.5, 4, 3.5):
        ax.plot([1, 7], [y, y], "k", lw=0.7)
    for x in (1, 3, 7):
        ax.plot([x, x], [5, 3.5], "k", lw=0.7)
    ax.plot([5, 5], [4.5, 3.5], "k", lw=0.7)
    for x, y, s in ((1.1, 4.7, "Name"), (3.1, 4.7, "Both values"), (1.1, 4.2, "Alpha"), (3.1, 4.2, "10"), (5.1, 4.2, "20"), (1.1, 3.7, "Beta"), (5.1, 3.7, "40")):
        ax.text(x, y, s, fontsize=12)
    ax.text(1, 3, "After the table there is another line of text.", fontsize=12)


def cyrillic(ax):
    ax.text(1, 5.4, "Лабораторная работа №3", fontsize=15)
    ax.text(1, 4.8, "Цель: измерить сопротивление проводника и сравнить", fontsize=12)
    ax.text(1, 4.45, "его с табличным значением.", fontsize=12)


def with_photo(ax):
    ax.text(1, 5.5, "Text above the picture", fontsize=12)
    ax.imshow(np.asarray(face((300, 225))), extent=(2, 6, 2, 5), cmap="gray", vmin=0, vmax=255, aspect="auto", zorder=0)
    ax.set_xlim(0, 8)
    ax.set_ylim(0, 6)
    ax.text(1, 1.5, "Text below the picture", fontsize=12)


def pdf(content, width=200, height=150):
    """One page in millimetres."""
    stream = f"2.834645669 0 0 2.834645669 0 0 cm 0.3 w\n{content}".encode()
    parts = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
             b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 %d %d]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>" % (width * 72 / 25.4, height * 72 / 25.4),
             b"<</Length %d>>stream\n%s\nendstream" % (len(stream), stream), b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    out, places = b"%PDF-1.4\n", []
    for n, part in enumerate(parts, 1):
        places.append(len(out))
        out += b"%d 0 obj%s endobj\n" % (n, part)
    start = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(parts) + 1) + b"".join(b"%010d 00000 n \n" % x for x in places)
    return out + b"trailer<</Size %d/Root 1 0 R>>startxref\n%d\n%%%%EOF" % (len(parts) + 1, start)


PDF_PART = ("10 10 180 130 re S 1 w 40 40 80 60 re S 0.25 w [10 2 2 2] 0 d 30 70 m 130 70 l S [] 0 d 80 70 20 0 360 re n "
            "100 70 m 100 81 91 90 80 90 c 69 90 60 81 60 70 c 60 59 69 50 80 50 c 91 50 100 59 100 70 c S "
            "130 100 m 136 102 l 136 98 l f BT /F 6 Tf 140 110 Td (Part 7) Tj ET BT /F 5 Tf 0 1 -1 0 150 30 Tm (turned) Tj ET")


# ---- drawings ---------------------------------------------------------------------------------------- #
def dxf(build, units=4, version="R2010"):
    doc = ezdxf.new(version, setup=True)
    doc.units = units
    build(doc.modelspace(), doc)
    out = io.StringIO()
    doc.write(out)
    return out.getvalue()


def plate(m, d):
    m.add_lwpolyline([(0, 0), (120, 0), (120, 80), (0, 80)], close=True, dxfattribs={"lineweight": 70})
    for x, y in ((20, 20), (100, 20), (20, 60), (100, 60)):
        m.add_circle((x, y), 6, dxfattribs={"lineweight": 70})
    d.linetypes.add("GOST4", [16, 10, -2, 2, -2])
    m.add_line((-5, 40), (125, 40), dxfattribs={"linetype": "GOST4", "lineweight": 25})
    m.add_text("Плита %%c12 4 отв.", height=5).set_placement((30, 45))
    m.add_mtext("Материал:\\PСталь 45", dxfattribs={"char_height": 4, "insert": (40, 35)})
    size = {"dimtxt": 5, "dimasz": 4, "dimexe": 2, "dimexo": 1, "dimgap": 1, "dimlfac": 1, "dimscale": 1}      # the usual ones are for metres
    m.add_linear_dim(base=(0, -12), p1=(0, 0), p2=(120, 0), override=size).render()
    m.add_linear_dim(base=(-12, 0), p1=(0, 0), p2=(0, 80), angle=90, override=size).render()
    m.add_radius_dim(center=(100, 60), radius=6, angle=45, override=size).render()
    hatch = m.add_hatch(dxfattribs={"lineweight": 18})
    hatch.set_pattern_fill("ANSI31", scale=0.5)
    hatch.paths.add_polyline_path([(50, 5), (70, 5), (70, 20), (50, 20)], is_closed=True)


def curves(m, d):
    m.add_arc((30, 30), 20, 15, 250)
    m.add_ellipse((80, 30), major_axis=(22, 8), ratio=0.45)
    m.add_spline([(0, 70), (20, 95), (45, 60), (70, 90), (110, 65)])
    m.add_lwpolyline([(0, 0, 0, 0, 0.4), (40, 0, 0, 0, -0.6), (60, 10)], format="xyseb")
    m.add_point((100, 90))
    block = d.blocks.new("BOLT")
    block.add_circle((0, 0), 3)
    block.add_line((-4, 0), (4, 0))
    block.add_line((0, -4), (0, 4))
    for n in range(4):
        m.add_blockref("BOLT", (20 + 25 * n, 105), dxfattribs={"rotation": 15 * n, "xscale": 1 + 0.3 * n, "yscale": 1 + 0.3 * n})


def line_types(m, d):
    for n, (name, pattern) in enumerate((("CONT", None), ("DASH", [9, 6, -3]), ("DOT", [2, 0, -2]), ("FINE", [0.75, 0.5, -0.25]), ("DD", [20, 12, -2, 2, -2, 2, -2]))):
        if pattern:
            d.linetypes.add(name, pattern)
        m.add_line((0, 12 * n), (90, 12 * n + 5), dxfattribs={"linetype": name if pattern else "CONTINUOUS", "lineweight": (18, 25, 50, 100, 13)[n]})
    m.add_circle((45, 85), 18, dxfattribs={"linetype": "DASH"})


def lettering(m, d):
    m.add_lwpolyline([(0, 0), (150, 0), (150, 70), (0, 70)], close=True)
    m.add_text("HELP 45%%d %%p0.1", height=7).set_placement((10, 55))
    m.add_text("Повёрнуто", height=6, rotation=30).set_placement((20, 12))
    m.add_text("шире", height=6, dxfattribs={"width": 1.6}).set_placement((90, 40))
    m.add_text("x² ½ ⌀8 ⊥ ∥ 漢", height=5).set_placement((80, 12))


def plain_r12(m, d):
    m.add_polyline2d([(0, 0), (120, 0), (120, 80), (0, 80)], close=True)
    m.add_circle((30, 40), 12)
    m.add_arc((80, 40), 20, 200, 340)
    m.add_text("R12 %%c24", height=5).set_placement((15, 60))


def areas(m, d):
    """Filled areas, wide lines, faces."""
    solid = m.add_hatch(color=1)
    solid.paths.add_polyline_path([(0, 0), (5, 0), (5, 5), (0, 5)], is_closed=True)
    big = m.add_hatch(color=1)
    big.paths.add_polyline_path([(10, 0), (40, 0), (40, 25), (10, 25)], is_closed=True)
    big.paths.add_polyline_path([(18, 6), (32, 6), (32, 18), (18, 18)], is_closed=True)
    for n, name in enumerate(("ANSI37", "BRICK", "HONEY")):
        h = m.add_hatch()
        h.set_pattern_fill(name, scale=0.6, angle=15 * n)
        edge = h.paths.add_edge_path()
        edge.add_arc((60 + 30 * n, 15), 12, 0, 360)
    m.add_lwpolyline([(0, 40, 2, 2, 0), (30, 40, 2, 6, 0.4), (55, 45, 1, 1, 0)], format="xyseb")
    m.add_solid([(70, 40), (80, 40), (72, 47), (82, 47)])
    m.add_3dface([(90, 40), (110, 40), (110, 55), (90, 55)])
    m.add_wipeout([(120, 40), (135, 40), (135, 52), (120, 52)])
    m.add_ellipse((20, 65), (12, 0), 0.4, 0.5, 4.0)
    m.add_open_spline([(45, 60), (55, 75), (70, 55), (85, 72), (95, 62)], degree=3)
    m.add_rational_spline([(105, 60), (115, 78), (130, 60)], [1, 2, 1], degree=2)


def blocks(m, d):
    """Blocks with attributes, rows of them, mirrored ones, layers that are off."""
    for name, off in (("ON", False), ("OFF", True), ("FROZEN", False)):
        layer = d.layers.add(name)
        layer.off() if off else None
        layer.freeze() if name == "FROZEN" else None
    b = d.blocks.new("TAG")
    b.add_lwpolyline([(0, 0), (20, 0), (20, 10), (0, 10)], close=True)
    b.add_attdef("N", (2, 3), dxfattribs={"height": 4})
    for n in range(3):
        m.add_blockref("TAG", (30 * n, 0)).add_auto_attribs({"N": f"A{n}"})
    m.add_blockref("TAG", (0, 20), dxfattribs={"row_count": 2, "column_count": 3, "row_spacing": 14, "column_spacing": 26})
    m.add_blockref("TAG", (110, 60), dxfattribs={"xscale": -1})
    m.add_blockref("TAG", (0, 60), dxfattribs={"xscale": 1.5, "yscale": 0.5, "rotation": 20})
    for n, name in enumerate(("ON", "OFF", "FROZEN")):
        m.add_line((40, 55 + 4 * n), (70, 55 + 4 * n), dxfattribs={"layer": name})
    m.add_circle((90, 60), 8, dxfattribs={"extrusion": (0, 0, -1)})
    m.add_line((40, 75), (70, 75), dxfattribs={"invisible": 1})
    m.add_leader([(80, 30), (95, 40), (105, 40)])


def texts(m, d):
    from ezdxf.enums import MTextEntityAlignment, TextEntityAlignment
    m.add_lwpolyline([(0, 0), (160, 0), (160, 110), (0, 110)], close=True)
    for n, how in enumerate(a for a in TextEntityAlignment if a.name not in ("ALIGNED", "FIT")):
        m.add_text(how.name.lower()[:9], height=4).set_placement((30 + 50 * (n % 3), 100 - 9 * (n // 3)), align=how)
    m.add_text("вписано", height=5).set_placement((10, 40), (60, 40), align=TextEntityAlignment.FIT)
    m.add_text("вдоль", height=5).set_placement((80, 35), (120, 50), align=TextEntityAlignment.ALIGNED)
    m.add_text("наклон", height=5, dxfattribs={"oblique": 20}).set_placement((130, 40))
    m.add_mtext("Длинный абзац, который должен перенестись по ширине рамки.", dxfattribs={"char_height": 3.5, "width": 45, "insert": (5, 30), "attachment_point": MTextEntityAlignment.TOP_LEFT.value})
    m.add_mtext("по центру\\Pв две строки", dxfattribs={"char_height": 4, "width": 40, "insert": (90, 20), "attachment_point": MTextEntityAlignment.MIDDLE_CENTER.value})
    m.add_mtext("{\\H1.5x;крупно} и \\Lподчёркнуто\\l, \\S1/2;", dxfattribs={"char_height": 4, "insert": (115, 25)})


def inch(m, d):
    m.add_lwpolyline([(0, 0), (4, 0), (4, 3), (0, 3)], close=True)
    m.add_circle((2, 1.5), 1)


def svg(body, width="100mm", height="80mm", box="0 0 100 80"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{width}" height="{height}" viewBox="{box}">'
            f'<g fill="none" stroke="black" stroke-width="0.3">{body}</g></svg>')


SVG_SHAPES = ('<rect x="5" y="5" width="40" height="25" rx="4"/><circle cx="70" cy="20" r="14"/><ellipse cx="25" cy="55" rx="18" ry="9" transform="rotate(20 25 55)"/>'
              '<line x1="50" y1="40" x2="95" y2="45" stroke-width="1"/><polyline points="50,50 60,70 70,50 80,70"/><polygon points="85,55 97,60 88,75"/>')
SVG_PATHS = ('<path d="M10 40A30 30 0 1 1 70 40"/><path d="M5 60C20 40 40 80 60 60S90 40 95 60"/><path d="M5 72q10 -10 20 0t20 0 20 0"/>'
             '<path d="M70 5h20v10h-20z m4 3h12v4h-12z"/><path d="M0 10H60" stroke-dasharray="10 2 2 2"/><path d="M0 14H60" stroke-dasharray="0.5 0.25"/>')
SVG_TEXT = ('<rect x="0" y="0" width="100" height="80"/><text x="20" y="40" font-size="10" fill="black" stroke="none">HELP</text>'
            '<text transform="translate(90 60) rotate(-90)" font-size="6" fill="black" stroke="none">вверх</text>'
            '<path d="M10 10l6 2v-4z" fill="black" stroke="none"/><rect x="30" y="50" width="40" height="20" fill="black" stroke="none"/><path d="M0 75H50" stroke="white"/>')
SVG_STYLE = ('<style>.a{stroke-width:1;stroke-dasharray:4 2}.b{fill:black;stroke:none}.c{display:none}</style><path class="a" d="M5 10H95"/><path class="b" d="M10 20l6 2v-4z"/>'
             '<path class="c" d="M0 0H9"/><path style="stroke-dasharray:6 3;stroke-dashoffset:4" d="M5 30H95"/><path stroke-opacity="0" d="M5 35H95"/>'
             + "".join(f'<text x="50" y="{45 + 8 * n}" text-anchor="{a}" font-size="6" fill="black" stroke="none">{a}</text>' for n, a in enumerate(("start", "middle", "end")))
             + '<svg x="60" y="60" width="30" height="15" viewBox="0 0 10 5"><rect width="10" height="5"/></svg><path d="M5 70c5 -8 10 8 15 0s10 -8 15 0" transform="matrix(1 .2 -.1 1 4 2)"/>')
SVG_SYMBOL = ('<symbol id="s" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></symbol><use xlink:href="#s" x="10" y="10" width="20" height="20"/><g transform="rotate(30 60 30)"><g transform="scale(2 .5)">'
              '<rect x="20" y="40" width="15" height="30"/></g></g><path d="M10 60 L30 60 30 70z M50 60h10v10h-10z"/><path d="M70 60 a10 5 30 1 0 15 5 M70 75 A 8 8 0 0 1 90 75"/><polyline points="5,5"/><line x1="0" y1="0" x2="0" y2="0"/>')
SVG_USE = ('<defs><g id="a"><path d="M0 0L8 0L4 7Z"/></g></defs><g transform="translate(10 10) scale(1.5)"><use xlink:href="#a"/><use xlink:href="#a" x="12" y="3"/></g>'
           '<g transform="skewX(20)"><rect x="20" y="40" width="30" height="20"/></g><path d="M0 70H50" display="none"/>')


# ---- pictures ------------------------------------------------------------------------------------------- #
def face(size=(360, 450)):
    """A soft oval on a dark ground with eyes, nose and mouth."""
    w, h = size
    k = w / 480
    im = Image.new("L", size, 45)
    d = ImageDraw.Draw(im)
    d.ellipse((w * .2, h * .1, w * .8, h * .9), fill=210)
    im = im.filter(ImageFilter.GaussianBlur(14 * k))
    d = ImageDraw.Draw(im)
    for x in (.38, .62):
        d.ellipse((w * x - 14 * k, h * .42 - 9 * k, w * x + 14 * k, h * .42 + 9 * k), fill=25)
    d.arc((w * .38, h * .6, w * .62, h * .72), 20, 160, fill=60, width=max(1, round(6 * k)))
    return im.filter(ImageFilter.GaussianBlur(1.2))


def landscape(size=(400, 300)):
    """Hills of noise under a bright sky: texture and soft tones."""
    w, h = size
    rnd = np.random.default_rng(5)
    tone = np.tile(np.linspace(245, 170, h)[:, None], (1, w))
    x = np.arange(w)
    for n, (top, dark) in enumerate(((0.45, 150), (0.6, 100), (0.78, 45))):
        edge = h * (top + 0.07 * np.sin(x / (40 - 9 * n) + n) + 0.03 * np.sin(x / 11 + 2 * n))
        below = np.arange(h)[:, None] > edge[None, :]
        grain = np.asarray(Image.fromarray(rnd.integers(0, 255, (h // 4, w // 4)).astype(np.uint8)).resize((w, h), Image.BICUBIC), float) / 255
        tone = np.where(below, dark + 50 * (grain - 0.5), tone)
    sun = np.hypot(*np.meshgrid(x - 0.75 * w, np.arange(h) - 0.2 * h)) < 24
    return Image.fromarray(np.clip(np.where(sun, 255, tone), 0, 255).astype(np.uint8))


def lined(size=(600, 450), width=6):
    """Dark lines on paper that is lit unevenly and has a faint grid."""
    w, h = size
    paper = np.tile(250 - 110 * np.linspace(0, 1, w), (h, 1))
    grid = Image.new("L", size, 255)
    d = ImageDraw.Draw(grid)
    for k in range(0, w, w // 15):
        d.line([(k, 0), (k, h)], fill=225, width=2)
        d.line([(0, k), (w, k)], fill=225, width=2)
    d.line([(w * .1, h * .15), (w * .9, h * .15)], fill=60, width=width)
    d.line([(w / 2, h * .3), (w / 2, h * .85)], fill=60, width=width)
    d.ellipse((w * .12, h * .35, w * .4, h * .8), outline=50, width=width)
    d.line([(w * .62, h * .8), (w * .75, h * .35), (w * .9, h * .8)], fill=55, width=width)
    return Image.fromarray((paper * np.asarray(grid, float) / 255).astype(np.uint8))


def handwriting():
    im = Image.new("L", (600, 400), 245)
    d = ImageDraw.Draw(im)
    for y in range(40, 380, 44):
        d.line([(40 + 6 * k, y + 8 * math.sin(1.7 * k + y) + 4 * math.sin(0.6 * k)) for k in range(86)], fill=40, width=4)
    return im


def colours():
    x, y = np.meshgrid(np.linspace(0, 1, 240), np.linspace(0, 1, 180))
    return Image.fromarray((np.stack([x, y, 1 - x], -1) * 255).astype(np.uint8))


def see_through():
    im = Image.new("RGBA", (240, 180), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    d.ellipse((30, 20, 210, 160), fill=(20, 20, 60, 255))
    d.ellipse((90, 60, 150, 120), fill=(200, 40, 40, 120))
    return im


def sideways():
    """A phone held sideways: the picture lies in the file, EXIF says how to turn it."""
    exif = Image.Exif()
    exif[0x0112] = 6
    return encoded(landscape((320, 240)), "JPEG", quality=92, exif=exif.tobytes())


# ---- fonts --------------------------------------------------------------------------------------------- #
def sticks():
    from fontTools.fontBuilder import FontBuilder
    from fontTools.pens.ttGlyphPen import TTGlyphPen

    def box(*rects):
        pen = TTGlyphPen(None)
        for x0, y0, x1, y1 in rects:
            for step, at in zip((pen.moveTo, pen.lineTo, pen.lineTo, pen.lineTo), ((x0, y0), (x0, y1), (x1, y1), (x1, y0))):
                step(at)
            pen.closePath()
        return pen.glyph()
    glyphs = {".notdef": box(), "l": box((100, 0, 180, 700)), "i": box((100, 0, 180, 450), (100, 560, 180, 640)), "period": box((100, 0, 180, 80)),
              "H": box((100, 0, 180, 700), (400, 0, 480, 700), (180, 310, 400, 390)), "space": box()}
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(list(glyphs))
    fb.setupCharacterMap({ord("l"): "l", ord("i"): "i", ord("."): "period", ord("H"): "H", ord(" "): "space"})
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({g: (580 if g == "H" else 300, 100) for g in glyphs})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "Sticks", "styleName": "Regular"})
    fb.setupOS2()
    fb.setupPost()
    out = io.BytesIO()
    fb.font["head"].created = fb.font["head"].modified = 0
    fb.font.recalcTimestamp = False
    fb.save(out)
    return out.getvalue()


def some_letters(path, letters, axes=None):
    """A font with a few of its letters; its licence lies next to it."""
    from fontTools import subset
    from fontTools.ttLib import TTFont
    from fontTools.varLib import instancer
    font = TTFont(path, recalcTimestamp=False)
    font = instancer.instantiateVariableFont(font, axes) if axes else font
    s = subset.Subsetter(subset.Options(hinting=False, layout_features=[]))
    s.populate(text=letters)
    s.subset(font)
    out = io.BytesIO()
    font.save(out)
    return out.getvalue()


def main(fonts):
    put("letter.txt", lambda: LETTER)
    put("letter-1251.txt", lambda: LETTER.replace("“quotes”", "").encode("cp1251"))
    put("letter-utf16.txt", lambda: LETTER.encode("utf-16"))
    put("letter-bom.txt", lambda: b"\xef\xbb\xbf" + LETTER.encode())
    put("pages.txt", lambda: "Первая страница\r\n\r\nтекст\r\n\fВторая страница\r\n")
    put("note.md", lambda: MARKDOWN)
    put("note-crlf.md", lambda: MARKDOWN.replace("\n", "\r\n"))
    for name, make in (("text", word_text), ("formulas", word_formulas), ("tables", word_tables), ("pictures", word_pictures), ("boxes", word_boxes), ("rare-formulas", word_rare_formulas), ("old", word_old)):
        put(f"{name}.docx", make)
    put("prices.xlsx", xlsx_prices)
    put("book.xlsx", xlsx_book)
    put("dates.xlsx", xlsx_dates)
    put("table.ods", ods)
    put("table-1251.csv", lambda: "имя;цена\nБолт;1,5\n\nГайка;2\n".encode("cp1251"))
    put("table.csv", lambda: "имя,цена\nБолт,\"1,5\"\n,\nГайка,2")
    put("table.tsv", lambda: "имя\tцена\nБолт\t1,5\n\t\nГайка\t2".encode("utf-16"))
    put("text.pdf", lambda: pdf_figure(lines_of_text))
    put("pages.pdf", lambda: pdf_figure(lines_of_text, ruled, cyrillic))
    put("table.pdf", lambda: pdf_figure(ruled))
    put("cyrillic.pdf", lambda: pdf_figure(cyrillic))
    put("picture.pdf", lambda: pdf_figure(with_photo))
    put("part.pdf", lambda: pdf(PDF_PART))
    put("turned.pdf", lambda: pdf(PDF_PART).replace(b"/MediaBox", b"/Rotate 90/MediaBox", 1).replace(b"startxref\n", b"startxref\n"))
    for name, make, more in (("plate", plate, {}), ("curves", curves, {}), ("line-types", line_types, {}), ("lettering", lettering, {}),
                             ("inch", inch, {"units": 1}), ("plain-r12", plain_r12, {"version": "R12"}),
                             ("areas", areas, {}), ("blocks", blocks, {}), ("texts", texts, {}), ("metres", plate, {"units": 6}), ("areas-r2018", areas, {"version": "R2018"})):
        put(f"{name}.dxf", lambda: dxf(make, **more))
    for name, body in (("shapes", SVG_SHAPES), ("paths", SVG_PATHS), ("text", SVG_TEXT), ("use", SVG_USE), ("style", SVG_STYLE), ("symbol", SVG_SYMBOL)):
        put(f"{name}.svg", lambda: svg(body))
    put("inch.svg", lambda: svg('<path d="M0 0H1V1"/>', "1in", "1in", "0 0 1 1"))
    put("pixels.svg", lambda: svg('<path d="M0 0L300 100L0 200z"/>', "300", "200", "0 0 300 200"))
    for name, make in (("face", face), ("landscape", landscape), ("lined", lined), ("handwriting", handwriting), ("colours", colours), ("see-through", see_through)):
        put(f"{name}.png", lambda: encoded(make()))
    put("gradient.png", lambda: encoded(Image.fromarray(np.tile(np.linspace(255, 0, 300), (150, 1)).astype(np.uint8))))
    put("deep.png", lambda: encoded(Image.fromarray((np.asarray(face((180, 225))).astype(np.uint16) * 257))))
    put("flat.png", lambda: encoded(Image.new("L", (200, 150), 128)))
    put("white.png", lambda: encoded(Image.new("L", (200, 150), 255)))
    put("tiny.png", lambda: encoded(face((24, 30))))
    put("wide.png", lambda: encoded(landscape((600, 90))))
    put("sideways.jpg", sideways)
    put("colours.jpg", lambda: encoded(colours(), "JPEG", quality=85))
    put("face.gif", lambda: encoded(face((180, 225)), "GIF"))
    put("face.bmp", lambda: encoded(face((120, 150)), "BMP"))
    put("face.tif", lambda: encoded(face((180, 225)), "TIFF", compression="tiff_lzw"))
    put("face.webp", lambda: encoded(face((180, 225)).convert("RGB"), "WEBP", lossless=True))
    put("sticks.ttf", sticks)
    if fonts:
        put("caveat-letters.ttf", lambda: some_letters(fonts / "caveat" / "Caveat[wght].ttf", "абвгжзйфщыюяЁ&8@ghkQ?", {"wght": 400}))
        put("neucha-letters.ttf", lambda: some_letters(fonts / "neucha" / "Neucha.ttf", "абвгжзйфщыюяЁ&8ghkQ?"))
        for name in ("caveat", "neucha"):
            put(f"{name}-letters.OFL.txt", lambda: (fonts / name / "OFL.txt").read_bytes())


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else None)
