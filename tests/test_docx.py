"""Word files: formulas, pictures, text boxes, signs of symbol fonts."""

import io
import random
import zipfile
from xml.etree import ElementTree as ET
from xml.sax.saxutils import escape

import pytest
from PIL import Image

from vecscribe.document import Align, DocumentError, Kind, Span, file_as_text, load_document
from vecscribe.document.formula import Arrow, Big, Fence, Frac, Gap, Grid, Lost, Mark, Row, Script, Stack, Sym, latex, plain
from vecscribe.document.latex import parse_latex
from vecscribe.document.omml import formula, symbol

NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
      "m": "http://schemas.openxmlformats.org/officeDocument/2006/math",
      "r": "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
      "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
      "pic": "http://schemas.openxmlformats.org/drawingml/2006/picture",
      "wp": "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
      "wps": "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
      "wpg": "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
      "c": "http://schemas.openxmlformats.org/drawingml/2006/chart",
      "asvg": "http://schemas.microsoft.com/office/drawing/2016/SVG/main",
      "mc": "http://schemas.openxmlformats.org/markup-compatibility/2006",
      "v": "urn:schemas-microsoft-com:vml", "o": "urn:schemas-microsoft-com:office:office"}
XMLNS = " ".join(f'xmlns:{k}="{v}"' for k, v in NS.items())
STYLES = ('<w:styles><w:style w:styleId="a5"><w:name w:val="caption"/></w:style>'
          '<w:style w:styleId="1"><w:name w:val="heading 1"/></w:style></w:styles>').replace("<w:styles", f"<w:styles {XMLNS}")


def png(size=(4, 4)):
    buf = io.BytesIO()
    Image.new("L", size).save(buf, "PNG")
    return buf.getvalue()


PNG = png()


