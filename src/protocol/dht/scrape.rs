use sha1::{Digest, Sha1};

pub const M: usize = 256 * 8;
pub const K: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrapeBloomFilter(pub [u8; 256]);

impl Default for ScrapeBloomFilter {
    fn default() -> Self {
        Self([0u8; 256])
    }
}

impl ScrapeBloomFilter {
    pub fn as_bytes(&self) -> &[u8; 256] {
        &self.0
    }

    pub fn from_bytes(bytes: [u8; 256]) -> Self {
        Self(bytes)
    }

    pub fn add_ip(&mut self, ip: &[u8]) {
        let mut hasher = Sha1::new();
        hasher.update(ip);
        let digest = hasher.finalize();
        self.add_k(u16::from_le_bytes([digest[0], digest[1]]) as usize);
        self.add_k(u16::from_le_bytes([digest[2], digest[3]]) as usize);
    }

    fn add_k(&mut self, index: usize) {
        let index = index % M;
        self.0[index / 8] |= 1 << (index % 8);
    }

    fn count_zeroes(&self) -> usize {
        self.0.iter().map(|b| 8 - b.count_ones() as usize).sum()
    }

    pub fn safe_approximated_size(&self) -> u32 {
        let set_bits = (M - self.count_zeroes()) as f64;
        let set_bits = set_bits.min((M - 1) as f64);
        let est = (-(M as f64) / K as f64 * (1.0 - set_bits / M as f64).ln() + 0.5).floor();
        if est.is_nan() || est <= 0.0 {
            return 0;
        }
        if est >= i32::MAX as f64 {
            return i32::MAX as u32;
        }
        est as u32
    }
    pub fn estimate_count(&self) -> f64 {
        let mut c = self.count_zeroes() as f64;
        if c < 1.0 {
            c = 1.0;
        } else if c > (M - 1) as f64 {
            c = (M - 1) as f64;
        }
        (c / M as f64).ln() / (K as f64 * (1.0 - 1.0 / M as f64).ln())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn matches_go_reference_vector() {
        let mut f = ScrapeBloomFilter::default();
        for i in 0..256u16 {
            let ip = Ipv4Addr::new(192, 0, 2, i as u8);
            f.add_ip(&ip.octets());
        }
        for i in 0..0x3e8u16 {
            let ip = Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, i);
            f.add_ip(&ip.octets());
        }

        let expected_hex = "F6C3F5EAA07FFD91BDE89F777F26FB2BFF37BDB8FB2BBAA2FD3DDDE7BACFFF75EE7CCBAEFE5EEDB1FBFAFF67F6ABFF5E43DDBCA3FD9B9FFDF4FFD3E9DFF12D1BDF59DB53DBE9FA5B7FF3B8FDFCDE1AFB8BEDD7BE2F3EE71EBBBFE93BCDEEFE148246C2BC5DBFF7E7EFDCF24FD8DC7ADFFD8FFFDFDDFFF7A4BBEEDF5CB95CE81FC7FCFF1FF4FFFFDFE5F7FDCBB7FD79B3FA1FC77BFE07FFF905B7B7FFC7FEFEFFE0B8370BB0CD3F5B7F2BD93FEB4386CFDD6F7FD5BFAF2E9EBFFFFEECD67ADBF7C67F17EFD5D75EBA6FFEBA7FFF47A91EB1BFBB53E8ABFB5762ABE8FF237279BFEFBFEEF5FFC5FEBFDFE5ADFFADFEE1FB737FFFFBFD9F6AEFFEEE76B6FD8F72EF";
        assert_eq!(expected_hex.len(), 512);
        let expected = hex::decode(expected_hex).unwrap();
        assert_eq!(&f.0[..], &expected[..]);

        let est = (f.estimate_count() * 10_000.0).floor() / 10_000.0;
        assert!((est - 1224.9308).abs() < 0.0002, "got {est}");
    }

    #[test]
    fn empty_filter_estimate_zero() {
        let f = ScrapeBloomFilter::default();
        assert_eq!(f.estimate_count().floor() as i64, 0);
    }
}
