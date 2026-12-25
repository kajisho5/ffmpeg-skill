//! Lengths of time as people write them, with their units.

/// The seconds in `1m30s`, `90 s`, `1.5min`, `500ms`, `1h 2m 3s`: every number with its unit, the larger
/// unit first and none twice. None for anything else, a number alone too.
pub fn with_units(text: &str) -> Option<f64> {
    let mut rest = text.trim();
    let mut total = 0.0;
    let mut last = f64::INFINITY;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
            .filter(|e| *e > 0)?;
        let number = rest[..end].replace(',', ".");
        if !number.ends_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        let number: f64 = number.parse().ok()?;
        rest = rest[end..].trim_start();
        let end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let of = match rest[..end].to_ascii_lowercase().as_str() {
            "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
            "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
            "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
            "ms" | "msec" => 0.001,
            _ => return None,
        };
        if of >= last {
            return None;
        }
        last = of;
        total += number * of;
        rest = rest[end..].trim_start();
    }
    last.is_finite().then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_with_units_is_read_as_it_is_said() {
        for (text, seconds) in [
            ("90s", 90.0),
            ("1.5 s", 1.5),
            ("1m30s", 90.0),
            ("1h 2m 3s", 3723.0),
            ("500ms", 0.5),
            ("2 min", 120.0),
            ("1,5s", 1.5),
            (".5s", 0.5),
            ("1s500ms", 1.5),
        ] {
            assert_eq!(with_units(text), Some(seconds), "{text}");
        }
        for text in [
            "", "90", "s", "1m30", "30s1m", "1s2s", "1x", "1..5s", "-3s", "5.s", "1:30s", "3dB",
        ] {
            assert_eq!(with_units(text), None, "{text}");
        }
    }
}
