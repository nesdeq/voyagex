use std::path::Path;
use std::{fs, io};

use crate::port::Port;

/// The bytes of a file one command line carries: 48 KiB make 64 KiB of base64, under the 128 KiB Linux allows an argument.
const CHUNK: usize = 48 * 1024;

/// Writes the local file to the Kindle beside its place, checks it there and moves it into its place.
pub fn push(port: &mut Port, local: &Path, remote: &str) -> io::Result<()> {
    let bytes = fs::read(local)?;
    let staged = format!("{remote}.new");
    port.shell(&format!(": > {staged}"))?;
    for chunk in bytes.chunks(CHUNK) {
        port.shell(&format!("echo {} | base64 -d >> {staged}", base64(chunk)))?;
    }
    let sum = port.shell(&format!("cksum < {staged}"))?;
    if sum != [format!("{} {}", cksum(&bytes), bytes.len())] {
        return Err(io::Error::other(format!("{remote}: arrived as {sum:?}")));
    }
    port.shell(&format!("mv -f {staged} {remote} && sync")).map(drop)
}

/// RFC 4648 base64 with padding, which the Kindle's `base64 -d` reads.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let word = group.iter().fold(0u32, |word, byte| word << 8 | u32::from(*byte)) << (8 * (3 - group.len()));
        for place in 0..4 {
            let sextet = (word >> (18 - 6 * place)) & 0x3F;
            text.push(if place <= group.len() { char::from(ALPHABET[sextet as usize]) } else { '=' });
        }
    }
    text
}

/// The CRC of POSIX `cksum`, which the Kindle's `cksum` prints.
fn cksum(bytes: &[u8]) -> u32 {
    let feed = |crc: u32, byte: u8| {
        (0..8).fold(crc ^ u32::from(byte) << 24, |crc, _| match crc & 0x8000_0000 {
            0 => crc << 1,
            _ => crc << 1 ^ 0x04C1_1DB7,
        })
    };
    let length = bytes.len().to_le_bytes();
    let length = &length[..length.len() - bytes.len().leading_zeros() as usize / 8];
    !bytes.iter().chain(length).fold(0, |crc, byte| feed(crc, *byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_of_rfc_4648() {
        let vectors =
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("foobar", "Zm9vYmFy")];
        for (plain, encoded) in vectors {
            assert_eq!(base64(plain.as_bytes()), encoded, "RFC 4648 section 10 gives this for {plain:?}");
        }
    }

    #[test]
    fn cksum_of_posix() {
        assert_eq!(cksum(b"123456789"), 930766865, "what cksum prints for these nine bytes");
        assert_eq!(cksum(b""), 4294967295, "what cksum prints for no bytes");
    }
}
