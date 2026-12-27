use alloc::vec;
use alloc::vec::Vec;

use crate::codec::bytes::be32;
use crate::codec::checksum::{adler32, crc32};
use crate::codec::inflate::unzlib;
use crate::codec::{self, Flaw, HELD_MOST};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const BITS_PER_SAMPLE: u8 = 8;
const GRAYSCALE: u8 = 0;
const COLOUR: u8 = 2;
const PALETTE: u8 = 3;
const GRAY_ALPHA: u8 = 4;
const COLOUR_ALPHA: u8 = 6;
/// The seven passes of an interlaced picture: the pixel each begins at and how far apart its pixels lie, across and down (PNG, 8.2).
const PASSES: [(usize, usize, usize, usize); 7] =
    [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];
/// The filter byte of a row that is kept as it is.
const NO_FILTER: u8 = 0;
/// The most bytes a stored DEFLATE block holds, and those that stand before them.
const STORED_MOST: usize = 0xFFFF;
const STORED_HEAD: usize = 5;
/// The bytes of a file but its stored blocks: the signature, the frames of three chunks, the header, and zlib's own.
const AROUND: usize = SIGNATURE.len() + 3 * 12 + 13 + 6;

/// A PNG file of a gray picture, one byte a pixel, its data stored without compression.
pub fn encode(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
    let rows = || pixels.chunks(width).take(height);
    let mut left: usize = rows().map(|row| 1 + row.len()).sum();
    // A picture may be as large as memory bears it twice, so the file is made in one piece.
    let mut file = Vec::with_capacity(AROUND + left + left.div_ceil(STORED_MOST) * STORED_HEAD);
    file.extend_from_slice(&SIGNATURE);
    chunk(&mut file, b"IHDR", |file| {
        file.extend_from_slice(&(width as u32).to_be_bytes());
        file.extend_from_slice(&(height as u32).to_be_bytes());
        file.extend_from_slice(&[BITS_PER_SAMPLE, GRAYSCALE, 0, 0, 0]);
    });
    chunk(&mut file, b"IDAT", |file| {
        file.extend_from_slice(&[0x78, 0x01]);
        let mut room = 0;
        for mut part in rows().flat_map(|row| [&[NO_FILTER], row]) {
            while !part.is_empty() {
                if room == 0 {
                    room = left.min(STORED_MOST);
                    left -= room;
                    file.push(u8::from(left == 0));
                    file.extend_from_slice(&(room as u16).to_le_bytes());
                    file.extend_from_slice(&(!(room as u16)).to_le_bytes());
                }
                let (now, later) = part.split_at(part.len().min(room));
                file.extend_from_slice(now);
                room -= now.len();
                part = later;
            }
        }
        let sum = adler32(rows().flat_map(|row| [NO_FILTER].iter().chain(row)));
        file.extend_from_slice(&sum.to_be_bytes());
    });
    chunk(&mut file, b"IEND", |_| {});
    file
}

