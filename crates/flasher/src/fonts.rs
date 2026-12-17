use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::{fs, io};

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Feature, UnicodeBuffer, Variation};
use voyagex_funcore::domain::settings::{SIZES, Theme};
use voyagex_funcore::gfx::face::{self, Face, PIXELS_PER_INCH, POINTS_PER_INCH};
use voyagex_funcore::gfx::font::{self, Drawn, PIXEL};
use voyagex_funcore::gfx::picture::{FULL_COVER, Shape};
use voyagex_funcore::ui::look::Type;
use voyagex_funcore::ui::themes;

/// Where `scripts/fetchfonts.sh` puts the fonts, and where the strikes baked from them go.
const SOURCES: &str = "fonts/src";
pub const STRIKES: &str = "fonts/strikes";

const WEIGHT: Tag = Tag::from_bytes(b"wght");
const OPTICAL_SIZE: Tag = Tag::from_bytes(b"opsz");
const REGULAR: f32 = 400.0;
const BOLD: f32 = 700.0;
const BLACK: f32 = 900.0;
/// The features that join or swap glyphs, switched off where two characters are shaped to find their kerning.
const JOINING_FEATURES: [&[u8; 4]; 4] = [b"liga", b"clig", b"dlig", b"calt"];
/// The characters that are kerned: Latin and the typographic punctuation; the pairs of every other letter would double the strikes.
const KERNED: [RangeInclusive<char>; 2] = [' '..='\u{17F}', '\u{2010}'..='\u{203A}'];

/// The file a face is baked from and the weight it is set to where the file has a weight axis.
fn source(face: Face) -> (&'static str, Option<f32>) {
    match face {
        Face::Literata => ("literata.ttf", Some(REGULAR)),
        Face::LiterataItalic => ("literata-italic.ttf", Some(REGULAR)),
        Face::LiterataBold => ("literata.ttf", Some(BOLD)),
        Face::Newsreader => ("newsreader.ttf", Some(REGULAR)),
        Face::NewsreaderItalic => ("newsreader-italic.ttf", Some(REGULAR)),
        Face::NewsreaderBold => ("newsreader.ttf", Some(BOLD)),
        Face::Playfair => ("playfair.ttf", Some(BLACK)),
        Face::Fraktur => ("fraktur.ttf", None),
        Face::PlexMono => ("plexmono.ttf", None),
        Face::PlexMonoItalic => ("plexmono-italic.ttf", None),
        Face::PlexMonoBold => ("plexmono-bold.ttf", None),
        Face::ArkPixel10 => ("arkpixel10.ttf", None),
        Face::ArkPixel12 => ("arkpixel12.ttf", None),
        Face::ArkPixelMono12 => ("arkpixel-mono12.ttf", None),
        Face::Jersey10 => ("jersey10.ttf", None),
        Face::Inter => ("inter.ttf", Some(REGULAR)),
        Face::InterItalic => ("inter-italic.ttf", Some(REGULAR)),
        Face::InterBold => ("inter.ttf", Some(BOLD)),
        Face::InterBlack => ("inter.ttf", Some(BLACK)),
        Face::Jost => ("jost.ttf", Some(REGULAR)),
        Face::JostItalic => ("jost-italic.ttf", Some(REGULAR)),
        Face::JostBold => ("jost.ttf", Some(BOLD)),
        Face::Limelight => ("limelight.ttf", None),
        Face::Balsamiq => ("balsamiq.ttf", None),
        Face::BalsamiqItalic => ("balsamiq-italic.ttf", None),
        Face::BalsamiqBold => ("balsamiq-bold.ttf", None),
        Face::Bangers => ("bangers.ttf", None),
        Face::Math => ("stixmath.ttf", None),
    }
}

/// Bakes every face at every size a theme sets it at into the strike files under the workspace, and no others.
pub fn bake(root: &Path) -> io::Result<()> {
    let strikes = root.join(STRIKES);
    if strikes.is_dir() {
        fs::remove_dir_all(&strikes)?;
    }
    fs::create_dir_all(&strikes)?;
    let looks = Theme::ALL.into_iter().flat_map(|theme| (0..SIZES).map(move |size| (theme, size)));
    let wanted: Vec<Type> = looks.flat_map(|(theme, size)| themes::strikes(theme, size)).collect();
    for face in Face::ALL {
        let mut sizes: Vec<u16> = wanted.iter().filter(|kind| kind.face == face).map(|kind| kind.em).collect();
        sizes.sort_unstable();
        sizes.dedup();
        let (file, weight) = source(face);
        let path = root.join(SOURCES).join(file);
        let data = fs::read(&path).map_err(|error| io::Error::other(format!("{}: {error}", path.display())))?;
        for em in &sizes {
            let strike =
                strike(&data, weight, face, *em).ok_or_else(|| io::Error::other(format!("{file}: no font")))?;
            fs::write(strikes.join(face::file_name(face, *em)), strike)?;
        }
        println!("{} {sizes:?}", face.name());
    }
    Ok(())
}

