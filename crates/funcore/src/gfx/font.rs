use alloc::vec::Vec;

use crate::codec::bytes::{le16, le32};
use crate::gfx::Rect;
use crate::gfx::picture::{Picture, Shape};

const MAGIC: &[u8; 4] = b"VXF2";
/// The magic, the em, and how many glyphs and kerning pairs follow.
const HEADER_BYTES: usize = 14;
const GLYPH_BYTES: usize = 20;
const KERN_BYTES: usize = 12;

/// A pixel in the units pen positions and advances are kept in.
pub const PIXEL: i32 = 64;
/// The line of the box that stands for a missing character is this part of the em, about a text face's stem.
const BOX_LINES_PER_EM: i32 = 12;

/// A face rasterized at one size: for each character its glyph, and for pairs of them how much closer they stand.
#[derive(Clone, Copy)]
pub struct Strike<'a> {
    em: u16,
    glyphs: &'a [u8],
    kerns: &'a [u8],
    cover: &'a [u8],
    /// The file of the strike that gives the characters this one lacks.
    spare: Option<&'a [u8]>,
}

/// A character's picture and place: where its shape lies from the pen on the baseline, and how far the pen moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph<'a> {
    /// In 64ths of a pixel.
    pub advance: i32,
    pub left: i32,
    /// From the baseline up to the shape's first row.
    pub top: i32,
    pub shape: Shape<'a>,
}

/// A glyph on its way into a strike's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub character: char,
    pub advance: i32,
    pub left: i16,
    pub top: i16,
    pub width: u16,
    pub height: u16,
    pub cover: Vec<u8>,
}

/// A strike's file: the size in pixels, the glyphs in the order of their characters, the kerning pairs in the order of theirs.
pub fn write(em: u16, glyphs: &[Drawn], kerns: &[(char, char, i32)]) -> Vec<u8> {
    let mut file = Vec::new();
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&em.to_le_bytes());
    file.extend_from_slice(&(glyphs.len() as u32).to_le_bytes());
    file.extend_from_slice(&(kerns.len() as u32).to_le_bytes());
    let mut offset = 0u32;
    for glyph in glyphs {
        file.extend_from_slice(&u32::from(glyph.character).to_le_bytes());
        file.extend_from_slice(&glyph.advance.to_le_bytes());
        file.extend_from_slice(&glyph.left.to_le_bytes());
        file.extend_from_slice(&glyph.top.to_le_bytes());
        file.extend_from_slice(&glyph.width.to_le_bytes());
        file.extend_from_slice(&glyph.height.to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += glyph.cover.len() as u32;
    }
    for (left, right, adjust) in kerns {
        file.extend_from_slice(&u32::from(*left).to_le_bytes());
        file.extend_from_slice(&u32::from(*right).to_le_bytes());
        file.extend_from_slice(&adjust.to_le_bytes());
    }
    for glyph in glyphs {
        file.extend_from_slice(&glyph.cover);
    }
    file
}

impl<'a> Strike<'a> {
    pub fn read(file: &'a [u8]) -> Option<Self> {
        if file.get(..MAGIC.len())? != MAGIC {
            return None;
        }
        let glyphs_end = HEADER_BYTES + le32(file, 6)? as usize * GLYPH_BYTES;
        let kerns_end = glyphs_end + le32(file, 10)? as usize * KERN_BYTES;
        Some(Self {
            em: le16(file, 4)?,
            glyphs: file.get(HEADER_BYTES..glyphs_end)?,
            kerns: file.get(glyphs_end..kerns_end)?,
            cover: file.get(kerns_end..)?,
            spare: None,
        })
    }

    /// The strike with another's file to take the characters from that it lacks.
    pub fn with_spare(self, spare: Option<&'a [u8]>) -> Self {
        Self { spare, ..self }
    }

    /// The size the face is set at: the height of its em in pixels.
    pub fn em(&self) -> i32 {
        i32::from(self.em)
    }

