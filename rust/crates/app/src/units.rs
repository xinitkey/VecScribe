//! Millimetres or inches in the window. The page of the Python version knows only millimetres; the choice is the
//! window's own, at the user's word (2026-12-08), for people who measure in inches.
//!
//! Everything inside stays in millimetres: the profile, the documents, the moves. Only what the window shows and
//! what a person types is told in the chosen unit. In millimetres every text stays as the page writes it.

use crate::i18n::Lang;
use crate::wizard::{js_number, js_number_of};

pub const MM_PER_INCH: f64 = 25.4;

/// The unit of the lengths shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    #[default]
    Mm,
    Inches,
}

fn inches(n: f64) -> f64 {
    n * MM_PER_INCH
}

fn round_to(v: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (v * k).round() / k
}

impl Units {
    /// From `preferences.json`.
    pub fn named(name: Option<&str>) -> Self {
        if name == Some("in") { Self::Inches } else { Self::Mm }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Inches => "in",
        }
    }

    /// The unit after a label: «Шаг, мм», «Step, in».
    pub fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Mm => lang.own("мм", "mm"),
            Self::Inches => lang.own("дюйм", "in"),
        }
    }

    /// The unit in a sentence: «в миллиметрах», «in inches».
    pub fn in_words(self, lang: Lang) -> &'static str {
        match self {
            Self::Mm => lang.own("миллиметрах", "millimetres"),
            Self::Inches => lang.own("дюймах", "inches"),
        }
    }

    /// A length as a number of this unit, as it is typed: millimetres as the page writes them, inches to a
    /// thousandth.
    pub fn number(self, mm: f64) -> String {
        match self {
            Self::Mm => js_number(mm),
            Self::Inches => js_number(round_to(mm / MM_PER_INCH, 3)),
        }
    }

    /// A length with its unit: «12 мм», «0.472″».
    pub fn length(self, mm: f64, lang: Lang) -> String {
        match self {
            Self::Mm => format!("{} {}", js_number(mm), lang.own("мм", "mm")),
            Self::Inches => format!("{}″", self.number(mm)),
        }
    }

    /// A move the page tells in centimetres: «8 см», «3″».
    pub fn rough(self, mm: f64, lang: Lang) -> String {
        match self {
            Self::Mm => format!("{} {}", js_number(mm / 10.0), lang.own("см", "cm")),
            Self::Inches => format!("{}″", js_number(round_to(mm / MM_PER_INCH, 2))),
        }
    }

    /// Width by height: «28 × 38 мм», «1.102 × 1.496″».
    pub fn area(self, width: f64, height: f64, lang: Lang) -> String {
        match self {
            Self::Mm => format!("{} × {} {}", js_number(width), js_number(height), lang.own("мм", "mm")),
            Self::Inches => format!("{} × {}″", self.number(width), self.number(height)),
        }
    }

    /// For the position: always as many places, so that it does not jump about.
    pub fn readout(self, mm: f64) -> String {
        match self {
            Self::Mm => format!("{mm:.1}"),
            Self::Inches => format!("{:.3}", mm / MM_PER_INCH),
        }
    }

    /// A pen height: a tenth of a millimetre, a thousandth of an inch.
    pub fn height(self, mm: f64, lang: Lang) -> String {
        match self {
            Self::Mm => format!("{mm:.1} {}", lang.own("мм", "mm")),
            Self::Inches => format!("{:.3}″", mm / MM_PER_INCH),
        }
    }

    /// A small pen move on a button: the page's bare «0.5» in millimetres, «0.02″» in inches.
    pub fn bare(self, mm: f64) -> String {
        match self {
            Self::Mm => js_number(mm),
            Self::Inches => format!("{}″", self.number(mm)),
        }
    }

    /// The gap kept above the paper or before the stop: «2–3 мм», «0.1″».
    pub fn gap(self, lang: Lang) -> String {
        match self {
            Self::Mm => format!("2–3 {}", lang.own("мм", "mm")),
            Self::Inches => "0.1″".to_owned(),
        }
    }

    /// The text of a key with its unit filled in: `{u}` for the unit's name, `{gap}` for the gap.
    pub fn t(self, lang: Lang, key: &str) -> String {
        self.tf(lang, key, &[])
    }

    /// The text of a key with `{name}` filled in, and the unit's own names as [`Units::t`].
    pub fn tf(self, lang: Lang, key: &str, values: &[(&str, String)]) -> String {
        let mut all = vec![("u", self.name(lang).to_owned()), ("gap", self.gap(lang))];
        all.extend(values.iter().map(|(k, v)| (*k, v.clone())));
        lang.tf(key, &all)
    }

    /// What was typed in this unit, in millimetres; empty is 0 and anything else not a number is NaN, as
    /// `js_number_of`. Inches are kept to a ten-thousandth of a millimetre.
    pub fn parse(self, typed: &str) -> f64 {
        let n = js_number_of(typed);
        match self {
            Self::Mm => n,
            Self::Inches => round_to(inches(n), 4),
        }
    }

    /// The steps of the jog buttons, mm: the page's, or round inches near them.
    pub fn jog_steps(self) -> [f64; 5] {
        match self {
            Self::Mm => [0.1, 1.0, 5.0, 10.0, 50.0],
            Self::Inches => [0.005, 0.05, 0.25, 0.5, 2.0].map(inches),
        }
    }

    /// The steps of the wizard's arrows when the area is measured, mm.
    pub fn wizard_steps(self) -> [f64; 4] {
        match self {
            Self::Mm => [1.0, 5.0, 10.0, 50.0],
            Self::Inches => [0.05, 0.2, 0.5, 2.0].map(inches),
        }
    }

    /// How far the axis tests go, mm, and the one chosen at first.
    pub fn distances(self) -> ([f64; 5], f64) {
        match self {
            Self::Mm => ([100.0, 80.0, 60.0, 30.0, 10.0], 80.0),
            Self::Inches => ([4.0, 3.0, 2.0, 1.0, 0.5].map(inches), inches(3.0)),
        }
    }

    /// The room the axis tests need around the carriage: a centimetre more, or half an inch.
    pub fn room(self, distance: f64) -> f64 {
        distance
            + match self {
                Self::Mm => 10.0,
                Self::Inches => inches(0.5),
            }
    }
}

