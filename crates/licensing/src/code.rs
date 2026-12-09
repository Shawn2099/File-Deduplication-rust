//! Text codes for the two activation files: the same bytes as the `.screq` request file and
//! the `.scresp` response file, written as `PREFIX-XXXXX-XXXXX-...` (Crockford base32 in
//! blocks of five) so they can be pasted into an email. A code carries no extra security: the
//! response inside is still signed and checked exactly as the file is.
//!
//! Reading is forgiving: case, spaces, line breaks and dashes are ignored, and `O`, `I`, `L`
//! are read as `0`, `1`, `1` (the same rule as licence keys).

/// Prefix of a request code (version 1).
pub const REQUEST_PREFIX: &str = "SCR1";
/// Prefix of an activation (response) code (version 1).
pub const RESPONSE_PREFIX: &str = "SCA1";

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const BLOCK: usize = 5;

fn value_of(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    };
    ALPHABET
        .iter()
        .position(|&a| a as char == c)
        .map(|p| p as u8)
}

/// `PREFIX-XXXXX-XXXXX-...` for `bytes`.
pub fn encode(prefix: &str, bytes: &[u8]) -> String {
    let mut chars: Vec<char> = Vec::with_capacity(bytes.len() * 8 / 5 + 1);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &b in bytes {
        acc = (acc << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            chars.push(ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
        acc &= (1 << bits) - 1;
    }
    if bits > 0 {
        chars.push(ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    let mut out = String::from(prefix);
    for block in chars.chunks(BLOCK) {
        out.push('-');
        out.extend(block);
    }
    out
}

/// True when `text` (ignoring whitespace, dashes and case) starts with `prefix`.
pub fn has_prefix(prefix: &str, text: &str) -> bool {
    compact(text).starts_with(prefix)
}

fn compact(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '\u{feff}')
        .collect::<String>()
        .to_ascii_uppercase()
}

/// The bytes inside a code, or `None` if it is not a whole, well-formed code with `prefix`.
pub fn decode(prefix: &str, text: &str) -> Option<Vec<u8>> {
    let compact = compact(text);
    let body = compact.strip_prefix(prefix)?;
    if body.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 5 / 8);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in body.chars() {
        acc = (acc << 5) | u32::from(value_of(c)?);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // Whatever is left over is padding: fewer than 5 bits, all zero.
    if bits >= 5 || acc != 0 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_length() {
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let code = encode("SCR1", &bytes);
            if len > 0 {
                assert_eq!(
                    decode("SCR1", &code).as_deref(),
                    Some(bytes.as_slice()),
                    "{len}"
                );
            }
        }
    }

    #[test]
    fn blocks_of_five_and_prefix() {
        let code = encode("SCA1", b"hello world");
        assert!(code.starts_with("SCA1-"));
        for block in code.split('-').skip(1) {
            assert!(block.len() <= 5);
        }
    }

    #[test]
    fn tolerates_whitespace_line_breaks_dashes_and_case() {
        let bytes = b"{\"a\": 1, \"b\": \"text\"}";
        let code = encode("SCR1", bytes);
        let messy = format!("  {}\r\n{}\n", code.to_lowercase().replace('-', " - "), "");
        assert_eq!(decode("SCR1", &messy).as_deref(), Some(&bytes[..]));
        let wrapped: String = code
            .chars()
            .enumerate()
            .flat_map(|(i, c)| if i % 12 == 11 { vec![c, '\n'] } else { vec![c] })
            .collect();
        assert_eq!(decode("SCR1", &wrapped).as_deref(), Some(&bytes[..]));
        assert_eq!(
            decode("SCR1", &code.replace('-', "")).as_deref(),
            Some(&bytes[..])
        );
    }

    #[test]
    fn wrong_prefix_bad_characters_and_bad_padding_are_refused() {
        let code = encode("SCR1", b"abcdef");
        assert!(decode("SCA1", &code).is_none());
        assert!(decode("SCR1", "SCR1-").is_none());
        assert!(decode("SCR1", &format!("{code}!")).is_none());
        assert!(decode("SCR1", &format!("{code}U")).is_none());
        // One extra character leaves 5+ spare bits.
        assert!(decode("SCR1", &format!("{code}0")).is_none());
    }

    #[test]
    fn a_truncated_or_altered_code_does_not_give_the_same_bytes() {
        let bytes = b"some signed response bytes, long enough to cut";
        let code = encode("SCA1", bytes);
        let cut = &code[..code.len() - 7];
        assert_ne!(decode("SCA1", cut).as_deref(), Some(&bytes[..]));
        let mut altered = code.clone().into_bytes();
        let i = altered.len() - 3;
        altered[i] = if altered[i] == b'Z' { b'Y' } else { b'Z' };
        let altered = String::from_utf8(altered).unwrap();
        assert_ne!(decode("SCA1", &altered).as_deref(), Some(&bytes[..]));
    }
}
