//! The second device's QR code (docs/leyline/passport.md "Add a device"): the new PC shows its 6-digit pairing code
//! as before, and beside it a QR code of `LP1-<code>-<hint>`, where the hint is the first 8 letters of the new PC's
//! device id (base32 of sha256 of its device key, the peer id rule). The PC with the Passport takes either the six
//! digits typed or the QR's text ([`parse`]); with the text, the hint must also match the device that answered, so a
//! wrong PC on the network can't be confirmed by a scan. Short-lived: the code dies with the pairing (passport.rs
//! `PAIR_TTL`). Nothing secret is in it: the code only compares the two ends of the exchange.
//!
//! The picture is drawn by the page (ui/passport.js builds the SVG from [`grid`]'s rows, no HTML from here). The
//! encoder is Nayuki's QR Code generator (`qrcodegen`, MIT).

use serde_json::{json, Value};

pub const PREFIX: &str = "LP1-";
pub const HINT_LEN: usize = 8;

/// The new PC's device hint: the first [`HINT_LEN`] letters of its device id.
pub fn hint(device_hex: &str) -> String {
    crate::identity::peer_id(&crate::identity::unhex(device_hex).unwrap_or_default()).chars().take(HINT_LEN).collect()
}

/// What the QR code says.
pub fn payload(code: &str, device_hex: &str) -> String {
    format!("{PREFIX}{code}-{}", hint(device_hex))
}

/// The code typed or scanned: (six digits, the device hint if it came from the QR). None when it's neither.
pub fn parse(typed: &str) -> Option<(String, Option<String>)> {
    let t = typed.trim();
    if let Some(rest) = t.strip_prefix(PREFIX).or_else(|| t.strip_prefix("lp1-")) {
        let (code, h) = rest.split_once('-')?;
        let h = h.to_ascii_lowercase();
        if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) && h.len() == HINT_LEN && h.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b)) {
            return Some((code.to_string(), Some(h)));
        }
        return None;
    }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits.len() == 6 && t.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || c == '-')).then_some((digits, None))
}

/// The QR code's modules for `text`: `{size, rows}` with each row a string of '1' (dark) and '0', no border (the page
/// adds four modules of quiet zone).
pub fn grid(text: &str) -> Value {
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(q) = QrCode::encode_text(text, QrCodeEcc::Medium) else { return Value::Null };
    let n = q.size();
    let rows: Vec<String> = (0..n).map(|y| (0..n).map(|x| if q.get_module(x, y) { '1' } else { '0' }).collect()).collect();
    json!({"size": n, "rows": rows, "text": text})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_parse_and_grid() {
        let dev = "ab".repeat(32);
        let p = payload("042913", &dev);
        assert!(p.starts_with("LP1-042913-") && p.len() == 4 + 6 + 1 + HINT_LEN, "{p}");
        assert_eq!(parse(&p), Some(("042913".into(), Some(hint(&dev)))));
        // the six digits typed, with a space or a dash, still work
        assert_eq!(parse(" 042 913 "), Some(("042913".into(), None)));
        assert_eq!(parse("042-913"), Some(("042913".into(), None)));
        // anything else: refused
        for bad in ["", "12345", "1234567", "LP1-04291-abcdefgh", "LP1-042913-abc", "LP1-042913-ABCDEFG!", "abc123"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let g = grid(&p);
        let n = g["size"].as_u64().unwrap() as usize;
        assert!(n >= 21, "a version 1 code at least");
        let rows = g["rows"].as_array().unwrap();
        assert_eq!(rows.len(), n);
        assert!(rows.iter().all(|r| r.as_str().unwrap().len() == n));
        // the finder pattern's corner is dark, as in every QR code
        assert!(rows[0].as_str().unwrap().starts_with("1111111"));
        assert_eq!(g["text"], json!(p));
    }
}
