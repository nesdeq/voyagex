use alloc::vec;
use alloc::vec::Vec;

use crate::codec::Flaw;
use crate::codec::checksum::{adler32, crc32};

const LONGEST_CODE: usize = 15;
const END_OF_BLOCK: u16 = 256;
const LENGTH_BASES: [u16; 29] =
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_EXTRA_BITS: [u32; 29] =
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCE_BASES: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA_BITS: [u32; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
/// The order a dynamic block lists the lengths of its code-length codes in.
const CODE_LENGTH_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// The bytes of a zlib stream (RFC 1950), checked against its Adler-32; one of more than `most` is refused.
pub fn unzlib(stream: &[u8], most: usize) -> Result<Vec<u8>, Flaw> {
    let [method, flags, body @ ..] = stream else { return Err(Flaw) };
    let has_dictionary = flags & 0x20 != 0;
    if method & 0x0F != 8 || (u16::from(*method) << 8 | u16::from(*flags)) % 31 != 0 || has_dictionary {
        return Err(Flaw);
    }
    let (bytes, used) = read(body, most)?;
    let sum = body.get(used..used + 4).ok_or(Flaw)?;
    (sum == adler32(&bytes).to_be_bytes()).then_some(bytes).ok_or(Flaw)
}

/// The bytes of a gzip file's one member (RFC 1952), checked against its CRC-32 and length; one of more than `most` is refused.
pub fn gunzip(file: &[u8], most: usize) -> Result<Vec<u8>, Flaw> {
    const HAS_HEADER_SUM: u8 = 0x02;
    const HAS_EXTRA: u8 = 0x04;
    const HAS_NAME: u8 = 0x08;
    const HAS_COMMENT: u8 = 0x10;
    let [0x1F, 0x8B, 8, flags, _, _, _, _, _, _, body @ ..] = file else { return Err(Flaw) };
    let mut rest = body;
    if flags & HAS_EXTRA != 0 {
        let [low, high, after @ ..] = rest else { return Err(Flaw) };
        rest = after.get(usize::from(u16::from_le_bytes([*low, *high]))..).ok_or(Flaw)?;
    }
    for text in [HAS_NAME, HAS_COMMENT] {
        if flags & text != 0 {
            let end = rest.iter().position(|byte| *byte == 0).ok_or(Flaw)?;
            rest = &rest[end + 1..];
        }
    }
    if flags & HAS_HEADER_SUM != 0 {
        rest = rest.get(2..).ok_or(Flaw)?;
    }
    let (bytes, used) = read(rest, most)?;
    let trailer = rest.get(used..used + 8).ok_or(Flaw)?;
    let is_whole = trailer[..4] == crc32(&bytes).to_le_bytes() && trailer[4..] == (bytes.len() as u32).to_le_bytes();
    is_whole.then_some(bytes).ok_or(Flaw)
}

/// The bytes of a DEFLATE stream (RFC 1951), at most so many, and how many bytes of the stream they took.
fn read(stream: &[u8], most: usize) -> Result<(Vec<u8>, usize), Flaw> {
    let mut bits = Bits { bytes: stream, at: 0, held: 0, count: 0 };
    let mut bytes = Vec::new();
    let fixed = (Code::fixed_literals()?, Code::fixed_distances()?);
    loop {
        let is_last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => stored(&mut bits, &mut bytes)?,
            1 => coded(&mut bits, &mut bytes, &fixed.0, &fixed.1, most)?,
            2 => {
                let (literals, distances) = dynamic(&mut bits)?;
                coded(&mut bits, &mut bytes, &literals, &distances, most)?;
            }
            _ => return Err(Flaw),
        }
        if bytes.len() > most {
            return Err(Flaw);
        }
        if is_last {
            return Ok((bytes, bits.at));
        }
    }
}

/// The stream's bits, lowest bit of each byte first.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    held: u32,
    count: u32,
}