/// Adds a chunk to a file, whose body is written in its place.
fn chunk(file: &mut Vec<u8>, kind: &[u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let start = file.len();
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(kind);
    body(file);
    let length = (file.len() - start - 8) as u32;
    file[start..start + 4].copy_from_slice(&length.to_be_bytes());
    let sum = crc32(&file[start + 4..]);
    file.extend_from_slice(&sum.to_be_bytes());
}

/// The light of a colour: the weights of JPEG's own (ITU-R BT.601), so that a picture is as gray from either kind of file.
pub fn luma(red: u8, green: u8, blue: u8) -> u8 {
    ((77 * u32::from(red) + 150 * u32::from(green) + 29 * u32::from(blue)) >> 8) as u8
}

/// A gray seen through its opacity on white.
fn on_white(gray: u8, opacity: u8) -> u8 {
    let (gray, opacity) = (u32::from(gray), u32::from(opacity));
    ((gray * opacity + 255 * (255 - opacity) + 127) / 255) as u8
}

/// The byte a filter foretells from its neighbours to the left, above, and above to the left (PNG, 9.4).
fn paeth(left: u8, above: u8, corner: u8) -> u8 {
    let (a, b, c) = (i16::from(left), i16::from(above), i16::from(corner));
    let guess = a + b - c;
    let (to_a, to_b, to_c) = ((guess - a).abs(), (guess - b).abs(), (guess - c).abs());
    if to_a <= to_b && to_a <= to_c {
        left
    } else if to_b <= to_c {
        above
    } else {
        corner
    }
}

/// Undoes a row's filter in place, from the row above it; `step` is the bytes of a pixel.
fn unfilter(filter: u8, row: &mut [u8], above: &[u8], step: usize) -> Result<(), Flaw> {
    if filter == NO_FILTER {
        return Ok(());
    }
    for at in 0..row.len() {
        let (left, corner) = if at >= step { (row[at - step], above[at - step]) } else { (0, 0) };
        let foretold = match filter {
            1 => left,
            2 => above[at],
            3 => ((u16::from(left) + u16::from(above[at])) / 2) as u8,
            4 => paeth(left, above[at], corner),
            _ => return Err(Flaw),
        };
        row[at] = row[at].wrapping_add(foretold);
    }
    Ok(())
}

/// The width and height a PNG file's header tells.
pub fn size(file: &[u8]) -> Option<(usize, usize)> {
    file.starts_with(&SIGNATURE).then_some((be32(file, 16)? as usize, be32(file, 20)? as usize))
}

/// A PNG file's picture in gray: its width, its height and its pixels, a byte each, black at 0, what is clear set on white.
pub fn decode(file: &[u8]) -> Result<(usize, usize, Vec<u8>), Flaw> {
    let mut rest = file.strip_prefix(&SIGNATURE).ok_or(Flaw)?;
    let (mut header, mut palette, mut opacities, mut data) = (None, Vec::new(), &[][..], Vec::new());
    while let Some(length) = be32(rest, 0) {
        let kind = rest.get(4..8).ok_or(Flaw)?;
        let body = rest.get(8..).and_then(|rest| rest.get(..length as usize)).ok_or(Flaw)?;
        match kind {
            b"IHDR" => header = Some(body),
            b"PLTE" => palette = body.as_chunks().0.iter().map(|&[red, green, blue]| luma(red, green, blue)).collect(),
            b"tRNS" => opacities = body,
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        rest = rest.get(8 + body.len() + 4..).ok_or(Flaw)?;
    }
    let header = header.ok_or(Flaw)?;
    let &[_, _, _, _, _, _, _, _, depth, kind, 0, 0, interlace] = header else { return Err(Flaw) };
    let (width, height) = (be32(header, 0).ok_or(Flaw)? as usize, be32(header, 4).ok_or(Flaw)? as usize);
    let count = codec::pixels(width, height).ok_or(Flaw)?;
    let depth = usize::from(depth);
    let samples = match (kind, depth) {
        (GRAYSCALE, 1 | 2 | 4 | 8 | 16) | (PALETTE, 1 | 2 | 4 | 8) => 1,
        (GRAY_ALPHA, 8 | 16) => 2,
        (COLOUR, 8 | 16) => 3,
        (COLOUR_ALPHA, 8 | 16) => 4,
        _ => return Err(Flaw),
    };
    let passes: &[(usize, usize, usize, usize)] = match interlace {
        0 => &[(0, 0, 1, 1)],
        1 => &PASSES,
        _ => return Err(Flaw),
    };
    // The pixels a pass holds across and down, and the bytes of one of its rows.
    let extent = |(left, top, across, down): (usize, usize, usize, usize)| {
        let (wide, high) = (width.saturating_sub(left).div_ceil(across), height.saturating_sub(top).div_ceil(down));
        (wide, high, (wide as u64 * (samples * depth) as u64).div_ceil(8))
    };
    let needed: u64 = passes
        .iter()
        .map(|pass| extent(*pass))
        .filter(|(wide, _, _)| *wide > 0)
        .map(|(_, high, bytes)| high as u64 * (1 + bytes))
        .sum();
    // A header may claim any size: the rows it claims are all there, and no more than as much again after them, or it is no picture.
    let rows = unzlib(&data, (2 * needed).min(HELD_MOST as u64) as usize)?;
    if (rows.len() as u64) < needed {
        return Err(Flaw);
    }
    // One sample of a row, by its place among the row's samples; of 16 bits the higher eight.
    let sample = |row: &[u8], place: usize| match depth {
        8 => row[place],
        16 => row[2 * place],
        _ => {
            let bit = place * depth;
            row[bit / 8] >> (8 - depth - bit % 8) & ((1 << depth) - 1)
        }
    };
    // The samples of the one colour that is clear, where pixels have no opacity of their own (PNG, 11.3.1.1).
    let most = u16::MAX >> (16 - depth);
    let clear: Vec<u16> = opacities.as_chunks().0.iter().map(|sample| u16::from_be_bytes(*sample) & most).collect();
    let is_clear = |row: &[u8], pixel: usize| {
        let whole = |place: usize| match depth {
            16 => u16::from_be_bytes([row[2 * place], row[2 * place + 1]]),
            _ => u16::from(sample(row, place)),
        };
        !clear.is_empty() && (pixel * samples..).take(samples).map(whole).eq(clear.iter().copied())
    };
    let gray = |row: &[u8], pixel: usize| {
        let at = |channel: usize| sample(row, pixel * samples + channel);
        match kind {
            GRAYSCALE | COLOUR if is_clear(row, pixel) => u8::MAX,
            GRAYSCALE if depth < 8 => (u32::from(at(0)) * 255 / ((1 << depth) - 1)) as u8,
            GRAYSCALE => at(0),
            PALETTE => {
                let entry = usize::from(at(0));
                on_white(palette.get(entry).copied().unwrap_or(0), opacities.get(entry).copied().unwrap_or(u8::MAX))
            }
            GRAY_ALPHA => on_white(at(0), at(1)),
            COLOUR => luma(at(0), at(1), at(2)),
            _ => on_white(luma(at(0), at(1), at(2)), at(3)),
        }
    };
    let mut pixels = vec![0; count];
    let step = (samples * depth).div_ceil(8);
    let mut coded = rows.as_slice();
    for pass in passes {
        let (wide, high, bytes) = extent(*pass);
        let bytes = bytes as usize;
        let mut above = vec![0; bytes];
        for line in 0..if wide > 0 { high } else { 0 } {
            let (filter, row) = coded[..1 + bytes].split_first().ok_or(Flaw)?;
            let mut row = row.to_vec();
            unfilter(*filter, &mut row, &above, step)?;
            let (left, top, across, down) = *pass;
            let start = (top + line * down) * width + left;
            for pixel in 0..wide {
                pixels[start + pixel * across] = gray(&row, pixel);
            }
            (above, coded) = (row, &coded[1 + bytes..]);
        }
    }
    Ok((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_picture_reads_back() {
        let pixels: Vec<u8> = (0..6u8).map(|pixel| pixel * 40).collect();
        let file = encode(3, 2, &pixels);
        assert_eq!(file[..8], SIGNATURE, "the signature every PNG opens with");
        assert_eq!((be32(&file, 8), &file[12..16]), (Some(13), &b"IHDR"[..]), "the header chunk comes first");
        assert_eq!((size(&file), size(b"GIF89a")), (Some((3, 2)), None), "width and height");
        assert_eq!(be32(&file, 29), Some(crc32(&file[12..29])), "a chunk's sum covers its kind and body");
        let length = be32(&file, 33).expect("the data chunk's length") as usize;
        assert_eq!(&file[37..41], b"IDAT", "the data chunk follows");
        let rows = unzlib(&file[41..41 + length], HELD_MOST).expect("a zlib stream");
        assert_eq!(rows, [0, 0, 40, 80, 0, 120, 160, 200], "each row behind its filter byte");
        assert_eq!(&file[file.len() - 8..file.len() - 4], b"IEND", "the end chunk closes the file");
    }

    #[test]
    fn long_data_is_split_into_blocks() {
        let pixels = alloc::vec![7u8; 300 * 300];
        let file = encode(300, 300, &pixels);
        let length = be32(&file, 33).expect("the data chunk's length") as usize;
        let rows = unzlib(&file[41..41 + length], HELD_MOST).expect("a zlib stream of two stored blocks");
        assert_eq!(rows.len(), 301 * 300, "every row with its filter byte");
        assert_eq!(decode(&file), Ok((300, 300, pixels)), "and the picture reads back");
    }

    macro_rules! picture {
        ($name:literal) => {
            (
                $name,
                include_bytes!(concat!("../../assets/pictures/", $name, ".png")),
                include_bytes!(concat!("../../assets/pictures/", $name, ".gray")),
            )
        };
    }

    /// Pictures of 9 by 7 pixels whose rows use the five filters in turn, each with the gray it stands for.
    const PICTURES: [(&str, &[u8], &[u8]); 5] = [
        picture!("colour"),
        picture!("colour_clear_16"),
        picture!("gray_clear"),
        picture!("gray_2"),
        picture!("palette_4"),
    ];

    #[test]
    fn every_kind_of_picture_is_read() {
        for (name, file, gray) in PICTURES {
            assert_eq!(decode(file), Ok((9, 7, gray.to_vec())), "{name}");
        }
    }

    #[test]
    fn one_colour_may_be_clear() {
        // One row of six bytes, read as the pixels of each kind and depth.
        let read = |kind: u8, depth: u8, clear: &[u8]| {
            let mut file = encode(6, 1, &[0, 0, 0, 100, 0, 1]);
            let pixels = 48 / (depth * if kind == COLOUR { 3 } else { 1 });
            (file[19], file[24], file[25]) = (pixels, depth, kind);
            let (header, rest) = file.split_at(33);
            let mut keyed = header.to_vec();
            chunk(&mut keyed, b"tRNS", |file| file.extend_from_slice(clear));
            decode(&[&keyed, rest].concat()).map(|(_, _, pixels)| pixels)
        };
        assert_eq!(read(GRAYSCALE, 8, &[0, 0]), Ok(vec![255, 255, 255, 100, 255, 1]));
        assert_eq!(
            read(GRAYSCALE, 8, &[9, 100]),
            Ok(vec![0, 0, 0, 255, 0, 1]),
            "the bits above a sample's say nothing"
        );
        assert_eq!(read(GRAYSCALE, 16, &[0, 1]), Ok(vec![0, 0, 255]), "all 16 bits count");
        assert_eq!(read(GRAYSCALE, 4, &[0, 6]).map(|pixels| pixels[6..8].to_vec()), Ok(vec![255, 68]));
        assert_eq!(read(COLOUR, 8, &[0; 6]), Ok(vec![255, luma(100, 0, 1)]));
        assert_eq!(read(COLOUR, 16, &[0, 0, 0, 100, 0, 1]), Ok(vec![255]));
        assert_eq!(read(COLOUR, 8, &[0, 0]), Ok(vec![0, luma(100, 0, 1)]), "one sample names no colour of three");
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        let (_, file, _) = PICTURES[0];
        assert_eq!(decode(b"not a picture"), Err(Flaw), "another kind of file");
        assert_eq!(decode(&file[..file.len() / 2]), Err(Flaw), "a file cut short");
        let mut vast = file.to_vec();
        vast[16..24].fill(0x7F);
        assert_eq!(decode(&vast), Err(Flaw), "a header that claims more pixels than are held");
        vast[16..24].copy_from_slice(&[0, 0, 0, 9, 0, 0, 0, 8]);
        assert_eq!(decode(&vast), Err(Flaw), "a header that claims more rows than the file holds");
        let long = |height: usize| encode(1, height, &vec![0; height]);
        assert!(decode(&long(codec::SIDE_MOST)).is_ok(), "a side as long as any");
        assert_eq!(decode(&long(codec::SIDE_MOST + 1)), Err(Flaw), "a side longer than a scale is reckoned for");
        let mut little = long(9);
        little[23] = 5;
        assert!(decode(&little).is_ok(), "a file may hold more rows than its header claims");
        little[23] = 4;
        assert_eq!(decode(&little), Err(Flaw), "but not more than twice as many");
        for (_, file, _) in PICTURES {
            let mut bent = file.to_vec();
            for at in 8..file.len() {
                bent[at] ^= 1 << (at % 8);
                let _ = decode(&bent);
                bent[at] ^= 1 << (at % 8);
            }
        }
    }
}