    pub fn glyph(&self, character: char) -> Option<Glyph<'a>> {
        self.held(character).or_else(|| Self::read(self.spare?)?.held(character))
    }

    /// The glyph of a character that the strike itself has.
    fn held(&self, character: char) -> Option<Glyph<'a>> {
        let sought = u32::from(character);
        let count = self.glyphs.len() / GLYPH_BYTES;
        let at = partition(count, |index| le32(self.glyphs, index * GLYPH_BYTES).is_some_and(|code| code < sought));
        let record = self.glyphs.get(at * GLYPH_BYTES..(at + 1) * GLYPH_BYTES)?;
        if le32(record, 0)? != sought {
            return None;
        }
        let (width, height) = (usize::from(le16(record, 12)?), usize::from(le16(record, 14)?));
        let start = le32(record, 16)? as usize;
        Some(Glyph {
            advance: le32(record, 4)? as i32,
            left: i32::from(le16(record, 8)? as i16),
            top: i32::from(le16(record, 10)? as i16),
            shape: Shape { width, height, cover: self.cover.get(start..start + Shape::row_bytes(width) * height)? },
        })
    }

    /// How far, in 64ths of a pixel, the right character moves towards the left one; negative is closer.
    pub fn kern(&self, left: char, right: char) -> i32 {
        let sought = (u32::from(left), u32::from(right));
        let pair =
            |index: usize| Some((le32(self.kerns, index * KERN_BYTES)?, le32(self.kerns, index * KERN_BYTES + 4)?));
        let at = partition(self.kerns.len() / KERN_BYTES, |index| pair(index).is_some_and(|pair| pair < sought));
        match pair(at) {
            Some(found) if found == sought => le32(self.kerns, at * KERN_BYTES + 8).map_or(0, |adjust| adjust as i32),
            _ => 0,
        }
    }

    /// How far the pen moves over a character that follows another, in 64ths of a pixel; a character without a glyph takes half an em.
    pub fn step(&self, before: Option<char>, character: char) -> i32 {
        let kern = before.map_or(0, |before| self.kern(before, character));
        kern + self.glyph(character).map_or(self.em() * PIXEL / 2, |glyph| glyph.advance)
    }

    /// The width of a run of text, in 64ths of a pixel.
    pub fn width(&self, text: &str) -> i32 {
        self.further(None, text)
    }

    /// How far the pen moves over a run of text that follows a character, in 64ths of a pixel.
    pub fn further(&self, mut before: Option<char>, text: &str) -> i32 {
        text.chars().map(|character| self.step(before.replace(character), character)).sum()
    }

    /// Sets the text with its first character's origin at `x`, in 64ths of a pixel, on the baseline, and returns where the pen ends.
    pub fn draw(&self, picture: &mut Picture, x: i32, baseline: i32, text: &str, ink: u8) -> i32 {
        let (mut pen, mut before) = (x, None);
        for character in text.chars() {
            pen += before.map_or(0, |before| self.kern(before, character));
            let left = (pen + PIXEL / 2).div_euclid(PIXEL);
            match self.glyph(character) {
                Some(glyph) => {
                    picture.cover(left + glyph.left, baseline - glyph.top, &glyph.shape, ink);
                    pen += glyph.advance;
                }
                None => {
                    let (side, line) = (self.em() / 2, (self.em() / BOX_LINES_PER_EM).max(1));
                    let outline =
                        Rect { left: left + line, top: baseline - side, width: side - 2 * line, height: side };
                    picture.frame(&outline, line, ink);
                    pen += side * PIXEL;
                }
            }
            before = Some(character);
        }
        pen
    }
}

/// The first index of `0..count` at which `is_before` is false, where it is true for a start of the range and false after.
fn partition(count: usize, is_before: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        if is_before(middle) { low = middle + 1 } else { high = middle }
    }
    low
}

#[cfg(test)]
pub mod samples {
    use super::*;
    use alloc::vec;

