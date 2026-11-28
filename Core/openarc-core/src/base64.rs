//! Base64 as Foundation writes and reads it: `Data.base64EncodedString()` with padding, `Data(base64Encoded:)`
//! without options, and the base64url form PKCE uses.

const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode_with(bytes: &[u8], alphabet: &[u8; 64], pad: bool) -> String {
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value =
            chunk.iter().enumerate().fold(0u32, |value, (index, byte)| value | u32::from(*byte) << (16 - 8 * index));
        for index in 0..=chunk.len() {
            output.push(char::from(alphabet[(value >> (18 - 6 * index) & 0x3F) as usize]));
        }
        if pad {
            for _ in chunk.len()..3 {
                output.push('=');
            }
        }
    }
    output
}

/// `Data.base64EncodedString()`.
pub fn encode(bytes: &[u8]) -> String {
    encode_with(bytes, STANDARD, true)
}

/// Base64url without padding.
pub fn encode_url_safe(bytes: &[u8]) -> String {
    encode_with(bytes, URL_SAFE, false)
}

fn value(byte: u8) -> Option<u32> {
    STANDARD.iter().position(|candidate| *candidate == byte).map(|index| index as u32)
}

/// `Data(base64Encoded:)`. Foundation takes any number of trailing `=` once the text before them fills its
/// last group, reads `====` and longer runs alone as one zero byte, and in a last group of four with `=` third
/// skips the middle byte. Bits past the last byte may be set.
pub fn decode(text: &str) -> Option<Vec<u8>> {
    let length = text.len();
    if length == 0 {
        return Some(Vec::new());
    }
    let data = text.trim_end_matches('=').as_bytes();
    if data.is_empty() {
        return (length >= 4).then(|| vec![0]);
    }
    if data.len().div_ceil(4) * 4 > length {
        return None;
    }
    let mut output = Vec::with_capacity(data.len() / 4 * 3 + 3);
    let groups = data.len().div_ceil(4);
    for (number, group) in data.chunks(4).enumerate() {
        if number + 1 < groups {
            let values = [value(group[0])?, value(group[1])?, value(group[2])?, value(group[3])?];
            output.push((values[0] << 2 | values[1] >> 4) as u8);
            output.push((values[1] << 4 | values[2] >> 2) as u8);
            output.push((values[2] << 6 | values[3]) as u8);
            continue;
        }
        if group.len() < 2 {
            return None;
        }
        let (first, second) = (value(group[0])?, value(group[1])?);
        output.push((first << 2 | second >> 4) as u8);
        let mut third = 0;
        if group.len() >= 3 && group[2] != b'=' {
            third = value(group[2])?;
            output.push((second << 4 | third >> 2) as u8);
        }
        if group.len() == 4 {
            output.push((third << 6 | value(group[3])?) as u8);
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for text in ["", "a", "ab", "abc", "abcd"] {
            assert_eq!(decode(&encode(text.as_bytes())).as_deref(), Some(text.as_bytes()));
        }
        assert_eq!(encode(b"ab"), "YWI=");
        assert_eq!(encode_url_safe(b"ab"), "YWI");
        assert_eq!(decode("YWI"), None);
        assert_eq!(decode("Y=I="), None);
        assert_eq!(decode("===="), Some(vec![0]));
        assert_eq!(decode("YW=j"), Some(vec![0x61, 0x23]));
        assert_eq!(decode("AAAA="), Some(vec![0, 0, 0]));
        assert_eq!(decode("QR=="), Some(vec![0x41]));
    }
}
