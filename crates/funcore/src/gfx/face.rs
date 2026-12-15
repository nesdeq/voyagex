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

/// The sizes text can be set at, in points.
pub const TEXT_POINTS: [u32; 5] = [9, 10, 11, 12, 14];
/// The size text is set at until another is chosen.
pub const DEFAULT_POINTS: u32 = 10;

/// The panel pixels a square of a face drawn on squares can take: a pixel of a 72 px per inch screen is 4.17 of them.
pub const SQUARE_PIXELS: RangeInclusive<u32> = 2..=5;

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
    Jersey10,
}

impl Face {
    pub const ALL: [Self; 14] = [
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
        Self::Jersey10,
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
            Self::Jersey10 => "jersey10",
        }
    }

    /// For a face drawn on squares, how many of them its em is high, as a fraction.
    pub fn squares_per_em(self) -> Option<(u32, u32)> {
        match self {
            Self::ArkPixel10 => Some((10, 1)),
            Self::ArkPixel12 => Some((12, 1)),
            Self::Jersey10 => Some((56, 3)),
            _ => None,
        }
    }

    /// The em sizes, in pixels, the face is rasterized at: the text sizes, or for a face drawn on squares those at which a square is a whole number of pixels.
    pub fn sizes(self) -> Vec<u16> {
        match self.squares_per_em() {
            Some((squares, parts)) => SQUARE_PIXELS.map(|side| ((side * squares + parts / 2) / parts) as u16).collect(),
            None => TEXT_POINTS.into_iter().map(pixels).collect(),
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

/// The characters a strike holds where its face has them: Latin with its accents, the typographic punctuation, arrows, the minus, box lines and blocks, the f-ligatures.
pub const REPERTOIRE: [RangeInclusive<u32>; 11] = [
    0x0020..=0x007E,
    0x00A0..=0x00FF,
    0x0100..=0x017F,
    0x2010..=0x2027,
    0x2030..=0x203A,
    0x20AC..=0x20AC,
    0x2122..=0x2122,
    0x2190..=0x2193,
    0x2212..=0x2212,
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
        let (_, _, file) = self.strikes.iter().find(|(held, size, _)| (*held, *size) == (face, em))?;
        Strike::read(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::font::samples;

    #[test]
    fn points_to_pixels() {
        assert_eq!(Face::Literata.sizes(), [38, 42, 46, 50, 58], "300 pixels an inch over 72 points an inch, rounded");
    }

    #[test]
    fn square_faces_take_whole_pixels() {
        assert_eq!(Face::ArkPixel12.sizes(), [24, 36, 48, 60], "an em of 12 squares of 2 to 5 pixels");
        assert_eq!(Face::Jersey10.sizes(), [37, 56, 75, 93], "an em of 18 2/3 squares, to the nearest pixel");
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
