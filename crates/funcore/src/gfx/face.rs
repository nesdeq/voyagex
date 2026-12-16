use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;

use crate::gfx::font::Strike;

/// The pixels of an inch of the panel.
pub const PIXELS_PER_INCH: u32 = 300;
const POINTS_PER_INCH: u32 = 72;

/// The height in pixels of an em set at this many points, to the nearest pixel.
pub const fn pixels(points: u32) -> u16 {
    ((points * PIXELS_PER_INCH + POINTS_PER_INCH / 2) / POINTS_PER_INCH) as u16
}

/// The sizes text can be set at, in points, and the place of the one the looks are drawn for.
pub const TEXT_POINTS: [u32; 5] = [7, 8, 9, 10, 11];
pub const MEDIUM: usize = 2;

/// How raised and lowered text is set, by the MATH table of STIX Two Math: its size in hundredths of the text's (ScriptPercentScaleDown), and how far it stands over and under the line in thousandths of the em (SuperscriptShiftUp, SubscriptShiftDown).
pub const SCRIPT_PERCENT: u16 = 70;
pub const RAISE: i32 = 360;
pub const LOWER: i32 = 210;

/// A typeface in one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Literata,
    LiterataItalic,
    LiterataBold,
    Newsreader,
    NewsreaderItalic,
    NewsreaderBold,
    Playfair,
    Fraktur,
    PlexMono,
    PlexMonoItalic,
    PlexMonoBold,
    ArkPixel10,
    ArkPixel12,
    ArkPixelMono12,
    Jersey10,
    /// The signs of formulas, which the other faces take from it where they lack them.
    Math,
}

impl Face {
    pub const ALL: [Self; 16] = [
        Self::Literata,
        Self::LiterataItalic,
        Self::LiterataBold,
        Self::Newsreader,
        Self::NewsreaderItalic,
        Self::NewsreaderBold,
        Self::Playfair,
        Self::Fraktur,
        Self::PlexMono,
        Self::PlexMonoItalic,
        Self::PlexMonoBold,
        Self::ArkPixel10,
        Self::ArkPixel12,
        Self::ArkPixelMono12,
        Self::Jersey10,
        Self::Math,
    ];

    /// The name the face's strike files begin with.
    pub fn name(self) -> &'static str {
        match self {
            Self::Literata => "literata",
            Self::LiterataItalic => "literata-italic",
            Self::LiterataBold => "literata-bold",
            Self::Newsreader => "newsreader",
            Self::NewsreaderItalic => "newsreader-italic",
            Self::NewsreaderBold => "newsreader-bold",
            Self::Playfair => "playfair",
            Self::Fraktur => "fraktur",
            Self::PlexMono => "plexmono",
            Self::PlexMonoItalic => "plexmono-italic",
            Self::PlexMonoBold => "plexmono-bold",
            Self::ArkPixel10 => "arkpixel10",
            Self::ArkPixel12 => "arkpixel12",
            Self::ArkPixelMono12 => "arkpixel-mono12",
            Self::Jersey10 => "jersey10",
            Self::Math => "stixmath",
        }
    }

    /// The characters the face's strikes hold where it has them.
    pub fn repertoire(self) -> &'static [RangeInclusive<u32>] {
        if self == Self::Math { &FORMULAS } else { &REPERTOIRE }
    }

    /// For a face drawn on squares, how many of them its em is high, as a fraction.
    pub fn squares_per_em(self) -> Option<(u32, u32)> {
        match self {
            Self::ArkPixel10 => Some((10, 1)),
            Self::ArkPixel12 | Self::ArkPixelMono12 => Some((12, 1)),
            Self::Jersey10 => Some((56, 3)),
            _ => None,
        }
    }
}

const EXTENSION: &str = ".vxf";

/// The name of the file that holds a face's strike at an em of this many pixels.
pub fn file_name(face: Face, em: u16) -> String {
    format!("{}-{em}{EXTENSION}", face.name())
}

/// The face and em a strike's file name tells.
pub fn parse_file_name(name: &str) -> Option<(Face, u16)> {
    let (face, em) = name.strip_suffix(EXTENSION)?.rsplit_once('-')?;
    Some((Face::ALL.into_iter().find(|candidate| candidate.name() == face)?, em.parse().ok()?))
}

/// Accents set over a letter, Greek, the punctuation, raised and lowered figures, letter-like signs, arrows, operators, brackets and shapes, and the letters of formulas in their styles.
const FORMULAS: [RangeInclusive<u32>; 12] = [
    0x0300..=0x036F,
    0x0370..=0x03FF,
    0x2010..=0x205F,
    0x2070..=0x209C,
    0x20D0..=0x20EF,
    0x2100..=0x214F,
    0x2190..=0x23FF,
    0x25A0..=0x25FF,
    0x2605..=0x2606,
    0x27C0..=0x27FF,
    0x2900..=0x2AFF,
    0x1D400..=0x1D7FF,
];
/// Latin with its accents, the modifier letters, Greek, the typographic punctuation, raised and lowered figures, arrows, the signs of formulas, box lines and blocks, the f-ligatures.
const REPERTOIRE: [RangeInclusive<u32>; 17] = [
    0x0020..=0x007E,
    0x00A0..=0x00FF,
    0x0100..=0x017F,
    0x02BC..=0x02DD,
    0x0384..=0x03CE,
    0x1E80..=0x1EF9,
    0x2010..=0x2027,
    0x2030..=0x203A,
    0x2070..=0x208E,
    0x20AC..=0x20AC,
    0x2122..=0x2122,
    0x2190..=0x2199,
    0x2202..=0x221E,
    0x2248..=0x2248,
    0x2260..=0x2265,
    0x2500..=0x259F,
    0xFB01..=0xFB02,
];

/// The strikes that are loaded.
#[derive(Default)]
pub struct Fonts {
    strikes: Vec<(Face, u16, Vec<u8>)>,
}

impl Fonts {
    pub fn add(&mut self, face: Face, em: u16, file: Vec<u8>) {
        self.strikes.push((face, em, file));
    }

    pub fn strike(&self, face: Face, em: u16) -> Option<Strike<'_>> {
        let file = |face: Face| {
            self.strikes.iter().find(|(held, size, _)| (*held, *size) == (face, em)).map(|(_, _, file)| file.as_slice())
        };
        Some(Strike::read(file(face)?)?.with_spare(file(Face::Math)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::font::samples;

    #[test]
    fn points_to_pixels() {
        assert_eq!(TEXT_POINTS.map(pixels), [29, 33, 38, 42, 46], "300 pixels an inch over 72 points an inch, rounded");
    }

    #[test]
    fn file_names_round_trip() {
        for face in Face::ALL {
            let name = file_name(face, 42);
            assert_eq!(parse_file_name(&name), Some((face, 42)), "{name} names its face and size");
        }
        assert_eq!(file_name(Face::LiterataItalic, 42), "literata-italic-42.vxf", "the name's form");
        assert_eq!(parse_file_name("literata-42.txt"), None, "another kind of file");
        assert_eq!(parse_file_name("garamond-42.vxf"), None, "a face that is none of ours");
    }

    #[test]
    fn fonts_hand_out_their_strikes() {
        let mut fonts = Fonts::default();
        fonts.add(Face::Literata, 8, samples::strike());
        assert_eq!(fonts.strike(Face::Literata, 8).map(|strike| strike.em()), Some(8), "the strike that was added");
        assert!(fonts.strike(Face::Literata, 9).is_none(), "another size is not there");
        assert!(fonts.strike(Face::PlexMono, 8).is_none(), "another face is not there");
    }
}
