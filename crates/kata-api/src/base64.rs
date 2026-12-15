// SPDX-License-Identifier: AGPL-3.0-or-later
//! Standard base64, for bytes sent inside JSON: written with padding, and
//! read as the importer reads a data address (white space ignored, padding
//! optional).

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in base64, padded.
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The bytes `text` holds, or `None` if it isn't base64.
#[must_use]
pub fn decode(text: &str) -> Option<Vec<u8>> {
    // The importer's reader stops at the first `=`; here nothing but more
    // padding and spaces may follow it, so a damaged value is refused.
    if let Some(at) = text.find('=')
        && !text[at..].chars().all(|c| c == '=' || c.is_ascii_whitespace())
    {
        return None;
    }
    kata_import::convert::decode_base64(text)
}

/// For `#[serde(with = "crate::base64::serde")]`: bytes as a base64 string.
pub mod serde {
    use serde::{Deserialize, Deserializer, Serializer};

    /// # Errors
    /// The serialiser's own.
    pub fn serialize<S: Serializer>(bytes: &[u8], out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&super::encode(bytes))
    }

    /// # Errors
    /// Text that isn't base64.
    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Vec<u8>, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(input)?;
        super::decode(&text).ok_or_else(|| serde::de::Error::custom("bytes are sent as base64"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_but_padding_may_follow_the_padding() {
        assert_eq!(super::decode("aGVsbG8=!invalid"), None);
        assert_eq!(super::decode("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(super::decode("aGVsbG8"), Some(b"hello".to_vec()), "padding left out");
        assert_eq!(super::decode("aGVs\nbG8=\n"), Some(b"hello".to_vec()), "lines broken");
    }

    use super::*;

    #[test]
    fn encode_pads_and_decode_reads_it_back() {
        for (bytes, text) in [(&b""[..], ""), (b"h", "aA=="), (b"he", "aGU="), (b"hello", "aGVsbG8=")] {
            assert_eq!(encode(bytes), text);
            assert_eq!(decode(text).as_deref(), Some(bytes));
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&all)), Some(all));
    }
}
