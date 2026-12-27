//! Numbers as a server writes them in a chat line: "153", "1,234", and the short form some servers
//! use for big hits, "48.7K" or "1.2M".

/// The most one number is read as; a bigger one counts as this much.
pub const MOST: u32 = 2_000_000_000;

/// The number `text` writes, `None` when it is none. A fraction stands only before K, M, B or T.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn read(text: &str) -> Option<u32> {
    let scale = match text.chars().last()?.to_ascii_uppercase() {
        'K' => 1e3,
        'M' => 1e6,
        'B' => 1e9,
        'T' => 1e12,
        _ => 1.0,
    };
    let short = scale > 1.0;
    let digits = if short { &text[..text.len() - 1] } else { text };
    let (whole, part) = match digits.split_once('.') {
        Some((w, p)) if short => (w, p),
        Some(_) => return None,
        None => (digits, ""),
    };
    let whole = whole.replace(',', "");
    let number = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if (whole.is_empty() && part.is_empty()) || !number(&whole) || !number(part) {
        return None;
    }
    let value: f64 = format!("0{whole}.{part}0").parse().ok()?;
    Some((value * scale).round().min(f64::from(MOST)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_plain_with_commas_and_in_its_short_form() {
        for (text, n) in [
            ("0", 0),
            ("153", 153),
            ("1,234", 1_234),
            ("48.7K", 48_700),
            ("97k", 97_000),
            ("1.2M", 1_200_000),
            ("1,050.5K", 1_050_500),
            ("3B", MOST),
            ("9.9T", MOST),
        ] {
            assert_eq!(read(text), Some(n), "{text}");
        }
        for text in [
            "", "K", ".", ".K", "4.5", "-5", "5X", "1.2.3K", "five", "5é",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
