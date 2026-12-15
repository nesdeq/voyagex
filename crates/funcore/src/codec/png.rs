use alloc::vec::Vec;

use crate::codec::checksum::{adler32, crc32};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const BITS_PER_SAMPLE: u8 = 8;
const GRAYSCALE: u8 = 0;
/// The filter byte of a row that is kept as it is.
const NO_FILTER: u8 = 0;
/// The most bytes a stored DEFLATE block holds.
const STORED_MOST: usize = 0xFFFF;

/// A PNG file of a gray picture, one byte a pixel, its data stored without compression.
pub fn encode(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
    let mut rows = Vec::with_capacity((width + 1) * height);
    for row in pixels.chunks(width).take(height) {
        rows.push(NO_FILTER);
        rows.extend_from_slice(row);
    }
    let mut data = Vec::from([0x78, 0x01]);
    let mut blocks = rows.chunks(STORED_MOST).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend_from_slice(&(block.len() as u16).to_le_bytes());
        data.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        data.extend_from_slice(block);
    }
    data.extend_from_slice(&adler32(&rows).to_be_bytes());

    let mut header = Vec::new();
    header.extend_from_slice(&(width as u32).to_be_bytes());
    header.extend_from_slice(&(height as u32).to_be_bytes());
    header.extend_from_slice(&[BITS_PER_SAMPLE, GRAYSCALE, 0, 0, 0]);

    let mut file = Vec::from(SIGNATURE);
    for (kind, body) in [(b"IHDR", header.as_slice()), (b"IDAT", data.as_slice()), (b"IEND", &[])] {
        file.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let start = file.len();
        file.extend_from_slice(kind);
        file.extend_from_slice(body);
        file.extend_from_slice(&crc32(&file[start..]).to_be_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::bytes::be32;
    use crate::codec::inflate::unzlib;

    #[test]
    fn encoded_picture_reads_back() {
        let pixels: Vec<u8> = (0..6u8).map(|pixel| pixel * 40).collect();
        let file = encode(3, 2, &pixels);
        assert_eq!(file[..8], SIGNATURE, "the signature every PNG opens with");
        assert_eq!((be32(&file, 8), &file[12..16]), (Some(13), &b"IHDR"[..]), "the header chunk comes first");
        assert_eq!((be32(&file, 16), be32(&file, 20)), (Some(3), Some(2)), "width and height");
        assert_eq!(be32(&file, 29), Some(crc32(&file[12..29])), "a chunk's sum covers its kind and body");
        let length = be32(&file, 33).expect("the data chunk's length") as usize;
        assert_eq!(&file[37..41], b"IDAT", "the data chunk follows");
        let rows = unzlib(&file[41..41 + length]).expect("a zlib stream");
        assert_eq!(rows, [0, 0, 40, 80, 0, 120, 160, 200], "each row behind its filter byte");
        assert_eq!(&file[file.len() - 8..file.len() - 4], b"IEND", "the end chunk closes the file");
    }

    #[test]
    fn long_data_is_split_into_blocks() {
        let pixels = alloc::vec![7u8; 300 * 300];
        let file = encode(300, 300, &pixels);
        let length = be32(&file, 33).expect("the data chunk's length") as usize;
        let rows = unzlib(&file[41..41 + length]).expect("a zlib stream of two stored blocks");
        assert_eq!(rows.len(), 301 * 300, "every row with its filter byte");
    }
}
