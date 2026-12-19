//! Where a word may be parted at the end of a line.
//!
//! Russian words after the rules of P. Khristov; they do well enough for other words in Cyrillic or Latin letters.

use crate::python_text::is_upper;

/// The letters that stay together at either end.
const LEAST_PART: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Letter {
    Vowel,
    Consonant,
    /// й, ь and ъ.
    Sign,
}

impl Letter {
    fn of(c: char) -> Option<Self> {
        match small(c) {
            'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'і' | 'ї' | 'є' => Some(Self::Vowel),
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' => Some(Self::Vowel),
            'й' | 'ь' | 'ъ' => Some(Self::Sign),
            'б' | 'в' | 'г' | 'д' | 'ж' | 'з' | 'к'..='н' | 'п'..='т' | 'ф'..='щ' => Some(Self::Consonant),
            'a'..='z' => Some(Self::Consonant),
            _ => None,
        }
    }
}

/// The small letter, and the plain one for those Python takes for the same.
fn small(c: char) -> char {
    match c {
        'ı' => 'i',
        'ſ' => 's',
        'ᲀ' => 'в',
        'ᲁ' => 'д',
        'ᲂ' => 'о',
        'ᲃ' => 'с',
        'ᲄ' | 'ᲅ' => 'т',
        'ᲆ' => 'ъ',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// The places, counted in characters, before which a word may be parted.
///
/// Abbreviations (all capitals) stay whole, and so do words that are too short.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::hyphenation::break_points;
///
/// assert_eq!(break_points("майка"), [3]);
/// assert_eq!(break_points("США"), []);
/// ```
#[must_use]
pub fn break_points(word: &str) -> Vec<usize> {
    if is_upper(word) {
        return Vec::new();
    }
    let letters: Vec<(char, Option<Letter>)> = word.chars().map(|c| (c, Letter::of(c))).collect();
    let mut points = Vec::new();
    let mut base = 0;
    for part in letters.chunk_by(|(_, a), (_, b)| a.is_some() == b.is_some()) {
        points.extend(parted(part).into_iter().map(|i| base + i));
        base += part.len();
    }
    points
}

/// The places within one run of letters.
fn parted(part: &[(char, Option<Letter>)]) -> Vec<usize> {
    let letters: Vec<Letter> = part.iter().filter_map(|&(_, letter)| letter).collect();
    let mut allowed = vec![false; letters.len()];
    for at in 0..letters.len() {
        if let Some(after) = rule(&letters[at..]) {
            allowed[at + after] = true;
        }
    }
    let is_vowel = |letter: &Letter| *letter == Letter::Vowel;
    let (Some(first), Some(last)) = (letters.iter().position(is_vowel), letters.iter().rposition(is_vowel)) else {
        return Vec::new();
    };
    // two letters and a vowel on either side, and no sign at the beginning of a line
    (LEAST_PART..=letters.len().saturating_sub(LEAST_PART))
        .filter(|&i| allowed[i] && first < i && i <= last && !begins_badly(part[i].0))
        .collect()
}

/// Behind how many letters a break is allowed in what begins here.
fn rule(letters: &[Letter]) -> Option<usize> {
    use Letter::{Consonant, Sign, Vowel};
    match letters {
        [Sign, _, _, ..] | [Vowel, Vowel, _, ..] => Some(1),
        [Consonant, Vowel, Consonant, Vowel, ..] => Some(2),
        [Vowel, Consonant, Consonant, Vowel, ..] | [Vowel, Consonant, Consonant, Consonant, Vowel, ..] => Some(2),
        [Vowel, Consonant, Consonant, Consonant, Consonant, Vowel, ..] => Some(3),
        _ => None,
    }
}

fn begins_badly(c: char) -> bool {
    matches!(c.to_lowercase().next(), Some('й' | 'ь' | 'ъ'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_python_takes_for_the_same() {
        let of =
            |letter| (0..=0x10_ffff).filter_map(char::from_u32).filter(|&c| Letter::of(c) == Some(letter)).collect::<String>();
        assert_eq!(of(Letter::Vowel), "AEIOUYaeiouyİıЁЄІЇАЕИОУЫЭЮЯаеиоуыэюяёєіїᲂ");
        assert_eq!(of(Letter::Sign), "ЙЪЬйъьᲆ");
        let consonants = of(Letter::Consonant);
        assert_eq!(consonants.chars().count(), 87);
        assert!("ſᲀᲁᲃᲄᲅ\u{212a}ЩщZz".chars().all(|c| consonants.contains(c)));
    }

    #[test]
    fn both_parts_have_two_letters_and_a_vowel() {
        assert_eq!(break_points("электрификация"), [4, 7, 9, 11]);
        assert_eq!(break_points("майка"), [3]);
        for short in ["", "я", "он", "это", "взгляд", "вскользь"] {
            assert_eq!(break_points(short), [], "{short}");
        }
    }

    #[test]
    fn no_line_begins_with_a_sign() {
        assert_eq!(break_points("подъезд"), [4]);
        assert_eq!(break_points("съёмка"), [4]);
        assert_eq!(break_points("район"), [3]);
    }

    #[test]
    fn places_are_counted_in_characters_over_the_whole_text() {
        assert_eq!(break_points("🙂мама-мама"), [3, 8]);
        assert_eq!(break_points("соль-бемоль"), [7]);
        assert_eq!(break_points("МАма"), [2]);
        assert_eq!(break_points("МАМА"), []);
    }

    #[test]
    fn a_very_long_word() {
        assert_eq!(break_points(&"ма".repeat(100_000)).len(), 99_999);
    }
}