def word(body, rels=None, files=None, rels_xml=None):
    """rels: Id -> target, "!" before an external one."""
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("word/document.xml", f"<w:document {XMLNS}><w:body>{body}</w:body></w:document>")
        z.writestr("word/styles.xml", STYLES)
        if rels or rels_xml is not None:
            lines = "".join(f"<Relationship Id='{i}' Type='image' Target='{target.lstrip('!')}'"
                            + (" TargetMode='External'/>" if target[0] == "!" else "/>") for i, target in (rels or {}).items())
            z.writestr("word/_rels/document.xml.rels", rels_xml if rels_xml is not None else
                       f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{lines}</Relationships>')
        for name, data in (files or {}).items():
            z.writestr(name, data)
    return buf.getvalue()


def read(body, rels=None, files=None, rels_xml=None):
    return load_document(word(body, rels, files, rels_xml), "a.docx")


def kinds(blocks):
    return [b.kind.value for b in blocks]


def t(text):
    return f'<w:r><w:t xml:space="preserve">{escape(text)}</w:t></w:r>'


def p(inside, props=""):
    return f"<w:p><w:pPr>{props}</w:pPr>{inside}</w:p>"


# ---- formulas --------------------------------------------------------------------------- #
def r(text, *props):
    pr = "".join(f'<m:{k} m:val="{v}"/>' if v else f"<m:{k}/>" for k, v in (x.split("=") for x in props))
    return f'<m:r><m:rPr>{pr}</m:rPr><m:t xml:space="preserve">{escape(text)}</m:t></m:r>'


def o(tag, **parts):
    """A structure: names with "_" are properties, a list is several parts of one name."""
    props = "".join(f'<m:{k[1:]} m:val="{v}"/>' for k, v in parts.items() if k[0] == "_")
    out = f"<m:{tag}Pr>{props}</m:{tag}Pr>" if props else ""
    for k, v in parts.items():
        for one in () if k[0] == "_" else v if isinstance(v, list) else [v]:
            out += f"<m:{k}>{one if '<m:' in one or '<w:' in one else r(one) if one else ''}</m:{k}>"
    return f"<m:{tag}>{out}</m:{tag}>"


def math(*inside):
    return "<m:oMath>" + "".join(x if "<" in x else r(x) for x in inside) + "</m:oMath>"


def tree(*inside):
    return formula(ET.fromstring(math(*inside).replace("<m:oMath", f"<m:oMath {XMLNS}", 1))).tree


def only(*inside):
    one, = tree(*inside).items
    return one


X, Y = Row((Sym("x"),)), Row((Sym("y"),))
MATRIX = "<m:m>" + "".join(f"<m:mr>{''.join(f'<m:e>{r(c)}</m:e>' for c in line)}</m:mr>" for line in ("ab", "cd")) + "</m:m>"


@pytest.mark.parametrize("xml, source", [
    (o("f", num="a+b", den="2"), r"\frac{a+b}{2}"),
    (o("f", num="a", den="b", _type="lin"), "a/b"),
    (o("f", num="a+1", den="b", _type="skw"), "(a+1)/b"),
    (o("sSup", e="x", sup="2"), "x^2"),
    (o("sSub", e="x", sub="10"), "x_{10}"),
    (o("sSubSup", e="x", sub="i", sup="2"), "x_i^2"),
    (o("sSup", e="90", sup="∘"), r"90^\circ"),
    (o("sPre", sub="2", sup="4", e="He"), "{}_2^4He"),
    (o("sSup", e="x", sup=""), "x"),
    (o("rad", _degHide="1", deg="", e="x"), r"\sqrt{x}"),
    (o("rad", deg="3", e="x+1"), r"\sqrt[3]{x+1}"),
    (o("nary", sub="0", sup="1", e="xdx"), r"\int_0^1 xdx"),
    (o("nary", _chr="∑", _limLoc="undOvr", sub="i=1", sup="n", e="i"), r"\sum\limits_{i=1}^n i"),
    (o("nary", _chr="∏", _limLoc="subSup", _supHide="1", sub="k", sup="", e="k"), r"\prod\nolimits_k k"),
    (o("nary", _chr="∮", _subHide="on", _supHide="true", sub="1", sup="2", e="F"), r"\oint F"),
    (o("func", fName=r("sin", "sty=p"), e="x"), r"\sin x"),
    (o("func", fName=o("sSup", e=r("cos"), sup="2"), e="x"), r"\cos^2x"),
    (o("func", fName=o("sSub", e=r("log"), sub="2"), e="8"), r"\log_2 8"),
    (o("func", fName=r("erf"), e="x"), r"\operatorname{erf}x"),
    (o("func", fName=o("limLow", e=r("lim", "sty=p"), lim="x→0"), e="y"), r"\lim_{x\to0}y"),
    (o("limLow", e="max", lim="i"), r"\max_{i}"),
    (o("limUpp", e="=", lim="def"), r"\overset{def}{=}"),
    (o("limUpp", e="→", lim="t"), r"\xrightarrow{t}"),
    (o("sSub", e="∑", sub="i"), r"\sum\nolimits_i"),
    (o("limUpp", e=o("limLow", e="∑", lim="i"), lim="n"), r"\sum\limits_i^n"),
    (o("d", e="x+1"), "(x+1)"),
    (o("d", _begChr="[", _endChr="", e="x"), r"\left[x\right."),
    (o("d", _begChr="", _endChr="|", e="x"), r"\left.x\right|"),
    (o("d", _begChr="|", _endChr="|", e="x"), r"\left|x\right|"),
    (o("d", _begChr="\u3008", _endChr="\u3009", e="x"), r"\left\langle x\right\rangle"),
    (o("d", _sepChr=";", e=["0", "1"]), "(0;1)"),
    (o("d", e=["a", "b"]), r"\left(a\middle|b\right)"),
    (o("d", e=MATRIX), r"\begin{pmatrix}a&b\\c&d\end{pmatrix}"),
    (o("d", _begChr="|", _endChr="|", e=MATRIX), r"\begin{vmatrix}a&b\\c&d\end{vmatrix}"),
    (o("d", _begChr="{", _endChr="", e=o("eqArr", e=["x=1", "y=2"])), r"\begin{cases}x=1\\y=2\end{cases}"),
    (o("eqArr", e=["a&=b", "cc&=d"]), r"\begin{aligned}a&=b\\cc&=d\end{aligned}"),
    (o("eqArr", e=["E=m#" + "1"]), r"E=m\qquad 1"),
    (o("acc", _chr="\u20d7", e="a"), r"\vec a"),
    (o("acc", e="a"), r"\hat a"),
    (o("acc", _chr="\u0307", e="x"), r"\dot x"),
    (o("acc", _chr="", e="x"), "x"),
    (o("bar", _pos="top", e="AB"), r"\overline{AB}"),
    (o("bar", e="x"), r"\underline x"),
    (o("box", e="x=1"), "x=1"),
    (o("borderBox", e="x"), r"\boxed x"),
    (o("borderBox", _hideTop="1", _hideBot="1", _hideLeft="1", _hideRight="1", _strikeBLTR="1", e="x"), r"\cancel x"),
    (o("groupChr", e="x"), r"\underbrace x"),
    (o("groupChr", _chr="⏞", _pos="top", _vertJc="bot", e="x"), r"\overbrace x"),
    (o("limLow", e=o("groupChr", e="x+y"), lim="n"), r"\underbrace{x+y}_n"),
    (o("groupChr", _chr="→", _vertJc="bot", e="t"), r"\xrightarrow{t}"),
    (o("groupChr", _chr="⇒", _pos="top", e="t"), r"\xRightarrow[t]{}"),
    (o("groupChr", _chr="→", _pos="top", _vertJc="bot", e="AB"), r"\overrightarrow{AB}"),
    (o("phant", e="x"), "x"),
    (o("phant", _show="0", e="x"), ""),
    (r("𝑥+𝜶=ℎ"), "x+α=h"),
    (r("ℝ"), r"\mathbb{R}"),
    (r("N", "scr=double-struck"), r"\mathbb{N}"),
    (r("a\u2062b\u200b\u2061c"), "abc"),
    (r("2,5+x"), "2,5+x"),
    (r("(x+1)(y)"), "(x+1)(y)"),
    (r("a ≤ b"), r"a\le b"),
    (r("x⩽1"), r"x\leqslant1"),
    (r("если", "nor=") + r(" x", "nor="), r"\text{если x}"),
    (r("sin", "sty=p") + r("x"), r"\sin x"),
    (r("∑") + r("i"), r"\sum i"),
    (r("a\u0304+b\u20d7"), r"\bar a+\vec b"),
    (r("a=\u0338b"), r"a\ne b"),
    (r("1…n"), r"1\ldots n"),
    ("<m:unknown>" + r("x") + o("f", num="1", den="2") + "</m:unknown>", r"x\frac12"),
    (r("<"), "<"),
])
def test_structures(xml, source):
    assert latex(tree(xml)) == latex(parse_latex(source).tree)


def test_trees_that_latex_tells_apart_badly():
    assert only(o("d", e=o("f", num="x", den="y", _type="noBar"))) == Fence("(", ")", Frac(X, Y, False))
    assert only(o("nary", _chr="∑", sub="x", sup="y", e="")) == Big("∑", X, Y, None)
    assert only(o("nary", _chr="∑", _limLoc="undOvr", sub="x", sup="y", e="")).limits is True
    assert only(o("nary", _chr="∫", _limLoc="subSup", sub="x", sup="y", e="")).limits is False
    assert only(o("nary", _chr="∯", _limLoc="undOvr", sub="x", sup="", e="")) == Stack(Sym("∯"), X, None)
    assert only(o("nary", _chr="⋀", _limLoc="subSup", sub="x", sup="", e="")) == Script(Sym("∧", "bin"), X, None)
    assert only(o("limLow", e="sup", lim="x")) == Stack(Sym("sup", "func"), X, None)
    assert only(o("limLow", e="xy", lim="x")) == Stack(Sym("xy"), X, None)
    assert only(o("func", fName=r("tan"), e="")) == Sym("tan", "func")
    assert only(o("groupChr", _chr="⇔", _vertJc="bot", e="x")) == Stack(Sym("⇔", "rel"), None, X)
    assert only(o("groupChr", _chr="⇄", _vertJc="bot", e="x")) == Arrow("⇄", None, X)
    assert only(o("acc", _chr="\u030c", e="x")) == Stack(X, None, Row((Sym("ˇ"),)))
    assert only(o("borderBox", _hideTop="1", _hideLeft="1", _hideRight="1", e="x")) == Mark("under", X)
    assert tree(o("d", _begChr="⟦", _endChr="⟧", e="x")) == Row((Sym("⟦x⟧"),))
    assert [i.width for i in tree(r("a\u2003b\u2009c")).items if isinstance(i, Gap)] == [1.4, 0.25]
    assert tree(r("a ", "sty=i"), r(" = b")) == Row((Sym("a"), Sym("=", "rel"), Sym("b")))


def test_matrices():
    xml = ('<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val="2"/><m:mcJc m:val="left"/></m:mcPr></m:mc><m:mc><m:mcPr>'
           '<m:mcJc m:val="right"/></m:mcPr></m:mc></m:mcs></m:mPr>'
           f"<m:mr><m:e>{r('a')}</m:e><m:e>{r('b')}</m:e><m:e>{r('c')}</m:e></m:mr><m:mr><m:e>{r('d')}</m:e></m:mr></m:m>")
    grid = only(xml)
    assert isinstance(grid, Grid) and grid.align == "llr" and [len(x) for x in grid.rows] == [3, 3] and plain(grid) == "a b c; d"
    assert only(MATRIX).align == "c" and tree("<m:m/>") == Row()
    many = "<m:m><m:mr>" + "<m:e/>" * 200 + "</m:mr>" + "<m:mr/>" * 100 + "</m:m>"
    assert only(many) == Lost("matrix")


def test_arrays():
    assert only(o("eqArr", e=["x", "y"])) == Grid(((X,), (Y,)), "l")
    assert only(o("eqArr", e=["&x", "&y"])) == Grid(((X,), (Y,)), "l")
    grid = only(o("eqArr", e=["10&x+&3&y=2", "x"]))
    assert grid.align == "rl" and [[plain(c) for c in line] for line in grid.rows] == [["10", "x +", "3", "y = 2"], ["x", "", "", ""]]
    numbered = tree(o("eqArr", e=[r("E=m#") + o("d", e="1")]))
    assert any(isinstance(i, Gap) and i.width > 2 for i in numbered.items) and plain(numbered) == "E = m (1)"


def test_changes_in_a_formula():
    xml = math("a", "<w:ins>" + r("+b") + "</w:ins>", "<w:del>" + r("+c") + "</w:del>",
               "<m:f><m:fPr><m:ctrlPr><w:del/></m:ctrlPr></m:fPr><m:num/><m:den/></m:f>")
    assert plain(tree(xml)) == "a + b"
    both = f"<mc:AlternateContent><mc:Choice>{r('x')}</mc:Choice><mc:Fallback>{r('y')}</mc:Fallback></mc:AlternateContent>"
    assert tree(both) == X
    assert tree('<m:r><w:sym w:font="Symbol" w:char="F061"/><w:t>b</w:t></m:r>') == Row((Sym("αb"),))


def test_odd_formulas():
    assert tree("<m:f/>") == Row((Frac(Row(), Row()),))
    for tag in ("sSup", "sPre", "rad", "nary", "func", "limLow", "d", "m", "eqArr", "acc", "bar", "box", "borderBox", "groupChr", "phant", "r"):
        tree(f"<m:{tag}/>", f"<m:{tag}><m:{tag}Pr/><m:e/></m:{tag}>")
    deep = tree("<m:box><m:e>" * 400 + r("x") + "</m:e></m:box>" * 400)
    assert Lost("formula") in deep.items
    el = ET.Element(f"{{{NS['m']}}}oMath")
    for _ in range(3000):
        outer = ET.Element(f"{{{NS['mc']}}}Choice")
        outer.append(el)
        el = ET.Element(f"{{{NS['mc']}}}AlternateContent")
        el.append(outer)
    assert formula(outer).tree == Row((Lost("formula"),))


# ---- formulas in a text ------------------------------------------------------------------- #
FRAC = math(o("f", num="a", den="b"))


def para(*formulas, jc=""):
    props = f'<m:oMathParaPr><m:jc m:val="{jc}"/></m:oMathParaPr>' if jc else ""
    return f"<m:oMathPara>{props}{''.join(formulas)}</m:oMathPara>"


def test_a_formula_in_a_line():
    b, = read(p(t("где ") + FRAC + t(" мало") + math(" ") + f"<w:ins>{math('x')}</w:ins><w:del>{math('y')}</w:del>"))
    assert [(s.text, bool(s.math)) for s in b.spans] == [("где ", False), ("a/b", True), (" мало", False), ("x", True)]
    assert b.spans[1].math.source == r"\frac{a}{b}" and not b.spans[1].math.display
    b, = read(p(f"<w:hyperlink><w:r><w:t>a</w:t></w:r>{math('x')}</w:hyperlink>" + t("b")))
    assert b.text == "axb"


def test_formulas_of_their_own_lines():
    blocks = read(p(t("до") + para(FRAC, "<w:ins>" + math("x") + "</w:ins>", math("")) + t("после"))
                  + p(para(FRAC, jc="right")) + p(para(FRAC, jc="left") + t("x")) + FRAC + para(math("z")))
    assert [(b.text, b.align, b.indent) for b in blocks] == [
        ("до", Align.LEFT, True), ("a/b", Align.CENTER, False), ("x", Align.CENTER, False), ("после", Align.LEFT, False),
        ("a/b", Align.RIGHT, False), ("a/b", Align.LEFT, False), ("x", Align.LEFT, False), ("a/b", Align.LEFT, True),
        ("z", Align.CENTER, False)]
    assert [b.spans[0].math.display for b in blocks if b.spans[0].math] == [True, True, True, True, False, True]


def test_formulas_stay_in_headings_lists_and_cells():
    inside = t("a") + para(FRAC) + t("b")
    head, item, table = read(p(inside, '<w:pStyle w:val="1"/>') + p(inside, '<w:numPr><w:numId w:val="1"/></w:numPr>')
                             + f"<w:tbl><w:tr><w:tc>{p(inside)}{p(para(FRAC, FRAC))}</w:tc><w:tc>{p(FRAC)}{para(math('x'))}</w:tc></w:tr></w:tbl>")
    assert head.kind is Kind.HEADING and item.kind is Kind.LIST_ITEM
    for b in (head, item):
        assert b.text == "a a/b b" and not any(s.math and s.math.display for s in b.spans)
    assert [c.text for c in table.rows[0]] == ["a\na/b\nb\na/b\na/b", "a/b\nx"]
    assert all(s.math and not s.math.display for c in table.rows[0] for s in c.spans if "/" in s.text)


def test_a_table_in_a_table_keeps_its_formulas():
    inner = f"<w:tbl><w:tr><w:tc>{p(FRAC)}</w:tc><w:tc>{p(t('1'))}</w:tc></w:tr><w:tr><w:tc>{p(t('2'))}</w:tc></w:tr></w:tbl>"
    b, = read(f"<w:tbl><w:tr><w:tc>{p(t('x'))}{inner}{p('')}</w:tc></w:tr></w:tbl>")
    cell = b.rows[0][0]
    assert cell.text == "x\na/b  1\n2  " or cell.text == "x\na/b  1\n2"
    assert any(s.math for s in cell.spans)


def test_formulas_can_be_edited_as_text():
    text, fmt = file_as_text(word(p(t("где ") + FRAC) + p(para(math(o("rad", deg="", e="x"))))), "a.docx")
    assert fmt == "markdown" and r"$\frac{a}{b}$" in text and r"$$\sqrt{x}$$" in text


# ---- the order of a paragraph ----------------------------------------------------------------- #
def box(*paragraphs):
    return f"<w:txbxContent>{''.join(paragraphs)}</w:txbxContent>"


def shape(inside, size=(1800000, 900000)):
    return (f'<w:drawing><wp:anchor><wp:extent cx="{size[0]}" cy="{size[1]}"/><a:graphic><a:graphicData uri="x"><wps:wsp>'
            f"<wps:spPr/>{inside}</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing>")


def test_a_text_box_is_read_once():
    both = ("<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\">" + shape(f"<wps:txbx>{box(p(t('в рамке')), p(''))}</wps:txbx>")
            + f"</mc:Choice><mc:Fallback><w:pict><v:shape><v:textbox>{box(p(t('в рамке')))}</v:textbox></v:shape></w:pict></mc:Fallback>"
            "</mc:AlternateContent></w:r>")
    assert [b.text for b in read(p(t("до ") + both + t("после")) + p(t("дальше")))] == ["до после", "в рамке", "дальше"]
    assert [b.text for b in read(p(both))] == ["в рамке"]
    old = (f"<w:r><mc:AlternateContent><mc:Fallback><w:pict><v:shape><v:textbox>{box(p(t('x')))}</v:textbox></v:shape></w:pict>"
           "</mc:Fallback></mc:AlternateContent></w:r>")
    assert [b.text for b in read(p(old))] == ["x"]
    b, = read(f"<w:tbl><w:tr><w:tc>{p(t('a') + both)}</w:tc></w:tr></w:tbl>")
    assert b.rows[0][0].text == "a\nв рамке"


def test_shapes_without_text_are_nothing():
    assert kinds(read(p(f"<w:r>{shape('')}</w:r>") + p(t("x")))) == ["blank", "paragraph"]
    group = shape("").replace("<wps:wsp>", "<wpg:wgp><wps:wsp>")
    group = group.replace("</wps:wsp>", f"</wps:wsp><wps:wsp><wps:txbx>{box(p(t('1')))}</wps:txbx></wps:wsp></wpg:wgp>")
    assert [(b.kind, b.text) for b in read(p(f"<w:r>{group}</w:r>"))] == [(Kind.PARAGRAPH, "1")]


def test_changes_and_wrappers():
    b, = read(p(t("1") + f"<w:ins>{t('2')}</w:ins><w:del><w:r><w:delText>x</w:delText><w:t>x</w:t></w:r></w:del>"
                f"<w:moveFrom>{t('y')}</w:moveFrom><w:moveTo>{t('3')}</w:moveTo>"
                f"<w:sdt><w:sdtPr>{t('z')}</w:sdtPr><w:sdtContent>{t('4')}</w:sdtContent></w:sdt>"
                f"<w:smartTag>{t('5')}</w:smartTag><w:fldSimple>{t('6')}</w:fldSimple><w:hyperlink>{t('7')}</w:hyperlink>"
                "<w:r><w:ruby><w:rubyBase><w:r><w:t>8</w:t></w:r></w:rubyBase></w:ruby><w:t>9</w:t><w:noBreakHyphen/><w:tab/></w:r>"))
    assert b.text == "123456789- "
    rows = "".join(f"<w:tr>{props}<w:tc>{p(t(x))}</w:tc></w:tr>" for props, x in (("", "a"), ("<w:trPr><w:del/></w:trPr>", "b")))
    assert [[c.text for c in row] for row in read(f"<w:tbl>{rows}</w:tbl>")[0].rows] == [["a"]]


def test_page_breaks():
    br = '<w:r><w:br w:type="page"/><w:t>x</w:t></w:r>'
    assert kinds(read(p(br) + p(f"<w:del>{br}</w:del>") + p(t("y")))) == ["page_break", "paragraph", "blank", "paragraph"]


# ---- symbols ------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("font, char, sign", [
    ("Symbol", "F061", "α"), ("Symbol", "0061", "α"), ("symbol", "F057", "Ω"), ("Symbol", "F0A3", "≤"), ("Symbol", "F0B1", "±"),
    ("Symbol", "F0AE", "→"), ("Symbol", "F0E5", "∑"), ("Symbol", "F0F2", "∫"), ("Symbol", "F0CE", "∈"), ("Symbol", "F0D0", "∠"),
    ("Symbol", "F0A5", "∞"), ("Symbol", "F0FE", "⎭"), ("Symbol", "F0F0", "\ufffd"), ("Symbol", "1234", "\ufffd"),
    ("Wingdings", "F0FC", "✓"), ("Wingdings", "F0FE", "☑"), ("Wingdings", "F0A7", "▪"), ("Wingdings", "F0E0", "→"),
    ("Wingdings", "F021", "\ufffd"),
    ("Wingdings 2", "F050", "✓"), ("MS Gothic", "2612", "☒"), ("Some font", "F041", "\ufffd"), ("", "", "\ufffd"), ("Symbol", "zz", "\ufffd"),
])
def test_symbols(font, char, sign):
    assert symbol(font, char) == sign


