//! Random (version 4) UUIDs, from the operating system's random generator
//! (through ring).
//! They identify UI contexts, message origins (XEP-0359 origin-id) and the
//! single-instance activation token.

use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Uuid([u8; 16]);

impl Uuid {
    pub fn new_v4() -> Self {
        let mut bytes = [0; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).expect("OS random generator");
        bytes[6] = (bytes[6] & 0x0f) | 0x40; // version 4
        bytes[8] = (bytes[8] & 0x3f) | 0x80; // RFC 4122 variant
        Self(bytes)
    }

    pub const fn nil() -> Self { Self([0; 16]) }

    #[cfg(test)]
    pub fn get_version_num(&self) -> usize { (self.0[6] >> 4) as usize }

    /// Parses the hyphenated form, e.g. `67e55044-10b1-426f-9247-bb680e5fe0c8`.
    pub fn parse_str(text: &str) -> Result<Self, ParseError> {
        let text = text.as_bytes();
        if text.len() != 36 || [8, 13, 18, 23].iter().any(|&i| text[i] != b'-') { return Err(ParseError); }
        let mut digits = text.iter().enumerate().filter(|&(i, _)| ![8, 13, 18, 23].contains(&i)).map(|(_, &b)| b);
        let mut bytes = [0; 16];
        for byte in &mut bytes {
            let mut next = || digits.next().and_then(|digit| (digit as char).to_digit(16)).ok_or(ParseError);
            *byte = (next()? << 4 | next()?) as u8;
        }
        Ok(Self(bytes))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError;

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str("invalid UUID") }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, byte) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) { f.write_str("-")?; }
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Display::fmt(self, f) }
}

#[cfg(test)]
mod tests {
    use super::Uuid;

    #[test]
    fn random_uuids_are_version_4_and_round_trip() {
        let id = Uuid::new_v4();
        let text = id.to_string();
        assert_eq!(text.len(), 36);
        assert_eq!(&text[14..15], "4");
        assert!(matches!(&text[19..20], "8" | "9" | "a" | "b"));
        assert_eq!(Uuid::parse_str(&text), Ok(id));
        assert_ne!(Uuid::new_v4(), id);
        assert_eq!(Uuid::parse_str("67e55044-10b1-426f-9247-bb680e5fe0c8").unwrap().to_string(), "67e55044-10b1-426f-9247-bb680e5fe0c8");
        assert_eq!(Uuid::nil().to_string(), "00000000-0000-0000-0000-000000000000");
        for bad in ["", "67e5504410b1426f9247bb680e5fe0c8", "67e55044-10b1-426f-9247-bb680e5fe0cg", "67e55044+10b1-426f-9247-bb680e5fe0c8"] {
            assert!(Uuid::parse_str(bad).is_err(), "{bad}");
        }
    }
}
