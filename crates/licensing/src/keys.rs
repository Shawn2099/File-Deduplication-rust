//! Licence keys: `CVCA-XXXX-XXXX-XXXX-XXXX`.
//!
//! After the `CVCA` prefix come 16 Crockford base32 characters (`0-9 A-Z` without `I L O U`).
//! The last one is a check character over the first 15: the sum of `(2 * position + 1) * value`
//! modulo 32 (odd weights, so each is invertible), written in the same alphabet. It catches
//! every single wrong character and almost every swap of two neighbours. Typed input is forgiving: case, spaces and dashes are
//! ignored and `O`, `I`, `L` are read as `0`, `1`, `1` (Crockford's rule).

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const PREFIX: &str = "CVCA";
const BODY_LEN: usize = 15;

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

fn check_value(values: &[u8]) -> u8 {
    let sum: u32 = values
        .iter()
        .enumerate()
        .map(|(i, v)| (2 * i as u32 + 1) * u32::from(*v))
        .sum();
    (sum % 32) as u8
}

fn format_key(values: &[u8; BODY_LEN]) -> String {
    let mut chars: Vec<char> = values
        .iter()
        .map(|v| ALPHABET[*v as usize] as char)
        .collect();
    chars.push(ALPHABET[check_value(values) as usize] as char);
    let groups: Vec<String> = chars.chunks(4).map(|c| c.iter().collect()).collect();
    format!("{PREFIX}-{}", groups.join("-"))
}

/// Builds a key from 15 random values (each taken modulo 32). Used by `keygen-cli new-key`.
pub fn make_key(random: [u8; BODY_LEN]) -> String {
    let mut values = random;
    for v in &mut values {
        *v %= 32;
    }
    format_key(&values)
}

/// The canonical `CVCA-XXXX-XXXX-XXXX-XXXX` form of a typed key, or `None` if it is not a
/// valid key (wrong length, unknown characters, or the check character does not match).
pub fn normalise_key(input: &str) -> Option<String> {
    let compact: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    let upper = compact.to_ascii_uppercase();
    let body = upper.strip_prefix(PREFIX)?;
    let values: Vec<u8> = body.chars().map(value_of).collect::<Option<_>>()?;
    if values.len() != BODY_LEN + 1 {
        return None;
    }
    let (payload, check) = values.split_at(BODY_LEN);
    if check_value(payload) != check[0] {
        return None;
    }
    let array: [u8; BODY_LEN] = payload.try_into().ok()?;
    Some(format_key(&array))
}

/// `****-****-****-1234`: only the last four characters are shown.
pub fn mask_key(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.len() < 4 {
        return "****-****-****-****".into();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("****-****-****-{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        make_key([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15])
    }

    #[test]
    fn made_keys_have_the_shape_and_validate() {
        let k = sample();
        assert_eq!(k.len(), 24);
        assert!(k.starts_with("CVCA-"));
        assert_eq!(normalise_key(&k).as_deref(), Some(k.as_str()));
    }

    #[test]
    fn typing_is_forgiving() {
        let k = sample();
        let loose = k.to_lowercase().replace('-', " ");
        assert_eq!(normalise_key(&loose).as_deref(), Some(k.as_str()));
        assert_eq!(
            normalise_key(&format!("  {k}\n")).as_deref(),
            Some(k.as_str())
        );
    }

    #[test]
    fn wrong_length_prefix_and_characters_are_rejected() {
        let k = sample();
        assert!(normalise_key("").is_none());
        assert!(normalise_key("CVCA-ABCD-1234").is_none());
        assert!(normalise_key(&k[..k.len() - 1]).is_none());
        assert!(normalise_key(&format!("{k}0")).is_none());
        assert!(normalise_key(&k.replacen("CVCA", "XXXX", 1)).is_none());
        // U is not in the alphabet.
        assert!(normalise_key("CVCA-UUUU-UUUU-UUUU-UUUU").is_none());
    }

    #[test]
    fn any_single_changed_character_fails_the_check() {
        let k = sample();
        let chars: Vec<char> = k.chars().collect();
        for (i, original) in chars.iter().enumerate() {
            if i < 5 || *original == '-' {
                continue;
            }
            for replacement in ALPHABET.iter().map(|b| *b as char) {
                if replacement == *original {
                    continue;
                }
                let mut changed = chars.clone();
                changed[i] = replacement;
                let text: String = changed.into_iter().collect();
                assert!(normalise_key(&text).is_none(), "{text}");
            }
        }
    }

    #[test]
    fn swapping_neighbours_fails_the_check() {
        let k = sample();
        let chars: Vec<char> = k.chars().collect();
        // Positions 6 and 7 are neighbours in the first group (index 5..9).
        let mut swapped = chars.clone();
        swapped.swap(6, 7);
        let text: String = swapped.into_iter().collect();
        assert_ne!(text, k);
        assert!(normalise_key(&text).is_none());
    }

    #[test]
    fn masking_shows_only_the_last_four() {
        assert_eq!(mask_key("CVCA-ABCD-EFGH-JKMN-PQRS"), "****-****-****-PQRS");
        assert_eq!(mask_key("x"), "****-****-****-****");
    }
}
