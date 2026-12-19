"""Markdown made of the forms it knows, with odd spaces and letters."""


def ws(r, white):
    if r.random() < .4:
        return "".join(r.choice(white) for _ in range(r.randint(0, 2)))
    return r.choice(["", " "])


def structured(r, fuzz):
    odd, junk_line, table = fuzz.ODD, fuzz.junk_line, fuzz.table
    words = ["a", "слово", "x_y", "_a_", "*b*", "**c**", "~~d~~", "`e`", "$x^2$", "$5", "5$", "٣$x$", "$^2$", "м$_{12}$",
             "[l](u)", "![p](a.png)", "<https://a.b>", "\\*", "a\\", "#", "1."]

    def word():
        k = r.random()
        if k < .7:
            return r.choice(words)
        if k < .85:
            return junk_line(r)[:8]
        return r.choice(odd)

    def text():
        return ws(r, fuzz.WHITE).join(word() for _ in range(r.randint(1, 5)))

    forms = [
        lambda: " " * r.randint(0, 4) + "#" * r.randint(1, 7) + r.choice([" ", "\t", "\xa0", ""]) + text() + r.choice(["", " #", " ##  ", "#"]),
        lambda: " " * r.randint(0, 5) + r.choice(["-", "*", "+", "1.", "2)", "123.", "1234.", "٣.", "a."]) + r.choice([" ", "  ", "\t", "\x1c", ""])
        + r.choice(["", "[ ] ", "[x] ", "[Х] ", "[х]", "[X]\xa0"]) + text(),
        lambda: " " * r.randint(0, 4) + ">" * r.randint(1, 3) + r.choice(["", " ", "> "]) + text(),
        lambda: " " * r.randint(0, 4) + r.choice(["---", "***", "___", "- - -", "-- ", "*_*", "----x", "_\t_ _"]),
        lambda: " " * r.randint(0, 4) + r.choice(["```", "~~~", "````", "``", "~~~~"]) + r.choice(["", "qr", "graph", "QR", "qr-код", "График", " graph x", "py"]),
        lambda: r.choice(["$$", " $$", "\t$$"]) + text() + r.choice(["", "$$", "$$ {size=150}", "$${size=5}", "$${ size = ٣٣ % }", "$$x", "$${size=1000}"]),
        lambda: r.choice(["->", " -> "]) + ws(r, fuzz.WHITE) + text() + ws(r, fuzz.WHITE) + r.choice(["<-", "->", " <- ", "-"]),
        lambda: r.choice(["\\newpage", " \\PageBreak ", "<!--pagebreak-->", "<!-- PAGEBREAK -->", "\\newpagex"]),
        lambda: r.choice(["&nbsp;", " &nbsp; ", "&nbsp"]),
        lambda: "![" + text().replace("]", "") + "](" + r.choice(["a.png", "b.SVG", "c.jpeg", "d.txt", "http://x/a.png", "a b.png", "a(1).png"]) + ")"
        + r.choice(["", "{width=60}", "{width=60mm align=left mode=waves detail=}", "{align=up rotate=90 thick=1}", "{width=0}", "{width=-5}",
                    "{width=inf}", "{width=1e9}", "{}", "{a{b}"]),
        lambda: "    " + text(),
        lambda: text() + r.choice(["", "  ", "\\", " "]),
        lambda: "",
        lambda: table(r),
        lambda: r.choice(["width = 30", "align = right", "level = h", "y = x^2", "align=center"]),
    ]
    return "\n".join(forms[r.randint(0, len(forms) - 1)]() for _ in range(r.randint(1, 18)))