def test_hidden_text_stays_hidden():
    hidden = '<w:r><w:rPr><w:vanish{}/></w:rPr><w:t>тайна</w:t></w:r>'
    assert [b.text for b in read(p(t("до ") + hidden.format("") + t("после")))] == ["до после"]
    assert [b.text for b in read(p(hidden.format(' w:val="0"')) + p(hidden.format(' w:val="off"')))] == ["тайна", "тайна"]
    assert not any(b.text for b in read(p(hidden.format(""))))


def test_symbols_in_a_text():
    b, = read(p(t("угол ") + '<w:r><w:sym w:font="Symbol" w:char="F061"/><w:sym w:font="Arrows" w:char="F0FF"/></w:r>'
                '<w:r><w:rPr><w:rFonts w:ascii="Symbol"/></w:rPr><w:t>\uf062=1</w:t></w:r>'))
    assert b.text == "угол α\ufffdβ=1"


# ---- pictures ------------------------------------------------------------------------------------ #
def drawing(rid="r1", size=(1800000, 900000), blip="", graphic=None):
    inside = graphic if graphic is not None else f'<pic:pic><pic:blipFill><a:blip r:embed="{rid}">{blip}</a:blip></pic:blipFill></pic:pic>'
    return (f'<w:r><w:drawing><wp:inline><wp:extent cx="{size[0]}" cy="{size[1]}"/><a:graphic><a:graphicData uri="x">{inside}'
            "</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>")