/// A strike's file for the font at an em of this many pixels.
fn strike(data: &[u8], weight: Option<f32>, face: Face, em: u16) -> Option<Vec<u8>> {
    let mut font = rustybuzz::Face::from_slice(data, 0)?;
    let points = f32::from(em) * POINTS_PER_INCH as f32 / PIXELS_PER_INCH as f32;
    let axes = [(OPTICAL_SIZE, Some(points)), (WEIGHT, weight)];
    let variations: Vec<Variation> =
        axes.into_iter().filter_map(|(tag, value)| Some(Variation { tag, value: value? })).collect();
    font.set_variations(&variations);

    let per_em = font.units_per_em() as f32;
    let scale = match face.squares_per_em() {
        // A face drawn on squares has each of them take a whole number of the panel's pixels.
        Some((squares, parts)) => {
            let (squares, parts) = (squares as f32, parts as f32);
            (f32::from(em) * parts / squares).round() * squares / (parts * per_em)
        }
        None => f32::from(em) / per_em,
    };
    let held: Vec<(char, GlyphId)> = face
        .repertoire()
        .iter()
        .cloned()
        .flatten()
        .filter_map(char::from_u32)
        .filter_map(|character| Some((character, font.glyph_index(character)?)))
        .collect();
    let advances: HashMap<char, i32> = held
        .iter()
        .map(|(character, glyph)| (*character, i32::from(font.glyph_hor_advance(*glyph).unwrap_or(0))))
        .collect();
    let glyphs: Vec<Drawn> =
        held.iter().map(|(character, glyph)| draw(&font, *character, *glyph, advances[character], scale)).collect();

    let features: Vec<Feature> = JOINING_FEATURES.iter().map(|tag| Feature::new(Tag::from_bytes(tag), 0, ..)).collect();
    let is_kerned = |character: &char| KERNED.iter().any(|range| range.contains(character));
    let kerned: Vec<char> = held.iter().map(|(character, _)| *character).filter(is_kerned).collect();
    let mut kerns = Vec::new();
    let mut buffer = UnicodeBuffer::new();
    for left in &kerned {
        for right in &kerned {
            buffer.add(*left, 0);
            buffer.add(*right, 1);
            let shaped = rustybuzz::shape(&font, &features, buffer);
            if let [first, second] = shaped.glyph_positions() {
                let adjust = first.x_advance + second.x_advance - advances[left] - advances[right];
                if adjust != 0 {
                    kerns.push((*left, *right, (adjust as f32 * scale * PIXEL as f32).round() as i32));
                }
            }
            buffer = shaped.clear();
        }
    }
    Some(font::write(em, &glyphs, &kerns))
}

/// A glyph's cover at the scale, and its place from the pen.
fn draw(font: &rustybuzz::Face, character: char, glyph: GlyphId, advance: i32, scale: f32) -> Drawn {
    let advance = (advance as f32 * scale * PIXEL as f32).round() as i32;
    let empty = Drawn { character, advance, left: 0, top: 0, width: 0, height: 0, cover: Vec::new() };
    let mut bounds = Bounds::default();
    if font.outline_glyph(glyph, &mut bounds).is_none() || bounds.left > bounds.right {
        return empty;
    }
    let (left, top) = ((bounds.left * scale).floor(), (bounds.top * scale).ceil());
    let width = ((bounds.right * scale).ceil() - left) as usize;
    let height = (top - (bounds.bottom * scale).floor()) as usize;
    if width == 0 || height == 0 {
        return empty;
    }
    let mut outline = Outline {
        rasterizer: Rasterizer::new(width, height),
        scale,
        left,
        top,
        start: point(0.0, 0.0),
        at: point(0.0, 0.0),
    };
    font.outline_glyph(glyph, &mut outline);
    let mut levels = vec![0u8; width * height];
    outline.rasterizer.for_each_pixel(|pixel, alpha| {
        levels[pixel] = (alpha.clamp(0.0, 1.0) * f32::from(FULL_COVER)).round() as u8;
    });
    let cover = Shape::pack(width, &levels);
    Drawn { character, advance, left: left as i16, top: top as i16, width: width as u16, height: height as u16, cover }
}

/// The box around an outline's points, in the font's units.
struct Bounds {
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
}

impl Default for Bounds {
    fn default() -> Self {
        Self { left: f32::MAX, right: f32::MIN, bottom: f32::MAX, top: f32::MIN }
    }
}

impl Bounds {
    fn take(&mut self, x: f32, y: f32) {
        (self.left, self.right) = (self.left.min(x), self.right.max(x));
        (self.bottom, self.top) = (self.bottom.min(y), self.top.max(y));
    }
}

impl OutlineBuilder for Bounds {
    fn move_to(&mut self, x: f32, y: f32) {
        self.take(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.take(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.take(x1, y1);
        self.take(x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.take(x1, y1);
        self.take(x2, y2);
        self.take(x, y);
    }

    fn close(&mut self) {}
}

/// An outline on its way into the rasterizer, turned from the font's units, y up, to pixels from the cover's top left corner.
struct Outline {
    rasterizer: Rasterizer,
    scale: f32,
    left: f32,
    top: f32,
    start: Point,
    at: Point,
}

impl Outline {
    fn place(&self, x: f32, y: f32) -> Point {
        point(x * self.scale - self.left, self.top - y * self.scale)
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.place(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.place(x, y);
        self.rasterizer.draw_line(self.at, to);
        self.at = to;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let to = self.place(x, y);
        self.rasterizer.draw_quad(self.at, self.place(x1, y1), to);
        self.at = to;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let to = self.place(x, y);
        self.rasterizer.draw_cubic(self.at, self.place(x1, y1), self.place(x2, y2), to);
        self.at = to;
    }

    fn close(&mut self) {
        self.rasterizer.draw_line(self.at, self.start);
        self.at = self.start;
    }
}
