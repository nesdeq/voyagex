/// The CRC-32 of gzip and PNG.
pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| match crc & 1 {
            0 => crc >> 1,
            _ => crc >> 1 ^ 0xEDB8_8320,
        })
    })
}

/// The Adler-32 of zlib; 64 bits hold its sums over as many bytes as a decoder holds, so that one division at the end does.
pub fn adler32<'a>(bytes: impl IntoIterator<Item = &'a u8>) -> u32 {
    const MODULUS: u64 = 65521;
    let (low, high) = bytes.into_iter().fold((1u64, 0u64), |(low, high), byte| {
        let low = low + u64::from(*byte);
        (low, high + low)
    });
    ((high % MODULUS) << 16 | (low % MODULUS)) as u32
}

/// The CRC that POSIX `cksum` prints.
pub fn cksum(bytes: &[u8]) -> u32 {
    let feed = |crc: u32, byte: u8| {
        (0..8).fold(crc ^ u32::from(byte) << 24, |crc, _| match crc & 0x8000_0000 {
            0 => crc << 1,
            _ => crc << 1 ^ 0x04C1_1DB7,
        })
    };
    let length = (bytes.len() as u64).to_le_bytes();
    let length = &length[..length.len() - (bytes.len() as u64).leading_zeros() as usize / 8];
    !bytes.iter().chain(length).fold(0, |crc, byte| feed(crc, *byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sums() {
        assert_eq!(crc32(b"123456789"), 3421780262, "the check value of CRC-32");
        assert_eq!(adler32(b"Wikipedia"), 300286872, "the worked example of Adler-32");
        assert_eq!(cksum(b"123456789"), 930766865, "what cksum prints for these nine bytes");
        assert_eq!(cksum(b""), 4294967295, "what cksum prints for no bytes");
    }
}
