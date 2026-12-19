import subprocess, sys, os, re, filecmp
from pathlib import Path
HERE = Path(__file__).resolve().parent
CRATE = HERE / "mutants" / "parts"
ENV = {**os.environ, "CARGO_TARGET_DIR": str(HERE / "mutants" / "target")}
FAULTS = [
 ("random", "src/random.rs", "(high * 67_108_864.0 + low) * STEP", "(high * 67_108_864.0 - low) * STEP"),
 ("random", "src/random.rs", "mixed = pool[to].wrapping_mul(0xca01_f9dd)", "mixed = pool[to].wrapping_mul(0xca01_f9de)"),
 ("random", "src/random.rs", "(high - low).mul_add(self.random(), low)", "low + (high - low) * self.random()"),
 ("random", "src/random.rs", "for (j, word) in (0_u32..).zip(key).cycle().take(WORDS.max(key.len())) {", "for (j, word) in (0_u32..).zip(key).cycle().take(WORDS) {"),
 ("hyphenation", "src/hyphenation.rs", "[Vowel, Consonant, Consonant, Consonant, Consonant, Vowel, ..] => Some(3),", "[Vowel, Consonant, Consonant, Consonant, Consonant, Vowel, ..] => Some(2),"),
 ("hyphenation", "src/hyphenation.rs", "'ı' => 'i',", "'ı' => 'ı',"),
 ("hyphenation", "src/hyphenation.rs", "const LEAST_PART: usize = 2;", "const LEAST_PART: usize = 1;"),
 ("qr", "src/qr/matrix.rs", "is_none_or(|(least, _)| worse < *least)", "is_none_or(|(least, _)| worse <= *least)"),
 ("qr", "src/qr/matrix.rs", "filter(|&length| length >= 5)", "filter(|&length| length > 5)"),
 ("qr", "src/qr/code.rs", "const FILLING: [u8; 2] = [0xec, 0x11];", "const FILLING: [u8; 2] = [0xec, 0x12];"),
 ("qr", "src/qr/strokes.rs", "pub const RETRACE: f64 = 6.0;", "pub const RETRACE: f64 = 5.0;"),
 ("qr", "src/qr/strokes.rs", "let least = (modules * LEAST_MODULE - 1e-6).ceil();", "let least = (modules * LEAST_MODULE).floor();"),
 ("expression", "src/expression/function.rs", "Self::Arccot => FRAC_PI_2 - v.atan(),", "Self::Arccot => FRAC_PI_2 + v.atan(),"),
 ("expression", "src/expression/parser.rs", "const MAX_DEPTH: usize = 40;", "const MAX_DEPTH: usize = 41;"),
 ("expression", "src/expression/function.rs", "if kind == Exponent::Fixed && exponent == 2.0 { base * base } else { base.powf(exponent) }", "base.powf(exponent)"),
 ("expression", "src/expression/written.rs", "if !(after_number && before_name) {", "if !(after_number || before_name) {"),
 ("expression", "src/expression/token.rs", "if found == \"e\" && start == at && out.last()", "if found == \"e\" && out.last()"),
 ("numbers", "src/numbers/decimal.rs", "number = number.rounded(place, Rounding::HalfUp);", "number = number.rounded(place, Rounding::HalfEven);"),
 ("numbers", "src/numbers/decimal.rs", "const PRECISION: usize = 28;", "const PRECISION: usize = 29;"),
 ("numbers", "src/numbers/date.rs", "DateSystem::From1900 if days < 60.0 => days + 1.0,", "DateSystem::From1900 if days <= 60.0 => days + 1.0,"),
 ("numbers", "src/numbers/format.rs", "if i > 0 && (figures.len() - i) % 3 == 0 {", "if i > 0 && (figures.len() - i) % 4 == 0 {"),
 ("numbers", "src/numbers/section.rs", "Part::Gap | Part::Plain('_') => out.push(' '),", "Part::Gap => out.push(' '),"),
 ("scan_text", "src/scan_text/prose.rs", "if indent > 0.3 * width && tail < 0.12 * width && indent > 3.0 * tail {", "if indent > 0.3 * width && tail < 0.12 * width && indent > 2.0 * tail {"),
 ("scan_text", "src/scan_text/table.rs", "let follows = previous.is_some_and(|previous| middle - previous < 1.35 * height)", "let follows = previous.is_some_and(|previous| middle - previous < 1.5 * height)"),
 ("scan_text", "src/scan_text/mean.rs", "if bit(lowest - 1) == 1 && (sticky || mantissa & 1 == 1) {", "if bit(lowest - 1) == 1 && (sticky || mantissa & 1 == 0) {"),
 ("scan_text", "src/scan_text/prose.rs", "let small = |c: char| matches!(c, 'а'..='я' | 'ё' | 'a'..='z');", "let small = |c: char| matches!(c, 'а'..='я' | 'a'..='z');"),
]
results = []
for module, file, old, new in FAULTS:
    path = CRATE / file
    original = path.read_text(encoding="utf-8")
    assert original.count(old) == 1, (file, old)
    path.write_text(original.replace(old, new), encoding="utf-8")
    try:
        r = subprocess.run(["cargo", "test", "-p", "vecscribe-parts", "--no-fail-fast"], cwd=HERE / "mutants", env=ENV, capture_output=True, text=True, timeout=900)
    finally:
        path.write_text(original, encoding="utf-8")
    out = r.stdout + r.stderr
    failed = sorted(set(re.findall(r"^---- (\S+) stdout ----", out, re.M)))
    compiled = "error[E" not in out
    results.append((module, file, old, new, r.returncode, failed, compiled))
    print(f"{module:12} {'CAUGHT' if r.returncode else 'MISSED'} {'' if compiled else '(does not compile) '}{file}: {new[:70]!r} -> {failed[:4]}", flush=True)
same = filecmp.dircmp(CRATE / "src", HERE / "parts-saved" / "src")
def deep(d):
    return d.diff_files + d.left_only + d.right_only + [x for s in d.subdirs.values() for x in deep(s)]
print("after putting everything back, files that differ from the saved copy:", deep(same))