impl Bits<'_> {
    /// The next `count` bits, at most 16, the first read lowest.
    fn take(&mut self, count: u32) -> Result<u32, Flaw> {
        while self.count < count {
            self.held |= u32::from(*self.bytes.get(self.at).ok_or(Flaw)?) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let bits = self.held & ((1 << count) - 1);
        self.held >>= count;
        self.count -= count;
        Ok(bits)
    }
}

/// A canonical Huffman code: how many codes each length has, and the symbols in the order of their codes.
struct Code {
    counts: [u16; LONGEST_CODE + 1],
    symbols: Vec<u16>,
}

impl Code {
    fn new(lengths: &[u8]) -> Result<Self, Flaw> {
        let mut counts = [0u16; LONGEST_CODE + 1];
        for length in lengths {
            counts[usize::from(*length)] += 1;
        }
        let mut free = 1i32;
        for count in &counts[1..] {
            free = (free << 1) - i32::from(*count);
            if free < 0 {
                return Err(Flaw);
            }
        }
        let mut next = [0u16; LONGEST_CODE + 2];
        for length in 1..=LONGEST_CODE {
            next[length + 1] = next[length] + counts[length];
        }
        let mut symbols = vec![0; lengths.len()];
        for (symbol, length) in lengths.iter().enumerate().filter(|(_, length)| **length != 0) {
            let place = &mut next[usize::from(*length)];
            symbols[usize::from(*place)] = symbol as u16;
            *place += 1;
        }
        Ok(Self { counts, symbols })
    }

    fn fixed_literals() -> Result<Self, Flaw> {
        let mut lengths = [8u8; 288];
        lengths[144..256].fill(9);
        lengths[256..280].fill(7);
        Self::new(&lengths)
    }

    fn fixed_distances() -> Result<Self, Flaw> {
        Self::new(&[5; 30])
    }