    /// A strike of three letters: `a` a full 2x2 block, `b` a half-covered 3x1 bar, `c` with no shape; `a` then `b` stand a pixel closer.
    pub fn strike() -> Vec<u8> {
        let glyphs = [
            Drawn { character: 'a', advance: 3 * PIXEL, left: 0, top: 2, width: 2, height: 2, cover: vec![0xFF, 0xFF] },
            Drawn { character: 'b', advance: 4 * PIXEL, left: 1, top: 1, width: 3, height: 1, cover: vec![0x88, 0x80] },
            Drawn { character: 'c', advance: 2 * PIXEL, left: 0, top: 0, width: 0, height: 0, cover: vec![] },
        ];
        write(8, &glyphs, &[('a', 'b', -PIXEL)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{BLACK, WHITE};

    #[test]
    fn file_round_trip() {
        let file = samples::strike();
        let strike = Strike::read(&file).expect("a strike's file");
        assert_eq!(strike.em(), 8, "the size");
        let b = strike.glyph('b').expect("the second glyph");
        assert_eq!((b.advance, b.left, b.top), (4 * PIXEL, 1, 1), "a glyph's place");
        assert_eq!(b.shape, Shape { width: 3, height: 1, cover: &[0x88, 0x80] }, "and its cover, found by its offset");
        assert_eq!(strike.glyph('d'), None, "a character the strike does not hold");
        assert_eq!(strike.kern('a', 'b'), -PIXEL, "a pair that kerns");
        assert_eq!(strike.kern('b', 'a'), 0, "a pair that does not");
        assert!(Strike::read(&file[..30]).is_none(), "a file cut short is none");
        assert!(Strike::read(b"VXF0").is_none(), "another format is none");
    }

    #[test]
    fn text_measures_with_kerning() {
        let file = samples::strike();
        let strike = Strike::read(&file).expect("a strike's file");
        assert_eq!(strike.width("ab"), 6 * PIXEL, "advances less the pair's kerning");
        assert_eq!(strike.width("ba"), 7 * PIXEL, "the other order does not kern");
        assert_eq!(strike.width("d"), 4 * PIXEL, "a missing character takes half an em");
    }

    #[test]
    fn text_is_drawn_on_its_baseline() {
        let file = samples::strike();
        let strike = Strike::read(&file).expect("a strike's file");
        let mut picture = Picture::new(8, 4, WHITE);
        let end = strike.draw(&mut picture, 0, 3, "ab", BLACK);
        assert_eq!(end, 6 * PIXEL, "the pen ends after both advances and the kerning");
        let rows: Vec<&[u8]> = picture.pixels().chunks(8).collect();
        assert_eq!(rows[0], [255; 8], "nothing above the letters");
        assert_eq!(rows[1], [0, 0, 255, 255, 255, 255, 255, 255], "the block's upper row, two rows above the baseline");
        assert_eq!(rows[2], [0, 0, 255, 119, 119, 119, 255, 255], "its lower row, and the bar kerned a pixel closer");
        assert_eq!(rows[3], [255; 8], "the baseline's own row is below the letters");
    }

    #[test]
    fn spare_strike_gives_what_is_missing() {
        let drawn =
            |character, advance| Drawn { character, advance, left: 0, top: 0, width: 0, height: 0, cover: Vec::new() };
        let (file, spare) = (samples::strike(), write(8, &[drawn('a', 9), drawn('d', 7)], &[]));
        let strike = Strike::read(&file).expect("a strike's file").with_spare(Some(&spare));
        assert_eq!(strike.glyph('d').map(|glyph| glyph.advance), Some(7));
        assert_eq!(strike.glyph('a').map(|glyph| glyph.advance), Some(3 * PIXEL), "its own come first");
        assert_eq!(strike.glyph('e'), None, "what neither has is missing");
    }

    #[test]
    fn missing_character_is_a_box() {
        let file = samples::strike();
        let strike = Strike::read(&file).expect("a strike's file");
        let mut picture = Picture::new(6, 5, WHITE);
        let end = strike.draw(&mut picture, 0, 4, "d", BLACK);
        assert_eq!(end, 4 * PIXEL, "the pen moves half an em");
        let rows: Vec<&[u8]> = picture.pixels().chunks(6).collect();
        assert_eq!(rows[0], [255, 0, 0, 255, 255, 255], "the box's top, half an em above the baseline");
        assert_eq!(rows[1], [255, 0, 0, 255, 255, 255], "its sides: at this size nothing is left between them");
        assert_eq!(rows[4], [255; 6], "nothing on the baseline's row");
    }
}
