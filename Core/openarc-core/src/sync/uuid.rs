//! Mutation identities: UUIDs as `UUID().uuidString` writes them and `UUID(uuidString:)` reads them.

/// Whether `text` is a UUID in its 36-character form, hex digits of either case.
pub fn is_valid(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// A random version 4 UUID in upper case.
pub fn random() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random source");
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_read_and_write_the_36_character_form() {
        assert!(is_valid("E621E1F8-C36C-495A-93FC-0C247A3E6E5F"));
        assert!(is_valid("e621e1f8-c36c-495a-93fc-0c247a3e6e5f"));
        assert!(!is_valid("E621E1F8C36C495A93FC0C247A3E6E5F"));
        assert!(!is_valid("E621E1F8-C36C-495A-93FC-0C247A3E6E5"));
        assert!(!is_valid("G621E1F8-C36C-495A-93FC-0C247A3E6E5F"));
        let id = random();
        assert!(is_valid(&id));
        assert_eq!(id, id.to_uppercase());
        assert_eq!(&id[14..15], "4");
    }
}