def vml(rid="r1", style="width:72pt;height:36pt", more=""):
    return f'<w:pict><v:shape style="{style}"><v:imagedata r:id="{rid}"/></v:shape>{more}</w:pict>'


REL = {"r1": "media/image1.png"}
FILES = {"word/media/image1.png": PNG}


def test_pictures():
    blocks = read(p(t("a") + drawing() + t("b"), '<w:jc w:val="center"/>') + p(drawing()) + p(t("Рисунок 1"), '<w:pStyle w:val="a5"/>')
                  + p(t("Таблица"), '<w:pStyle w:val="a5"/>'), REL, FILES)
    assert kinds(blocks) == ["paragraph", "picture", "picture", "paragraph", "paragraph"]
    assert blocks[0].text == "ab" and blocks[1].align is Align.CENTER and blocks[2].align is Align.LEFT
    picture = blocks[1].picture
    assert (picture.name, picture.data, picture.width) == ("image1.png", PNG, 50.0) and blocks[1].marker == ""
    assert blocks[3].align is Align.CENTER and not blocks[3].indent
    assert blocks[4].align is Align.LEFT                        # not below a picture


def test_old_pictures_and_places():
    blocks = read(p(f"<w:r>{vml()}</w:r>") + p(f"<w:r>{vml(style='position:absolute;width:2cm;height:1in')}</w:r>")
                  + p(f"<w:r>{vml(style='width:5;height:5')}</w:r>"), {"r1": "/word/media/image1.png"}, FILES)
    assert [b.picture.width for b in blocks] == [pytest.approx(25.4), pytest.approx(20), None]
    blocks = read(p(t("x"), '<w:pStyle w:val="1"/>').replace("</w:p>", drawing() + "</w:p>"), REL, FILES)
    assert kinds(blocks) == ["heading", "picture"]


