//! Grbl's error and alarm codes in plain words: `device/grbl_codes.py`.

fn error(code: u32) -> Option<&'static str> {
    Some(match code {
        1 => "expected a command letter",
        2 => "bad number format",
        3 => "invalid $ statement",
        5 => "homing is disabled ($22=0)",
        8 => "not possible while the machine is moving",
        9 => "locked: the machine is in alarm or jogging",
        11 => "line too long",
        15 => "the jog target exceeds the travel",
        20 => "unsupported command",
        22 => "feed rate is not set",
        24 => "two commands need axis words",
        31 => "no axis words",
        33 => "invalid motion target",
        60 => "soft limit",
        _ => return None,
    })
}

fn alarm(code: u32) -> Option<&'static str> {
    Some(match code {
        1 => "hard limit triggered",
        2 => "target is outside the travel",
        3 => "reset while moving, the position is lost",
        4 | 5 => "probe failed",
        6 => "homing failed: reset",
        7 => "homing failed: door",
        8 => "homing failed: switch stuck",
        9 => "homing failed: switch not found",
        _ => return None,
    })
}

/// "error:9" -> "error:9 (locked: ...)"; other text as it is.
#[must_use]
pub fn explain(line: &str) -> String {
    let low = line.to_lowercase();
    let (table, rest): (fn(u32) -> Option<&'static str>, &str) = if low.starts_with("error:") {
        (error, &line[6..])
    } else if low.starts_with("alarm:") {
        (alarm, &line[6..])
    } else {
        return line.to_owned();
    };
    let digits: String = rest.trim_start_matches(vecscribe_text::is_space).chars().take_while(char::is_ascii_digit).collect();
    match digits.parse().ok().and_then(table) {
        Some(meaning) => format!("{line} ({meaning})"),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_told_in_words() {
        assert_eq!(explain("error:9"), "error:9 (locked: the machine is in alarm or jogging)");
        assert_eq!(explain("ALARM:3"), "ALARM:3 (reset while moving, the position is lost)");
        assert_eq!(explain("error:77"), "error:77");
        assert_eq!(explain("ok"), "ok");
    }
}
