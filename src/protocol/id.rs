use rand::RngCore;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

const ID_CLIENT_PART: &[u8; 8] = b"-BM0001-";

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Id(pub [u8; 20]);

impl Id {
    pub const ZERO: Id = Id([0u8; 20]);

    pub fn random() -> Self {
        let mut bytes = [0u8; 20];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        Id(bytes)
    }

    pub fn random_with_client_suffix() -> Self {
        let mut id = Self::random();
        let start = 20 - ID_CLIENT_PART.len();
        id.0[start..].copy_from_slice(ID_CLIENT_PART);
        id
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0u8; 20]
    }

    pub fn get_bit(&self, index: usize) -> bool {
        (self.0[index / 8] >> (7 - (index % 8))) & 1 == 1
    }

    pub fn bytes(&self) -> &[u8; 20] {
        &self.0
    }

    pub fn from_raw_string(value: &str) -> Result<Self, IdError> {
        let bytes = value.as_bytes();
        if bytes.len() != 20 {
            return Err(IdError::InvalidLength(bytes.len()));
        }
        let mut id = [0u8; 20];
        id.copy_from_slice(bytes);
        Ok(Id(id))
    }

    pub fn from_byte_slice(bytes: &[u8]) -> Result<Self, IdError> {
        if bytes.len() != 20 {
            return Err(IdError::InvalidLength(bytes.len()));
        }
        let mut id = [0u8; 20];
        id.copy_from_slice(bytes);
        Ok(Id(id))
    }

    pub fn xor(&self, other: &Id) -> Id {
        let mut out = [0u8; 20];
        for i in 0..20 {
            out[i] = self.0[i] ^ other.0[i];
        }
        Id(out)
    }

    /// Returns a deterministic virtual ID sharing the top `prefix_bits` (0..=160)
    /// from `target` and keeping the remaining lower bits from `self`.
    pub fn with_prefix_from(&self, target: Id, prefix_bits: u8) -> Id {
        let bits = (prefix_bits as usize).min(160);
        if bits == 0 {
            return *self;
        }
        let mut out = self.0;
        let full_bytes = bits / 8;
        let rem_bits = bits % 8;
        out[..full_bytes].copy_from_slice(&target.0[..full_bytes]);
        if rem_bits > 0 && full_bytes < 20 {
            let mask = 0xffu8 << (8 - rem_bits);
            out[full_bytes] = (target.0[full_bytes] & mask) | (out[full_bytes] & !mask);
        }
        Id(out)
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("invalid id length: {0}")]
    InvalidLength(usize),
    #[error("invalid hex id: {0}")]
    InvalidHex(String),
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for Id {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.strip_prefix("0x").unwrap_or(s);
        let bytes = hex::decode(trimmed).map_err(|e| IdError::InvalidHex(e.to_string()))?;
        Self::from_byte_slice(&bytes)
    }
}

impl AsRef<[u8]> for Id {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl From<[u8; 20]> for Id {
    fn from(value: [u8; 20]) -> Self {
        Id(value)
    }
}

impl Serialize for Id {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Id::from_str(&s).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_hex() {
        let id = Id::from_str("0x000102030405060708090a0b0c0d0e0f10111213").unwrap();
        assert_eq!(id.to_hex(), "000102030405060708090a0b0c0d0e0f10111213");
        assert_eq!(id.to_string(), "000102030405060708090a0b0c0d0e0f10111213");
    }

    #[test]
    fn rejects_wrong_length() {
        assert!(Id::from_str("00").is_err());
        assert!(Id::from_raw_string("short").is_err());
    }

    #[test]
    fn random_with_client_suffix_has_suffix() {
        let id = Id::random_with_client_suffix();
        assert_eq!(&id.0[12..], ID_CLIENT_PART);
    }

    #[test]
    fn serde_json_roundtrip() {
        let id = Id::random();
        let json = serde_json::to_string(&id).unwrap();
        let back: Id = serde_json::from_str(&json).unwrap();
        assert_eq!(id, back);
    }

    #[test]
    fn with_prefix_from_copies_exact_bit_prefix() {
        let base = Id([0xAA; 20]);
        let target = Id([0x55; 20]);
        assert_eq!(base.with_prefix_from(target, 0), base);
        assert_eq!(base.with_prefix_from(target, 160), target);
        let id4 = base.with_prefix_from(target, 4);
        assert_eq!(id4.0[0], 0x5A);
        assert_eq!(id4.0[1], 0xAA);
        let id12 = base.with_prefix_from(target, 12);
        assert_eq!(id12.0[0], 0x55);
        assert_eq!(id12.0[1], 0x5A);
        assert_eq!(id12.0[2], 0xAA);
        let id16 = base.with_prefix_from(target, 16);
        assert_eq!(&id16.0[..2], &[0x55, 0x55]);
        assert_eq!(&id16.0[2..], &[0xAA; 18]);
    }

    #[test]
    fn bit_access_matches_network_order() {
        let id = Id([
            0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
        ]);
        assert!(id.get_bit(0));
        assert!(!id.get_bit(1));
        assert!(id.get_bit(159));
    }
}
