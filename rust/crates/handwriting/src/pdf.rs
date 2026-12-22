//! The form as a PDF: a handful of objects, every letter drawn as a line, so no fonts are needed.

use std::fmt::Write;

use crate::form::{FormPage, Way, form, sample_page};
use crate::{Characters, Lang};

/// Points of a PDF per millimetre.
const POINTS: f64 = 72.0 / 25.4;

/// The form to print, a page for each sheet.
#[must_use]
pub fn form_pdf(characters: Characters, lang: Lang) -> Vec<u8> {
    written(&form(characters, Way::Printed, lang))
}

/// What sheets of a squared notebook should look like when they are filled in, a page for each.
#[must_use]
pub fn sample_pdf(characters: Characters, lang: Lang) -> Vec<u8> {
    written(&characters.sheets().iter().map(|&sheet| sample_page(sheet, lang)).collect::<Vec<_>>())
}

fn written(pages: &[FormPage]) -> Vec<u8> {
    // 1 the catalog, 2 the list of pages, then a page and what is on it in turn
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 3 + 2 * i)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>".to_owned(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.trim_end(), pages.len()),
    ];
    for (i, page) in pages.iter().enumerate() {
        let (width, height) = (page.width * POINTS, page.height * POINTS);
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Resources << >> /Contents {} 0 R >>",
            4 + 2 * i
        ));
        let content = content(page);
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut places = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        places.push(out.len());
        let _ = write!(out, "{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let table = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for place in places {
        let _ = writeln!(out, "{place:010} 00000 n ");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1);
    out.into_bytes()
}

/// What is on a page, in millimetres from its top left corner: the first line turns them into points from the bottom.
fn content(page: &FormPage) -> String {
    let mut out = format!("{POINTS:.6} 0 0 {:.6} 0 {:.3} cm 1 J 1 j", -POINTS, page.height * POINTS);
    let mut now = None;
    for line in &page.lines {
        let pen = (line.tone, line.width);
        if now != Some(pen) {
            let [r, g, b] = line.tone.rgb().map(|v| f64::from(v) / 255.0);
            let _ = write!(out, "\n{r:.3} {g:.3} {b:.3} RG {} w", line.width);
            now = Some(pen);
        }
        out.push('\n');
        // a dot is a line without length and with round ends
        let last = line.stroke.last().filter(|_| line.stroke.len() == 1);
        for (i, p) in line.stroke.iter().chain(last).enumerate() {
            let _ = write!(out, "{:.2} {:.2} {} ", p.x, p.y, if i == 0 { 'm' } else { 'l' });
        }
        out.push('S');
    }
    out.push_str("\n0 g");
    for f in &page.fills {
        let _ = write!(out, "\n{:.2} {:.2} {:.2} {:.2} re f", f.x, f.y, f.width, f.height);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pdf_has_its_objects_where_it_says() {
        let pdf = String::from_utf8(form_pdf(Characters::RussianAndLatin, Lang::Ru)).expect("nothing but plain text");
        assert!(pdf.starts_with("%PDF-1.4\n") && pdf.ends_with("%%EOF\n"));
        assert_eq!(pdf.matches("/Type /Page ").count(), 3);
        let table: usize = pdf.lines().rev().nth(1).and_then(|l| l.parse().ok()).expect("where the table is");
        let entries: Vec<usize> =
            pdf[table..].lines().filter_map(|l| l.strip_suffix(" 00000 n ")).map(|l| l.parse().expect("a number")).collect();
        assert_eq!(entries.len(), 2 + 2 * 3);
        for (i, at) in entries.into_iter().enumerate() {
            assert!(pdf[at..].starts_with(&format!("{} 0 obj\n", i + 1)), "object {}", i + 1);
        }
        for part in pdf.split("<< /Length ").skip(1) {
            let (length, rest) = part.split_once(" >>\nstream\n").expect("a stream");
            assert!(rest[length.parse::<usize>().expect("a number")..].starts_with("\nendstream"));
        }
    }
}