def test_pictures_of_a_table_come_after_it():
    inner = f"<w:tbl><w:tr><w:tc>{p(drawing())}</w:tc></w:tr></w:tbl>"
    blocks = read(f"<w:tbl><w:tr><w:tc>{p(t('a') + drawing())}{p(drawing())}{inner}</w:tc><w:tc>{p(t('b'))}</w:tc></w:tr></w:tbl>"
                  + p(t("c")), REL, FILES)
    assert kinds(blocks) == ["table", "picture", "picture", "picture", "paragraph"]
    assert [c.text for c in blocks[0].rows[0]] == ["a", "b"]


def test_small_pictures_are_nothing():
    assert kinds(read(p(t("x") + drawing(size=(100000, 100000))), REL, FILES)) == ["paragraph"]
    assert kinds(read(p(drawing(size=(100000, 360000))), REL, FILES)) == ["picture"]
    assert read(p(drawing(size=(0, 360000))), REL, FILES)[0].picture.width is None
    assert read(p(drawing(size=("9" * 15, "x"))), REL, FILES)[0].picture.width is None


def test_groups_of_pictures():
    one = ('<pic:pic><pic:blipFill><a:blip r:embed="r1"/></pic:blipFill>'
           '<pic:spPr><a:xfrm><a:ext cx="100" cy="50"/></a:xfrm></pic:spPr></pic:pic>')
    group = f'<wpg:wgp><wpg:grpSpPr><a:xfrm><a:chExt cx="200" cy="100"/></a:xfrm></wpg:grpSpPr>{one}{one}</wpg:wgp>'
    assert [b.picture.width for b in read(p(drawing(graphic=group)), REL, FILES)] == [25.0, 25.0]
    canvas = f'<wpc:wpc xmlns:wpc="{NS["wps"].replace("Shape", "Canvas")}">{one.replace("100", "360000").replace("50", "360000")}</wpc:wpc>'
    assert [b.picture.width for b in read(p(drawing(graphic=canvas)), REL, FILES)] == [pytest.approx(10)]