    fn decode(&self, bits: &mut Bits) -> Result<u16, Flaw> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for count in &self.counts[1..] {
            code |= bits.take(1)? as i32;
            let count = i32::from(*count);
            if code - count < first {
                return self.symbols.get((index + code - first) as usize).copied().ok_or(Flaw);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(Flaw)
    }
}

fn stored(bits: &mut Bits, bytes: &mut Vec<u8>) -> Result<(), Flaw> {
    bits.held = 0;
    bits.count = 0;
    let [low, high, not_low, not_high] = *bits.bytes.get(bits.at..bits.at + 4).ok_or(Flaw)? else { return Err(Flaw) };
    let length = u16::from_le_bytes([low, high]);
    if length != !u16::from_le_bytes([not_low, not_high]) {
        return Err(Flaw);
    }
    let start = bits.at + 4;
    bytes.extend_from_slice(bits.bytes.get(start..start + usize::from(length)).ok_or(Flaw)?);
    bits.at = start + usize::from(length);
    Ok(())
}

/// The two codes a dynamic block opens with.
fn dynamic(bits: &mut Bits) -> Result<(Code, Code), Flaw> {
    let literals = bits.take(5)? as usize + 257;
    let distances = bits.take(5)? as usize + 1;
    let orders = bits.take(4)? as usize + 4;
    if literals > 286 || distances > DISTANCE_BASES.len() {
        return Err(Flaw);
    }
    let mut order_lengths = [0u8; 19];
    for place in &CODE_LENGTH_ORDER[..orders] {
        order_lengths[*place] = bits.take(3)? as u8;
    }
    let order = Code::new(&order_lengths)?;
    let mut lengths = Vec::with_capacity(literals + distances);
    while lengths.len() < literals + distances {
        let (length, times) = match order.decode(bits)? {
            16 => (*lengths.last().ok_or(Flaw)?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length as u8, 1),
        };
        lengths.resize(lengths.len() + times as usize, length);
    }
    if lengths.len() > literals + distances || lengths[usize::from(END_OF_BLOCK)] == 0 {
        return Err(Flaw);
    }
    Ok((Code::new(&lengths[..literals])?, Code::new(&lengths[literals..])?))
}

/// One block of literals and of copies from what came before, until there are more than `most` bytes in all.
fn coded(bits: &mut Bits, bytes: &mut Vec<u8>, literals: &Code, distances: &Code, most: usize) -> Result<(), Flaw> {
    loop {
        if bytes.len() > most {
            return Err(Flaw);
        }
        let symbol = literals.decode(bits)?;
        if symbol < END_OF_BLOCK {
            bytes.push(symbol as u8);
        } else if symbol == END_OF_BLOCK {
            return Ok(());
        } else {
            let step = usize::from(symbol - END_OF_BLOCK - 1);
            let length = *LENGTH_BASES.get(step).ok_or(Flaw)? as usize + bits.take(LENGTH_EXTRA_BITS[step])? as usize;
            let step = usize::from(distances.decode(bits)?);
            let distance =
                *DISTANCE_BASES.get(step).ok_or(Flaw)? as usize + bits.take(DISTANCE_EXTRA_BITS[step])? as usize;
            let from = bytes.len().checked_sub(distance).ok_or(Flaw)?;
            for at in from..from + length {
                bytes.push(bytes[at]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHRASE: &[u8] = b"a rose is a rose is a rose is a rose, and the panel shows sixteen grays; ";
    const FIXED: [u8; 56] = [
        75, 84, 40, 202, 47, 78, 85, 200, 44, 86, 72, 196, 201, 210, 81, 72, 204, 75, 81, 40, 201, 72, 85, 40, 72, 204,
        75, 205, 81, 40, 206, 200, 47, 47, 86, 40, 206, 172, 40, 73, 77, 205, 83, 72, 47, 74, 172, 44, 182, 198, 163,
        125, 160, 12, 2, 0,
    ];
    const DYNAMIC: [u8; 368] = [
        29, 82, 9, 10, 196, 48, 8, 252, 138, 95, 19, 50, 160, 32, 10, 106, 254, 223, 73, 187, 219, 221, 54, 49, 206,
        37, 42, 20, 163, 23, 83, 83, 62, 107, 11, 213, 117, 31, 113, 7, 159, 183, 184, 203, 18, 141, 81, 172, 198, 150,
        173, 102, 69, 98, 92, 114, 86, 239, 102, 97, 71, 93, 23, 104, 222, 177, 13, 95, 231, 203, 85, 212, 101, 231,
        132, 176, 2, 230, 23, 17, 2, 94, 35, 72, 84, 2, 162, 237, 131, 198, 52, 76, 70, 247, 225, 195, 82, 114, 245,
        213, 217, 177, 183, 56, 128, 91, 44, 82, 7, 143, 110, 113, 237, 98, 189, 12, 202, 47, 63, 29, 36, 39, 126, 98,
        79, 138, 226, 40, 201, 194, 182, 251, 80, 197, 84, 193, 145, 151, 173, 111, 175, 53, 218, 184, 251, 122, 114,
        155, 68, 31, 212, 104, 70, 243, 212, 189, 36, 122, 184, 66, 55, 34, 99, 136, 127, 110, 78, 54, 214, 28, 244,
        73, 213, 186, 186, 237, 6, 228, 176, 77, 94, 181, 2, 54, 101, 249, 202, 222, 92, 19, 232, 212, 198, 33, 165,
        124, 166, 58, 61, 112, 242, 110, 55, 130, 202, 184, 211, 50, 74, 32, 54, 233, 156, 178, 160, 194, 75, 201, 116,
        187, 138, 167, 250, 193, 145, 117, 146, 230, 12, 88, 78, 47, 216, 65, 15, 200, 239, 200, 80, 60, 189, 163, 217,
        191, 114, 59, 212, 70, 141, 207, 254, 93, 180, 50, 50, 249, 37, 242, 214, 43, 121, 106, 147, 207, 151, 246,
        182, 81, 165, 20, 222, 47, 216, 136, 255, 164, 186, 57, 211, 54, 204, 132, 22, 63, 1, 40, 87, 129, 115, 42, 82,
        163, 208, 69, 0, 103, 190, 68, 99, 253, 207, 136, 179, 192, 144, 153, 245, 106, 207, 27, 160, 151, 1, 14, 185,
        140, 191, 80, 178, 246, 81, 152, 71, 202, 77, 139, 240, 188, 104, 33, 30, 111, 186, 149, 186, 103, 235, 144,
        153, 228, 179, 46, 154, 231, 77, 57, 26, 19, 36, 90, 26, 201, 232, 41, 164, 148, 40, 28, 22, 102, 223, 234,
        132, 53, 93, 89, 251, 0,
    ];
    const ZLIB: [u8; 15] = [120, 218, 43, 203, 175, 76, 76, 79, 173, 0, 0, 12, 51, 3, 4];
    const GZIP: [u8; 52] = [
        31, 139, 8, 8, 0, 0, 0, 0, 2, 255, 110, 97, 109, 101, 46, 116, 120, 116, 0, 43, 203, 175, 76, 76, 79, 173, 80,
        40, 74, 77, 76, 41, 86, 40, 201, 72, 85, 72, 75, 77, 77, 41, 6, 0, 222, 177, 130, 242, 23, 0, 0, 0,
    ];

    fn inflate(stream: &[u8]) -> Result<Vec<u8>, Flaw> {
        read(stream, usize::MAX).map(|(bytes, _)| bytes)
    }

    #[test]
    fn stored_block() {
        let plain = PHRASE.repeat(3);
        let mut stream = vec![1, 219, 0, 36, 255];
        stream.extend_from_slice(&plain);
        assert_eq!(inflate(&stream), Ok(plain), "a stored block is its bytes");
    }

    #[test]
    fn fixed_block() {
        assert_eq!(inflate(&FIXED), Ok(PHRASE.repeat(3)), "zlib's fixed-code stream of the phrase three times");
    }

    #[test]
    fn dynamic_block() {
        let alphabet = b"eeeeeeeetttttaaaaoooiinn ssshhrrdlu";
        let mut state = 1u64;
        let plain: Vec<u8> = (0..700)
            .map(|_| {
                state = (state * 1103515245 + 12345) % (1 << 31);
                alphabet[(state >> 16) as usize % alphabet.len()]
            })
            .collect();
        assert_eq!(inflate(&DYNAMIC), Ok(plain), "zlib's dynamic-code stream of 700 generated letters");
    }

    #[test]
    fn wrappers_check_their_sums() {
        assert_eq!(unzlib(&ZLIB, 7).as_deref(), Ok(&b"voyagex"[..]), "a zlib stream");
        assert_eq!(gunzip(&GZIP, 23).as_deref(), Ok(&b"voyagex reads the feeds"[..]), "a gzip file with a name");
        let mut bent = ZLIB;
        bent[14] ^= 1;
        assert_eq!(unzlib(&bent, 7), Err(Flaw), "a wrong Adler-32 is refused");
        let mut bent = GZIP;
        bent[44] ^= 1;
        assert_eq!(gunzip(&bent, 23), Err(Flaw), "a wrong CRC-32 is refused");
    }

    #[test]
    fn streams_that_unpack_to_too_much_refused() {
        assert_eq!((unzlib(&ZLIB, 6), gunzip(&GZIP, 22)), (Err(Flaw), Err(Flaw)), "a byte more than the most");
        assert_eq!(read(&[1, 3, 0, 252, 255, 1, 2, 3], 2), Err(Flaw), "a stored block too");
    }

    #[test]
    fn broken_streams_refused() {
        assert_eq!(inflate(&[]), Err(Flaw), "no bytes are no stream");
        assert_eq!(inflate(&[7]), Err(Flaw), "block type 3 does not exist");
        assert_eq!(inflate(&FIXED[..20]), Err(Flaw), "a stream that ends early");
        assert_eq!(inflate(&[1, 5, 0, 0, 0]), Err(Flaw), "a stored length that does not match its complement");
    }
}
