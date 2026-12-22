use crate::error::{CypherError, ErrorKind, NumberReason, Span};

/// Decode escape sequences from a string literal's content (already stripped of quotes).
pub fn decode_string_content(content: &str, span: Span) -> (String, Option<CypherError>) {
    let mut result = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => result.push('\\'),
                Some('\'') => result.push('\''),
                Some('"') => result.push('"'),
                Some('b') | Some('B') => result.push('\u{0008}'),
                Some('f') | Some('F') => result.push('\u{000C}'),
                Some('n') | Some('N') => result.push('\n'),
                Some('r') | Some('R') => result.push('\r'),
                Some('t') | Some('T') => result.push('\t'),
                Some('U') => {
                    // `\U` takes exactly 8 hex digits.
                    let hex: String = (0..8)
                        .map_while(|_| chars.next_if(char::is_ascii_hexdigit))
                        .collect();
                    let decoded = (hex.len() == 8)
                        .then(|| u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32))
                        .flatten();
                    match decoded {
                        Some(c) => result.push(c),
                        None => {
                            return (
                                result,
                                Some(CypherError {
                                    kind: ErrorKind::InvalidEscape {
                                        sequence: format!("\\U{hex}"),
                                    },
                                    span,
                                    source_label: None,
                                    notes: Vec::new(),
                                    source: None,
                                }),
                            );
                        }
                    }
                }
                Some('u') => {
                    // `\u` takes exactly 4 hex digits, so `\u000A0041` is a
                    // newline followed by `0041`. A high surrogate followed
                    // by `\u` and a low one is a single character, as in
                    // Neo4j; a lone or reversed surrogate cannot be held by
                    // a Rust `String` and stays an `InvalidEscape` error.
                    let mut sequence = String::from("\\u");
                    let decoded = read_hex4(&mut chars, &mut sequence).and_then(|unit| {
                        if (0xD800..0xDC00).contains(&unit) {
                            let mut ahead = chars.clone();
                            if ahead.next() == Some('\\') && ahead.next() == Some('u') {
                                let low = read_hex4(&mut ahead, &mut String::new())?;
                                if (0xDC00..0xE000).contains(&low) {
                                    chars = ahead;
                                    let scalar = 0x10000 + ((unit - 0xD800) << 10) + (low - 0xDC00);
                                    return char::from_u32(scalar);
                                }
                            }
                            None
                        } else {
                            char::from_u32(unit)
                        }
                    });
                    match decoded {
                        Some(c) => result.push(c),
                        None => {
                            return (
                                result,
                                Some(CypherError {
                                    kind: ErrorKind::InvalidEscape { sequence },
                                    span,
                                    source_label: None,
                                    notes: Vec::new(),
                                    source: None,
                                }),
                            );
                        }
                    }
                }
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                }
                None => {
                    result.push('\\');
                }
            }
        } else {
            result.push(ch);
        }
    }
    (result, None)
}

/// Reads up to four hex digits into `text` and returns their value if there
/// are exactly four.
fn read_hex4(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    text: &mut String,
) -> Option<u32> {
    let hex: String = (0..4)
        .map_while(|_| chars.next_if(char::is_ascii_hexdigit))
        .collect();
    text.push_str(&hex);
    if hex.len() == 4 {
        u32::from_str_radix(&hex, 16).ok()
    } else {
        None
    }
}

/// Parse the magnitude of an integer literal: decimal, `0x` hexadecimal,
/// `0o` octal, or legacy leading-zero octal (`017`). Underscores between
/// digits (`1_000`, `0xFF_FF`) are separators and are skipped.
///
/// The magnitude may exceed `i64::MAX` by one so that `-9223372036854775808`
/// can be represented once the sign is applied.
pub fn parse_integer_magnitude(s: &str) -> Result<u64, NumberReason> {
    let s = s.trim();
    let (digits, radix) = if let Some(hex) = s.strip_prefix("0x").or(s.strip_prefix("0X")) {
        (hex, 16)
    } else if let Some(oct) = s.strip_prefix("0o").or(s.strip_prefix("0O")) {
        (oct, 8)
    } else if s.starts_with('0') && s.len() > 1 && s.chars().all(|c| c.is_ascii_digit() || c == '_')
    {
        (&s[1..], 8)
    } else {
        (s, 10)
    };
    // `from_str_radix` takes no separators, so the digits are summed here;
    // without an allocation, which keeps the Kani proofs below cheap.
    let mut value: u64 = 0;
    let mut any_digit = false;
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        let digit = c.to_digit(radix).ok_or(NumberReason::InvalidDigit)?;
        value = value
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(u64::from(digit)))
            .ok_or(NumberReason::Overflow)?;
        any_digit = true;
    }
    if any_digit {
        Ok(value)
    } else {
        Err(NumberReason::Empty)
    }
}

/// Parse an integer literal that fits an `i64`.
pub fn parse_integer(s: &str) -> Option<i64> {
    parse_integer_magnitude(s)
        .ok()
        .and_then(|m| i64::try_from(m).ok())
}

/// The text of a number literal without its `_` digit separators.
pub fn without_separators(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('_') {
        std::borrow::Cow::Owned(s.replace('_', ""))
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Parse a floating-point number from a string.
pub fn parse_double(s: &str) -> Option<f64> {
    let val = without_separators(s.trim()).parse::<f64>().ok()?;
    if val.is_nan() || val.is_infinite() {
        None
    } else {
        Some(val)
    }
}

/// Kani proof harnesses for the literal decoders.
///
/// Run them with `cargo kani` (`task verify`). Each harness checks every
/// input up to a fixed length, so the bounds keep the proofs fast; the fuzz
/// targets cover longer inputs.
#[cfg(kani)]
mod verification {
    use super::{parse_integer, parse_integer_magnitude};

    /// The longest integer literal that the integer proofs check, in bytes.
    const MAX_INTEGER_LEN: usize = 6;

    /// A symbolic ASCII string of at most `N` bytes, in `buf`.
    fn any_ascii<const N: usize>(buf: &mut [u8; N]) -> &str {
        *buf = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= N);
        let bytes = &buf[..len];
        kani::assume(bytes.iter().all(u8::is_ascii));
        std::str::from_utf8(bytes).expect("ASCII bytes are valid UTF-8")
    }

    /// `parse_integer_magnitude` does not panic on any input, also on the
    /// legacy octal form whose first byte it slices off.
    #[kani::proof]
    #[kani::unwind(8)]
    fn integer_magnitude_never_panics() {
        let mut buf = [0u8; MAX_INTEGER_LEN];
        let s = any_ascii(&mut buf);
        let _ = parse_integer_magnitude(s);
    }

    /// A decimal literal without a leading zero parses to the value that
    /// prints back as the same digits.
    #[kani::proof]
    #[kani::unwind(8)]
    fn decimal_magnitude_round_trips() {
        let mut buf = [0u8; MAX_INTEGER_LEN];
        let s = any_ascii(&mut buf);
        kani::assume(!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
        kani::assume(s == "0" || !s.starts_with('0'));

        let value = parse_integer_magnitude(s).expect("short decimal literals do not overflow");
        assert_eq!(value.to_string(), s);
    }

    /// `parse_integer` never gives a negative value: the sign is not part
    /// of the literal.
    #[kani::proof]
    #[kani::unwind(8)]
    fn integer_is_never_negative() {
        let mut buf = [0u8; MAX_INTEGER_LEN];
        let s = any_ascii(&mut buf);
        if let Some(value) = parse_integer(s) {
            assert!(value >= 0);
        }
    }
}