@pytest.mark.parametrize("rels, files", [
    ({"r1": "media/image1.emf"}, {"word/media/image1.emf": b"EMF"}),
    ({"r1": "media/image1.wmf"}, {"word/media/image1.wmf": b"WMF"}),
    ({"r1": "!https://example.com/a.png"}, FILES), ({"r1": "!media/image1.png"}, FILES), ({"r1": "https://example.com/a.png"}, FILES),
    ({"r1": "file:///etc/a.png"}, FILES), ({"r1": "../../media/image1.png"}, {"../media/image1.png": PNG}),
    ({"r1": "..\\..\\image1.png"}, FILES), ({"r1": "//host/image1.png"}, FILES),
    ({"r1": "media/none.png"}, FILES), ({"r2": "media/image1.png"}, FILES),
    ({"r1": "media/image1.png"}, {"word/media/image1.png": b""}),
])
def test_pictures_nobody_can_draw(rels, files):
    for body in (drawing(), f"<w:r>{vml()}</w:r>"):
        b, = read(p(body), rels, files)
        assert b.kind is Kind.PICTURE and b.marker == "picture" and b.picture is None


def test_other_drawings():
    chart = drawing(graphic='<c:chart r:id="r1"/>')
    assert [(b.kind, b.marker) for b in read(p(t("x") + chart), REL, FILES)] == [(Kind.PARAGRAPH, ""), (Kind.PICTURE, "picture")]
    linked = drawing(graphic='<pic:pic><pic:blipFill><a:blip r:link="r1"/></pic:blipFill></pic:pic>')
    assert read(p(linked), REL, FILES)[0].marker == "picture"