/// The same step in other units: the one at the same place in the list.
pub fn same_step(step: f64, from: [f64; 5], to: [f64; 5]) -> f64 {
    let at = from.iter().position(|s| (s - step).abs() < 1e-9).unwrap_or(1);
    to[at]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millimetres_read_as_the_page_and_inches_round() {
        let (mm, inch) = (Units::Mm, Units::Inches);
        assert_eq!(
            (mm.number(2.0), mm.length(28.0, Lang::Ru), mm.rough(80.0, Lang::Ru)),
            ("2".into(), "28 мм".into(), "8 см".into())
        );
        assert_eq!(mm.area(28.0, 38.0, Lang::En), "28 × 38 mm");
        assert_eq!((inch.number(300.0), inch.rough(inches(3.0), Lang::Ru)), ("11.811".into(), "3″".into()));
        assert_eq!(inch.area(inches(1.5), 50.8, Lang::Ru), "1.5 × 2″");
        assert_eq!((mm.readout(60.0), inch.readout(60.0)), ("60.0".into(), "2.362".into()));
        assert_eq!((inch.parse("0.5"), inch.parse(""), mm.parse("12.5")), (12.7, 0.0, 12.5));
        assert!(inch.parse("half").is_nan());
        assert_eq!(inch.jog_steps().map(|s| inch.number(s)), ["0.005", "0.05", "0.25", "0.5", "2"].map(String::from));
        assert_eq!((inch.room(inches(3.0)), mm.room(80.0)), (inches(3.5), 90.0));
    }

    #[test]
    fn a_step_keeps_its_place_in_the_other_list() {
        let (mm, inch) = (Units::Mm.jog_steps(), Units::Inches.jog_steps());
        assert_eq!(same_step(1.0, mm, inch), inch[1]);
        assert_eq!(same_step(inch[3], inch, mm), 10.0);
        assert_eq!(same_step(7.0, mm, inch), inch[1], "an unknown step becomes the usual one");
        assert_eq!(Units::named(Some("in")), Units::Inches);
        assert_eq!(Units::named(None).code(), "mm");
    }
}
