// Writes the strings of the page (web/i18n.js of VecScribe for Python) as a Rust table, so that the window says what the
// page says.  node strings_from_page.js VECSCRIBE_REPOSITORY > crates/app/src/strings.rs
const fs = require("fs");
const path = require("path");
const source = fs.readFileSync(path.join(process.argv[2], "src/vecscribe/web/i18n.js"), "utf8");
const table = source.slice(source.indexOf("const STRINGS"), source.indexOf("\n};") + 3);
const STRINGS = new Function(table + "\nreturn STRINGS;")();
const rust = (s) => JSON.stringify(s).replace(/\\u([0-9a-f]{4})/g, "\\u{$1}");
const keys = Object.keys(STRINGS).sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
let out = "//! Every visible text, in Russian and English: written by tools/strings_from_page.js from the page of VecScribe\n";
out += "//! for Python (web/i18n.js). Do not edit by hand.\n\n";
out += "/// Key, Russian, English; sorted by key.\n#[rustfmt::skip]\npub static STRINGS: &[(&str, &str, &str)] = &[\n";
for (const k of keys) out += `    (${rust(k)}, ${rust(STRINGS[k][0])}, ${rust(STRINGS[k][1])}),\n`;
out += "];\n";
process.stdout.write(out);