def test_svg_only_without_a_raster_picture():
    svg = '<a:extLst><a:ext><asvg:svgBlip r:embed="r2"/></a:ext></a:extLst>'
    files = {**FILES, "word/media/image1.emf": b"E", "word/media/image2.svg": b"<svg/>"}
    for first, name in (("media/image1.png", "image1.png"), ("media/image1.emf", "image2.svg"), ("media/none.png", "image2.svg")):
        assert read(p(drawing(blip=svg)), {"r1": first, "r2": "media/image2.svg"}, files)[0].picture.name == name


def test_embedded_objects():
    def embedded(prog, rid="r1"):
        return "<w:r>" + vml(rid, more=f'<o:OLEObject ProgID="{prog}" r:id="r9"/>').replace("w:pict", "w:object") + "</w:r>"
    for prog in ("Equation.3", "Equation.DSMT4"):
        blocks = read(p(t("где ") + embedded(prog)), REL, FILES)
        assert [(b.kind, b.marker, b.picture) for b in blocks[1:]] == [(Kind.PICTURE, "equation", None)]
    assert read(p(embedded("Visio.Drawing.11")), REL, FILES)[0].picture.name == "image1.png"
    b, = read(p(embedded("Visio.Drawing.11", "r5")), REL, FILES)
    assert b.marker == "picture"
    b, = read(p('<w:r><w:object><o:OLEObject ProgID="Excel.Sheet.8"/></w:object></w:r>'))
    assert b.marker == "picture"


