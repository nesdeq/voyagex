/// The little-endian `u16` at a place in the bytes, where they reach that far.
pub fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2)?.try_into().ok().map(u16::from_le_bytes)
}

/// The little-endian `u32` at a place in the bytes, where they reach that far.
pub fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4)?.try_into().ok().map(u32::from_le_bytes)
}

/// The big-endian `u16` at a place in the bytes, where they reach that far.
pub fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2)?.try_into().ok().map(u16::from_be_bytes)
}

/// The big-endian `u32` at a place in the bytes, where they reach that far.
pub fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4)?.try_into().ok().map(u32::from_be_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_orders_and_the_end() {
        let bytes = [1, 2, 3, 4, 5];
        assert_eq!(le16(&bytes, 1), Some(0x0302), "the low byte first");
        assert_eq!(be16(&bytes, 1), Some(0x0203), "the high byte first");
        assert_eq!(le32(&bytes, 1), Some(0x05040302), "four bytes, low first");
        assert_eq!(be32(&bytes, 0), Some(0x01020304), "four bytes, high first");
        assert_eq!(le32(&bytes, 2), None, "a read past the end is none");
    }
}