def test_broken_relations_and_limits(monkeypatch):
    for xml in ("<Relationships", "", "<a/>", '<?xml version="1.0" encoding="big5"?><a/>'):
        b, = read(p(drawing()), files=FILES, rels_xml=xml)
        assert b.marker == "picture"
    with pytest.raises(DocumentError):
        read(p(drawing()), files=FILES, rels_xml='<!DOCTYPE a [<!ENTITY x "y">]><a/>')
    monkeypatch.setattr("vecscribe.document.docx._MAX_PICTURE", len(PNG) - 1)
    assert read(p(drawing()), REL, FILES)[0].marker == "picture"
    monkeypatch.undo()
    monkeypatch.setattr("vecscribe.document.docx._MAX_PICTURES", len(PNG) + 5)
    blocks = read(p(drawing() + drawing() + drawing("r2")), {**REL, "r2": "media/b.png"}, {**FILES, "word/media/b.png": PNG})
    assert [b.marker for b in blocks] == ["", "", "picture"]


def test_a_damaged_picture():
    data = bytearray(word(p(drawing()), REL, FILES))
    at = bytes(data).index(PNG)
    data[at + 20] ^= 0xFF
    assert load_document(bytes(data), "a.docx")[0].marker == "picture"


# ---- anything ------------------------------------------------------------------------------------- #
SAMPLE = p(t("x") + math(
    o("f", num=o("sSup", e="x", sup=o("f", num="1", den="2")), den="b", _type="lin"),
    o("nary", _chr="∑", _limLoc="undOvr", sub="i=1", sup="n", e=o("rad", deg="3", e=o("d", e=["x", "y"], _sepChr=","))),
    o("func", fName=o("limLow", e=r("lim", "sty=p"), lim="x→0"), e=o("sSubSup", e="x", sub="1", sup="2")),
    o("d", _begChr="{", _endChr="", e=o("eqArr", e=["x&=1#2", "y&=2"])), o("d", e=MATRIX), o("acc", _chr="\u20d7", e="a"),
    o("bar", _pos="top", e="b"), o("box", e="c"), o("borderBox", _hideTop="1", e="d"), o("groupChr", _chr="→", e="e"),
    o("phant", _show="0", e="f"), o("sPre", sub="1", sup="2", e="g"), o("limUpp", e="=", lim="h"), "<w:ins>" + r("a b", "nor=") + "</w:ins>",
    "<w:del>" + r("z") + "</w:del>") + para(math(o("sSub", e="∑", sub="i")), jc="left") + drawing()
    + f"<w:r>{vml()}</w:r><w:r>{shape('<wps:txbx>' + box(p(FRAC)) + '</wps:txbx>')}</w:r>"
    + '<w:r><w:sym w:font="Symbol" w:char="F061"/></w:r>') + f"<w:tbl><w:tr><w:tc>{p(FRAC + drawing())}</w:tc></w:tr></w:tbl>"


def test_whatever_is_in_it():
    rnd = random.Random(7)
    for n in range(300):
        root = ET.fromstring(f"<w:body {XMLNS}>{SAMPLE}</w:body>")
        for _ in range(rnd.randint(1, 12)):
            parents = [el for el in root.iter() if len(el)]
            if not 0 < len(parents) < 5000:
                break
            parent = rnd.choice(parents)
            child = rnd.choice(list(parent))
            how = rnd.randrange(4)
            if how == 0:
                parent.remove(child)
            elif how == 1:
                parent.insert(rnd.randrange(len(parent) + 1), child)
            elif how == 2:
                child.tag = rnd.choice([el.tag for el in root.iter()])
            elif child.attrib:
                child.attrib[rnd.choice(list(child.attrib))] = rnd.choice(["", "0", "x", "-5", "9" * 5000, "∑", "&", "\ufffd"])
        buf = io.BytesIO(word("", REL, FILES))
        with zipfile.ZipFile(buf) as old, zipfile.ZipFile(io.BytesIO(), "w") as new:
            for name in old.namelist():
                new.writestr(name, old.read(name) if name != "word/document.xml" else ET.tostring(root))
            out = new.fp
        try:
            blocks = load_document(out.getvalue(), "a.docx")
        except DocumentError:
            continue
        for b in blocks:
            assert b.kind is not Kind.PICTURE or (b.picture is None) == bool(b.marker), n


def test_nested_without_end():
    body = "<w:sdt>" * 3000 + p(t("x")) + "</w:sdt>" * 3000
    with pytest.raises(DocumentError):
        read(body)
    assert read(p("<w:sdt>" * 100 + t("x") + "</w:sdt>" * 100))[0].spans == [Span("x")]
