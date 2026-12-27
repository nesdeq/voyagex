use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::ops::Range;

use crate::codec::{self, HELD_MOST, base64, jpeg, png};
use crate::format::html::{self, Token, written};
use crate::gfx::outline::{self, Cap, Cover, FAR, Join, Line, Map, Pen, Point, Purse, root};
use crate::gfx::picture::Picture;
use crate::gfx::scale::scale;
use crate::gfx::{BLACK, Rect, WHITE};

/// The elements whose content belongs to them up to their closing tag; any other is whole with its opening one.
const HOLDERS: [&str; 10] = ["svg", "g", "a", "defs", "clipPath", "mask", "pattern", "symbol", TEXT, "linearGradient"];
const TEXT: &str = "foreignObject";
/// Those of them that a pattern stands in.
const PATTERNS: [&str; 3] = ["defs", "pattern", "symbol"];
/// The pixels of a point of print, as CSS counts them.
const POINT: f32 = 4.0 / 3.0;
/// No panel is this many times as high as it is wide, and no drawing is made higher.
pub const TALLEST: usize = 2;
const DATA: &str = ";base64,";

/// How many ems the lines of a paper stand apart: LaTeX sets letters of ten points twelve points apart.
const LINE: f32 = 1.2;

/// Sets words in so many lines at most, and in these as wide as so many ems where that is enough: in black on white, with the pixels of their em; none where there is no type at hand, or the words are too many for a picture.
pub type Setter<'a> = &'a dyn Fn(&str, f32, usize) -> Option<(Picture, f32)>;

/// What elements are drawn with, each from the one that holds it unless it says otherwise.
#[derive(Clone)]
struct Style {
    /// The gray that `currentColor` stands for, and those an area is filled and its edge is drawn in.
    colour: u8,
    fill: Option<u8>,
    stroke: Option<u8>,
    fill_opacity: f32,
    stroke_opacity: f32,
    opacity: f32,
    /// Whether an area that counts twice is left out, where it is filled and where it clips.
    is_even_odd: bool,
    clips_even_odd: bool,
    pen: Pen,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            colour: BLACK,
            fill: Some(BLACK),
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            opacity: 1.0,
            is_even_odd: false,
            clips_even_odd: false,
            pen: Pen { width: 1.0, miter: 4.0, ..Pen::default() },
        }
    }
}

/// Where is drawn: no further than an area, and in it as far as a mask lets each pixel through.
#[derive(Clone)]
struct Clip {
    area: Rect,
    mask: Option<Rc<[u8]>>,
}

/// A file of SVG being drawn.
struct Drawing<'a> {
    tokens: Vec<Token<'a>>,
    /// Where what follows each token begins, past what its element holds.
    ends: Vec<usize>,
    names: Names<'a>,
    /// The size of the picture.
    size: (usize, usize),
    setter: Setter<'a>,
    /// How many elements are being drawn within one another.
    depth: Cell<usize>,
    purse: Purse,
}

/// The elements that have names: for each name and place where one of that name is whole, the place of the first that is.
type Names<'a> = BTreeMap<(&'a str, usize), usize>;

/// The size of the plane a drawing lies in, with its corner.
fn plane(attributes: &str) -> Option<[f32; 4]> {
    let value = |name: &str| html::attribute(attributes, name);
    let box_ = value("viewBox").map(|numbers| numbers_of(&numbers));
    let plane = match box_.as_deref() {
        Some([left, top, width, height]) => [*left, *top, *width, *height],
        _ => [0.0, 0.0, length(&value("width")?)?, length(&value("height")?)?],
    };
    // A side so short that no number tells how much longer it is drawn is none.
    let is_side = |side: f32| side > 0.0 && (FAR / side).is_finite();
    (is_side(plane[2]) && is_side(plane[3])).then_some(plane)
}

fn root_of<'a>(tokens: &[Token<'a>]) -> Option<(usize, &'a str)> {
    tokens.iter().enumerate().find_map(|(at, token)| match token {
        Token::Open { name: "svg", attributes } => Some((at, *attributes)),
        _ => None,
    })
}

/// How wide and how high a drawing is in its own measure; none where the file is no drawing.
pub fn size(file: &str) -> Option<(f32, f32)> {
    let tag = file.get(file.find("<svg")?..)?;
    let [_, _, width, height] = plane(tag[..html::tag_end(tag)].strip_prefix("<svg")?)?;
    Some((width, height))
}

/// A drawing in gray on white, as large as a picture of this size.
pub fn paint(file: &str, size: (usize, usize), setter: Setter) -> Option<Picture> {
    let tokens = html::tokens(file);
    let (start, attributes) = root_of(&tokens)?;
    let [left, top, wide, high] = plane(attributes)?;
    let (ends, names) = places(&tokens);
    let drawing = Drawing { tokens, ends, names, size, setter, depth: Cell::new(0), purse: Purse::of(file.len()) };
    let map = Map::scaled(size.0 as f32 / wide, size.1 as f32 / high).after(&Map::moved(-left, -top));
    let mut picture = Picture::new(size.0, size.1, WHITE);
    let clip = Clip { area: picture.area(), mask: None };
    drawing.walk(start + 1..drawing.ends[start], &Style::default(), &map, &clip, &mut picture);
    Some(picture)
}

/// Where what follows each token begins, and the elements that have names.
fn places<'a>(tokens: &[Token<'a>]) -> (Vec<usize>, Names<'a>) {
    let mut ends: Vec<usize> = (1..=tokens.len()).collect();
    let mut open = html::Open::default();
    let mut last_text = 0;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Open { name, .. } => {
                if HOLDERS.contains(name) {
                    open.open(name, at);
                }
                last_text = if *name == TEXT { at } else { last_text };
            }
            Token::Close(name) => {
                // What is open within it was never closed, and is taken for empty; as is a pattern that holds words, around which LaTeXML closes too late.
                if let Some((_, opened)) = open.close(name).pop()
                    && !(PATTERNS.contains(name) && last_text > opened)
                {
                    ends[opened] = at + 1;
                }
            }
            _ => {}
        }
    }
    let ids = tokens.iter().enumerate().filter_map(|(at, token)| match token {
        Token::Open { attributes, .. } => written(attributes, "id").map(|id| ((id, ends[at]), at)),
        _ => None,
    });
    let mut names: Names = ids.collect();
    let mut before = ("", 0);
    for ((name, _), at) in &mut names {
        if *name == before.0 {
            *at = before.1.min(*at);
        }
        before = (name, *at);
    }
    (ends, names)
}

fn numbers_of(text: &str) -> Vec<f32> {
    let parts = text.split(|character: char| character.is_whitespace() || character == ',');
    parts.filter_map(length).collect()
}

/// A length in pixels; one in points is told by its ending.
fn length(text: &str) -> Option<f32> {
    let text = text.trim();
    let length = match text.strip_suffix("pt") {
        Some(points) => points.parse::<f32>().ok().map(|points| points * POINT),
        None => text.strip_suffix("px").unwrap_or(text).parse().ok(),
    };
    length.filter(|length| length.is_finite())
}

/// The gray of a colour; none for no paint, and for a run of colours, which is not drawn.
fn gray(colour: &str, current: u8) -> Option<u8> {
    let colour = colour.trim();
    if matches!(colour, "none" | "transparent") || colour.starts_with("url(") {
        return None;
    }
    let digits = colour.strip_prefix('#').unwrap_or_default();
    let part = |at: usize, count: usize| u8::from_str_radix(digits.get(at * count..(at + 1) * count)?, 16).ok();
    let parts = |count: usize| Some([part(0, count)?, part(1, count)?, part(2, count)?]);
    let told = match digits.len() {
        3 => parts(1).map(|parts| parts.map(|part| part * 17)),
        6 => parts(2),
        _ => colour.strip_prefix("rgb(").and_then(|rest| {
            let numbers = numbers_of(rest.trim_end_matches(')'));
            <[f32; 3]>::try_from(numbers).ok().map(|parts| parts.map(|part| part as u8))
        }),
    };
    Some(match (told, colour) {
        (Some([red, green, blue]), _) => png::luma(red, green, blue),
        (None, "currentColor") => current,
        (None, "white") => WHITE,
        (None, _) => BLACK,
    })
}

/// The map of a `transform`, whose functions are done from the last to the first.
fn transform(text: &str) -> Map {
    let functions = text.split(')').filter_map(|function| function.split_once('('));
    functions.fold(Map::SAME, |map, (name, numbers)| {
        let name = name.trim_matches(|character: char| character.is_whitespace() || character == ',');
        let next = match (name, numbers_of(numbers).as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => Map([*a, *b, *c, *d, *e, *f]),
            ("translate", [x]) => Map::moved(*x, 0.0),
            ("translate", [x, y]) => Map::moved(*x, *y),
            ("scale", [both]) => Map::scaled(*both, *both),
            ("scale", [across, down]) => Map::scaled(*across, *down),
            ("rotate", [degrees]) => turned(*degrees),
            ("rotate", [degrees, x, y]) => Map::moved(*x, *y).after(&turned(*degrees)).after(&Map::moved(-x, -y)),
            _ => Map::SAME,
        };
        map.after(&next)
    })
}

/// The map that turns by an angle: a small turn by the first terms of its series, doubled until it is the whole.
fn turned(degrees: f32) -> Map {
    const HALVINGS: i32 = 8;
    let small = (degrees % 360.0).to_radians() / (1 << HALVINGS) as f32;
    let (mut sine, mut cosine) = (small - small * small * small / 6.0, 1.0 - small * small / 2.0);
    for _ in 0..HALVINGS {
        (sine, cosine) = (2.0 * sine * cosine, cosine * cosine - sine * sine);
    }
    let length = root(sine * sine + cosine * cosine);
    Map([cosine / length, sine / length, -sine / length, cosine / length, 0.0, 0.0])
}

impl Style {
    fn set(&mut self, key: &str, value: &str) {
        let value = value.trim();
        let number = || length(value);
        match key.trim() {
            "color" => self.colour = gray(value, self.colour).unwrap_or(self.colour),
            "fill" => self.fill = gray(value, self.colour),
            "stroke" => self.stroke = gray(value, self.colour),
            "fill-opacity" => self.fill_opacity = number().unwrap_or(1.0),
            "stroke-opacity" => self.stroke_opacity = number().unwrap_or(1.0),
            "opacity" => self.opacity *= number().unwrap_or(1.0),
            "fill-rule" => self.is_even_odd = value == "evenodd",
            "clip-rule" => self.clips_even_odd = value == "evenodd",
            "stroke-width" => self.pen.width = number().unwrap_or(self.pen.width),
            "stroke-miterlimit" => self.pen.miter = number().unwrap_or(self.pen.miter),
            "stroke-dasharray" => self.pen.dashes = numbers_of(value),
            "stroke-linecap" => {
                self.pen.cap = match value {
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => Cap::Butt,
                }
            }
            "stroke-linejoin" => {
                self.pen.join = match value {
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => Join::Miter,
                }
            }
            _ => {}
        }
    }

    /// The style of an element: what its attributes say, and over that what its own style does.
    fn within(&self, attributes: &str) -> Self {
        let mut style = self.clone();
        html::pairs(attributes).for_each(|(key, value)| style.set(key, value));
        let own = written(attributes, "style").unwrap_or_default();
        html::declarations(own).for_each(|(key, value)| style.set(key, value));
        style
    }
}

impl Clip {
    /// Lays a gray over a pixel as far as it is covered and the clip lets it through.
    fn lay(&self, picture: &mut Picture, x: i32, y: i32, gray: u8, cover: f32) {
        let Rect { left, top, .. } = self.area;
        if x < left || y < top || x >= self.area.right() || y >= self.area.bottom() {
            return;
        }
        let at = y as usize * picture.width() + x as usize;
        let passed = self.mask.as_ref().map_or(1.0, |mask| f32::from(mask[at]) / f32::from(WHITE));
        let pixel = &mut picture.pixels_mut()[at];
        let (from, to) = (f32::from(*pixel), f32::from(gray));
        *pixel = (from + (to - from) * (cover * passed).min(1.0) + 0.5) as u8;
    }

    /// The clip with another mask, one byte a pixel, over its own.
    fn under(&self, area: Rect, mask: &[u8]) -> Self {
        let both = match &self.mask {
            Some(own) => {
                own.iter().zip(mask).map(|(one, two)| (u16::from(*one) * u16::from(*two) / 255) as u8).collect()
            }
            None => mask.into(),
        };
        Self { area: self.area.meet(&area), mask: Some(both) }
    }
}

impl Drawing<'_> {
    /// Draws what stands in a stretch of the file.
    fn walk(&self, range: Range<usize>, style: &Style, map: &Map, clip: &Clip, picture: &mut Picture) {
        let mut at = range.start;
        while at < range.end && self.purse.spend(1) {
            self.element(at, (style, map, clip), picture);
            at = self.ends[at];
        }
    }

    /// Draws the element whose opening tag stands at a place, where it lies no deeper than elements are followed.
    fn element(&self, at: usize, within: (&Style, &Map, &Clip), picture: &mut Picture) {
        let (Token::Open { name, attributes }, depth) = (self.tokens[at], self.depth.get()) else { return };
        // Its style begins as a copy of the one it stands in, with all of its dashes.
        let copied = size_of_val(within.0.pen.dashes.as_slice());
        if depth < html::DEEPEST && self.purse.spend(name.len() + attributes.len() + copied) {
            self.depth.set(depth + 1);
            self.draw(at, name, attributes, within, picture);
            self.depth.set(depth);
        }
    }

    /// The place of the element another names as `#name` or `url(#name)`; only one that is whole before it is drawn, so that none draws itself.
    fn named(&self, value: &str, before: usize) -> Option<usize> {
        let name = value.trim_start_matches("url(").trim_end_matches(')').strip_prefix('#')?;
        self.names.range((name, 0)..=(name, before)).next_back().map(|(_, at)| *at)
    }

    /// A mask of the drawing's size that lets nothing through; none where those it lies within could be more than a decoder holds.
    fn mask(&self) -> Option<Picture> {
        let (width, height) = self.size;
        let is_held = self.depth.get() * width * height < HELD_MOST;
        (is_held && self.purse.paint(width * height)).then(|| Picture::new(width, height, BLACK))
    }

    fn draw(
        &self,
        at: usize,
        name: &str,
        attributes: &str,
        (style, map, clip): (&Style, &Map, &Clip),
        picture: &mut Picture,
    ) {
        let value = |name: &str| written(attributes, name);
        let style = style.within(attributes);
        let map = map.after(&value("transform").map_or(Map::SAME, transform));
        let mut clip = clip.clone();
        if let Some(clipped) = value("clip-path").and_then(|name| self.named(name, at)) {
            clip = self.clipped(clipped, &map, &clip);
        }
        if let Some(masked) = value("mask").and_then(|name| self.named(name, at)) {
            let Some(mut mask) = self.mask() else { return };
            let whole = Clip { area: mask.area(), mask: None };
            self.walk(masked + 1..self.ends[masked], &style, &map, &whole, &mut mask);
            clip = clip.under(mask.area(), mask.pixels());
        }
        if clip.area.is_empty() {
            return;
        }
        let number = |name: &str| value(name).and_then(length).unwrap_or(0.0);
        match name {
            "svg" | "g" | "a" => self.walk(at + 1..self.ends[at], &style, &map, &clip, picture),
            "path" | "rect" => {
                shape(&outlines(name, attributes, &map, &self.purse), &style, &map, &clip, picture, &self.purse);
            }
            "use" => {
                let target = value("xlink:href").or_else(|| value("href")).and_then(|name| self.named(name, at));
                if let Some(target) = target {
                    let map = map.after(&Map::moved(number("x"), number("y")));
                    self.element(target, (&style, &map, &clip), picture);
                }
            }
            "image" => {
                let file = value("xlink:href").or_else(|| value("href")).and_then(|data| data.split_once(DATA));
                let bytes = file.and_then(|(_, data)| base64::decode(data)).unwrap_or_default();
                // A PNG file is unpacked before it is known to be a picture, so what it claims to be is paid for first.
                let claimed = png::size(&bytes).and_then(|(wide, high)| codec::pixels(wide, high)).unwrap_or(0);
                if !self.purse.paint(claimed) {
                    return;
                }
                let decoded = codec::decode(&bytes, usize::MAX);
                // A JPEG file is unpacked by whole units, and one that breaks at its end may have cost as much as any of its length.
                let unpacked = decoded.as_ref().map_or(bytes.len().saturating_mul(jpeg::DENSEST), |(wide, high, _)| {
                    wide.next_multiple_of(jpeg::UNIT) * high.next_multiple_of(jpeg::UNIT)
                });
                let Some((wide, high, pixels)) = decoded.ok().filter(|_| self.purse.paint(unpacked)) else { return };
                let image = Picture::of(wide, high, pixels);
                let map = map
                    .after(&Map::moved(number("x"), number("y")))
                    .after(&Map::scaled(number("width") / wide as f32, number("height") / high as f32));
                let opacity = style.opacity;
                self.image(&image, &map, |gray| (gray, opacity), &clip, picture);
            }
            TEXT => {
                let area = (number("width"), number("height"), number("font-size"));
                let map = map.after(&Map::moved(number("x"), number("y")));
                self.words(at, area, &style, &map, &clip, picture);
            }
            _ => {}
        }
    }

    /// The part of a clip that the outlines within an element let through.
    fn clipped(&self, at: usize, map: &Map, clip: &Clip) -> Clip {
        let Token::Open { attributes, .. } = self.tokens[at] else { return clip.clone() };
        let nothing = Clip { area: Rect::default(), mask: None };
        if !self.purse.spend(attributes.len()) {
            return nothing;
        }
        let map = map.after(&written(attributes, "transform").map_or(Map::SAME, transform));
        let style = Style { clips_even_odd: Style::default().within(attributes).clips_even_odd, ..Style::default() };
        let (mut lines, mut is_even_odd) = (Vec::new(), false);
        let mut next = at + 1;
        while next < self.ends[at] && self.purse.spend(1) {
            if let Token::Open { name, attributes } = self.tokens[next]
                && self.purse.spend(name.len() + attributes.len())
            {
                let map = map.after(&written(attributes, "transform").map_or(Map::SAME, transform));
                lines.extend(outlines(name, attributes, &map, &self.purse));
                is_even_odd |= style.within(attributes).clips_even_odd;
            }
            next = self.ends[next];
        }
        let bounds = outline::bounds(lines.iter().flat_map(|line| &line.points));
        if let [line] = lines.as_slice()
            && let Some(area) = upright(line)
        {
            return Clip { area: clip.area.meet(&area), mask: clip.mask.clone() };
        }
        let Some(mut mask) = self.mask() else { return nothing };
        let mut cover = Cover::new(bounds.meet(&clip.area), &self.purse);
        lines.iter().for_each(|line| cover.add(&line.points));
        cover.each(is_even_odd, |x, y, part| {
            mask.pixels_mut()[y as usize * self.size.0 + x as usize] = (part * f32::from(WHITE) + 0.5) as u8;
        });
        clip.under(bounds, mask.pixels())
    }

    /// Lays a picture whose pixels a map leads to those of the drawing, each as the gray and the cover it stands for.
    fn image(&self, image: &Picture, map: &Map, stands: impl Fn(u8) -> (u8, f32), clip: &Clip, picture: &mut Picture) {
        let (across, down) = map.sides();
        let (wide, high) = (image.width() as f32, image.height() as f32);
        let pixels = |length: f32| outline::floor(length + 0.5).max(1) as usize;
        let (width, height) = (pixels(wide * across), pixels(high * down));
        // What lies outside the picture is no reason to make it larger than that.
        let is_fit = width <= self.size.0 * TALLEST && height <= self.size.1 * TALLEST;
        if !is_fit || !self.purse.paint(image.pixels().len() + width * height) {
            return;
        }
        let scaled = scale(image, width, height);
        let (width, height) = (width as f32, height as f32);
        let map = map.after(&Map::scaled(wide / width, high / height));
        let corners = [(0.0, 0.0), (width, 0.0), (width, height), (0.0, height)].map(|corner| map.at(corner));
        let Some(back) = map.back() else { return };
        let area = outline::bounds(corners.iter()).meet(&clip.area);
        if !self.purse.paint(area.rows().len() * area.columns().len()) {
            return;
        }
        for y in area.rows() {
            for x in area.columns() {
                let (across, down) = back.at((x as f32 + 0.5, y as f32 + 0.5));
                if across >= 0.0 && down >= 0.0 && across < width && down < height {
                    let (gray, cover) = stands(scaled.pixels()[down as usize * scaled.width() + across as usize]);
                    clip.lay(picture, x, y, gray, cover);
                }
            }
        }
    }

    /// Sets the words an element holds in the middle of its box, as large as they are written there, or as large as the box takes.
    fn words(
        &self,
        at: usize,
        (width, height, em): (f32, f32, f32),
        style: &Style,
        map: &Map,
        clip: &Clip,
        picture: &mut Picture,
    ) {
        let texts = self.tokens[at + 1..self.ends[at]].iter();
        let texts = texts.map(|token| if let Token::Text(text) = token { *text } else { "" });
        let words: String = texts.take_while(|text| self.purse.spend(1 + text.len())).map(html::decode).collect();
        // The setter looks for their width by halves, and goes through all of them for each.
        if em <= 0.0 || words.trim().is_empty() || !self.purse.spend(words.len() * words.len().ilog2() as usize) {
            return;
        }
        let lines = outline::floor(height / (em * LINE)).max(0) as usize + 1;
        let set = (self.setter)(&words, width / em, lines).filter(|(set, _)| self.purse.paint(set.pixels().len()));
        let Some((set, pixels)) = set else { return };
        // The box is as high as the letters in it, not as their lines.
        let inked = set.changed(&Picture::new(set.width(), set.height(), WHITE));
        let rows: Vec<u8> = set.rows(&inked).flat_map(|(_, _, row)| row.iter().copied()).collect();
        let set = Picture::of(inked.width as usize, inked.height as usize, rows);
        let (wide, high) = (set.width() as f32, set.height() as f32);
        if inked.is_empty() {
            return;
        }
        // LaTeXML tells the height of one line alone for text that is written in several.
        let is_one = !words.trim().contains('\n');
        let size = (em / pixels).min(width / wide).min(if is_one { height / high } else { f32::MAX });
        let map = map
            .after(&Map::moved((width - wide * size) / 2.0, (height - high * size) / 2.0))
            .after(&Map::scaled(size, size));
        let (gray, opacity) = (style.fill.unwrap_or(style.colour), style.opacity * style.fill_opacity);
        let white = f32::from(WHITE);
        self.image(&set, &map, |light| (gray, opacity * (white - f32::from(light)) / white), clip, picture);
    }
}

/// Fills the area within lines, and draws along them.
fn shape(lines: &[Line], style: &Style, map: &Map, clip: &Clip, picture: &mut Picture, purse: &Purse) {
    let mut lay = |areas: &[&[Point]], is_even_odd: bool, gray: u8, opacity: f32| {
        let bounds = outline::bounds(areas.iter().flat_map(|area| area.iter()));
        let mut cover = Cover::new(bounds.meet(&clip.area), purse);
        areas.iter().for_each(|area| cover.add(area));
        cover.each(is_even_odd, |x, y, part| clip.lay(picture, x, y, gray, part * opacity));
    };
    if let Some(gray) = style.fill {
        let areas: Vec<&[Point]> = lines.iter().map(|line| line.points.as_slice()).collect();
        lay(&areas, style.is_even_odd, gray, style.fill_opacity * style.opacity);
    }
    if let Some(gray) = style.stroke.filter(|_| style.pen.width > 0.0) {
        // A line thinner than a pixel would fade on the panel.
        let growth = map.scale();
        let pen = Pen {
            width: (style.pen.width * growth).clamp(1.0, FAR),
            dashes: style.pen.dashes.iter().map(|dash| dash * growth).collect(),
            ..style.pen.clone()
        };
        let areas: Vec<Vec<Point>> = lines.iter().flat_map(|line| pen.stroke(line, purse)).collect();
        let areas: Vec<&[Point]> = areas.iter().map(Vec::as_slice).collect();
        lay(&areas, false, gray, style.stroke_opacity * style.opacity);
    }
}

/// The lines of a path or a rectangle, under a map; none of any other element.
fn outlines(name: &str, attributes: &str, map: &Map, purse: &Purse) -> Vec<Line> {
    let number = |name: &str| written(attributes, name).and_then(length).unwrap_or(0.0);
    match name {
        "path" => outline::lines(written(attributes, "d").unwrap_or_default(), map, purse),
        "rect" => {
            let (left, top) = (number("x"), number("y"));
            let (right, bottom) = (left + number("width"), top + number("height"));
            let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
            vec![Line { points: corners.map(|corner| map.seen(corner)).into(), is_closed: true }]
        }
        _ => Vec::new(),
    }
}

/// The pixels within a line that goes around an upright rectangle, to the nearest whole ones.
fn upright(line: &Line) -> Option<Rect> {
    let points = &line.points;
    let near = |one: f32, two: f32| (one - two).abs() < 1e-3;
    let is_straight = |pair: (&Point, &Point)| near(pair.0.0, pair.1.0) != near(pair.0.1, pair.1.1) || pair.0 == pair.1;
    let next = points.iter().cycle().skip(1);
    let mut corners = points.clone();
    corners.dedup();
    if corners.first() == corners.last() {
        corners.pop();
    }
    let is_one = corners.len() == 4 && points.iter().zip(next).all(is_straight);
    let [left, top, right, bottom] = outline::reach(corners.iter()).map(|side| outline::floor(side + 0.5));
    is_one.then(|| Rect { left, top, width: right - left, height: bottom - top })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str, _: f32, _: usize) -> Option<(Picture, f32)> {
        None
    }

    /// The rows of a drawing eight pixels wide in a plane of eight by four.
    fn drawn(content: &str, setter: Setter) -> Vec<Vec<u8>> {
        let file = format!("<?xml version=\"1.0\"?><svg viewBox=\"0 0 8 4\">{content}</svg>");
        let picture = paint(&file, (8, 4), setter).expect("a drawing");
        picture.pixels().chunks(8).map(<[u8]>::to_vec).collect()
    }

    #[test]
    fn sizes_are_those_of_the_plane() {
        assert_eq!(size("<?xml?><svg width=\"12pt\" height=\"6pt\">"), Some((16.0, 8.0)), "a point of print is 4/3");
        assert_eq!(size("<svg viewBox=\"1 2 30 40\" width=\"5\">"), Some((30.0, 40.0)));
        assert_eq!(size("<svg aria-label=\"a > b\" viewBox=\"0 0 3 4\">"), Some((3.0, 4.0)), "a quoted > ends no tag");
        assert_eq!((size("<html>"), paint("<html>", (8, 4), &none)), (None, None));
        let short = "<svg viewBox=\"0 0 1 1e-36\"></svg>";
        assert_eq!(
            (size(short), paint(short, (8, 4), &none)),
            (None, None),
            "a side too short to be drawn at any size"
        );
    }

    #[test]
    fn shapes_are_filled_and_drawn_in_their_grays() {
        let rows = drawn(
            "<rect x=\"1\" y=\"1\" width=\"2\" height=\"2\" fill=\"#808080\"/><path d=\"M4 2H8\" stroke=\"#000\" stroke-width=\"2\"/>",
            &none,
        );
        assert_eq!(rows[0], [255; 8]);
        assert_eq!(rows[1], [255, 128, 128, 255, 0, 0, 0, 0]);
        let rows = drawn("<g fill=\"#ff0000\" opacity=\".5\" style=\"fill:#000\"><path d=\"M0 0H4V4H0Z\"/></g>", &none);
        assert_eq!(rows[0][..5], [128, 128, 128, 128, 255], "a style's word counts over an attribute's");
        let rows =
            drawn("<path d=\"M0 0H4V4H0Z\" style=\"fill:none\"/><path d=\"M4 0H8V4H4Z\" fill=\"url(#a)\"/>", &none);
        assert!(rows.iter().flatten().all(|pixel| *pixel == 255), "no paint, and a run of colours");
        assert_eq!(
            [gray("white", 9), gray("currentColor", 9), gray("rgb(255, 255, 255)", 9)],
            [Some(255), Some(9), Some(255)]
        );
    }

    #[test]
    fn named_elements_are_drawn_where_they_are_used() {
        let glyph = "<defs><path id=\"a\" d=\"M0 0H1V1H0Z\"/></defs>";
        let rows = drawn(
            &format!(
                "{glyph}<use xlink:href=\"#a\" transform=\"translate(2,3) scale(2,-2)\"/><use href=\"#a\" x=\"6\"/>"
            ),
            &none,
        );
        assert_eq!(rows[1], [255, 255, 0, 0, 255, 255, 255, 255], "turned over and twice as large");
        assert_eq!(rows[0], [255, 255, 255, 255, 255, 255, 0, 255]);
        let own = drawn("<g id=\"a\"><use href=\"#a\"/><path d=\"M0 0H8V4H0Z\"/></g>", &none);
        assert_eq!(own[0], [0; 8], "one that uses itself is drawn once");
        let wide = "<path id=\"a\" d=\"M0 0H8V4H0Z\"/>";
        let first = drawn(&format!("{glyph}<defs>{wide}</defs><use href=\"#a\"/>"), &none);
        assert_eq!(first[0], [0, 255, 255, 255, 255, 255, 255, 255], "the first of two that share a name");
        let whole = drawn(&format!("<g id=\"a\">{glyph}<use href=\"#a\" x=\"6\"/></g>"), &none);
        assert_eq!(whole[0], [255, 255, 255, 255, 255, 255, 0, 255], "that is whole by then");
        let open = drawn("<g><defs><symbol id=\"b\"><g></g><path d=\"M0 0H8V4H0Z\"/></g>", &none);
        assert_eq!(open[0], [0; 8], "what is never closed holds nothing");
        assert_eq!(drawn(&format!("<defs>{wide}</DEFS>"), &none)[0], [255; 8], "whatever the case it is closed in");
        let empty =
            drawn("<style type=\"text/css\"/><g transform=\"translate(4,0)\"><g/><path d=\"M0 0H4V4H0Z\"/></g>", &none);
        assert_eq!(empty[0], [255, 255, 255, 255, 0, 0, 0, 0], "nor does what ends in its own tag");
        let late = "<defs><symbol id=\"b\"><path d=\"M0 0H8V4H0Z\"/>TEXT</symbol></defs>";
        let filled = |text: &str| drawn(&late.replace("TEXT", text), &none)[0][0];
        assert_eq!((filled(""), filled("<foreignObject></foreignObject>")), (255, 0), "nor does a pattern with words");
        let quarter = drawn("<path transform=\"rotate(90 2 2)\" d=\"M0 0H4V1H0Z\"/>", &none);
        assert!(quarter.iter().all(|row| row[..5] == [255, 255, 255, 0, 255]), "{quarter:?}");
    }

    #[test]
    fn clips_and_masks_leave_a_part() {
        let half = "<defs><clipPath id=\"c\"><path transform=\"matrix(1,0,0,-1,0,4)\" d=\"M2 0H4V4H2Z\"/></clipPath><clipPath id=\"t\"><path d=\"M0 0H8L0 4Z\"/></clipPath><clipPath id=\"p\"><path d=\"M1 1L1 1Z\"/></clipPath><mask id=\"m\"><path d=\"M0 0H8V2H0Z\" fill=\"#fff\"/></mask></defs>";
        let all = "<path d=\"M0 0H8V4H0Z\"/>";
        let of = |clip: &str| drawn(&format!("{half}<g {clip}>{all}</g>"), &none);
        assert_eq!(of("clip-path=\"url(#c)\"")[3], [255, 255, 0, 0, 255, 255, 255, 255]);
        let slanted = of("clip-path=\"url(#t)\"");
        assert_eq!((slanted[0][0], slanted[3][7]), (0, 255), "by any outline");
        assert_eq!(of("clip-path=\"url(#p)\""), [[255; 8]; 4], "a single point lets nothing through");
        assert_eq!(of("mask=\"url(#m)\"").iter().map(|row| row[0]).collect::<Vec<_>>(), [0, 0, 255, 255]);
        let ring = "d=\"M0 0H8V4H0ZM2 0H6V4H2Z\"";
        let filled = drawn(&format!("<path fill-rule=\"nonzero\" clip-rule=\"evenodd\" {ring}/>"), &none);
        assert_eq!(filled[0], [0; 8], "the rule of a clip is not that of an area that is filled");
        let clipped = format!("<clipPath id=\"r\" style=\"clip-rule: evenodd\"><path {ring}/></clipPath>");
        let clipped = drawn(&format!("{clipped}<g clip-path=\"url(#r)\">{all}</g>"), &none);
        assert_eq!(clipped[0], [0, 0, 255, 255, 255, 255, 0, 0], "and holds for all that is in it");
    }

    #[test]
    fn hostile_drawings_end() {
        let rect = |attributes: &str| {
            drawn(&format!("<rect width=\"1e30\" height=\"4\" stroke=\"#000\" {attributes}/>"), &none)[3][7]
        };
        let round = "stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-width";
        for odd in ["1e30", "NaN", "1e39"] {
            rect(&format!(
                "stroke-dasharray=\"2\" {round}=\"{odd}\" transform=\"matrix({odd},{odd},{odd},{odd},0,0)\""
            ));
        }
        assert_eq!(rect(&format!("{round}=\"1e30\"")), 0, "a pen wider than all there is");
        let vast = format!("<path d=\"M0 0L1 1\" transform=\"scale(1e20)\" stroke=\"#000\" {round}=\"1\"/>");
        assert_eq!(drawn(&vast, &none)[0], [0; 8], "or made so wide");
        let dashed = "<rect width=\"100%\" height=\"100%\" stroke=\"#000\" stroke-dasharray=\"2\"/>";
        assert_eq!(drawn(dashed, &none)[0], [255; 8], "a rectangle whose sides are not told has none");
        let doubled = |at: usize| format!("<g id=\"a{}\"><use href=\"#a{at}\"/><use href=\"#a{at}\"/></g>", at + 1);
        let levels: String = (0..60).map(doubled).collect();
        let long = "0".repeat(outline::GROWTH_LEAST / 1000);
        let used = format!("<defs><path id=\"a0\" class=\"{long}\"/>{levels}</defs><use href=\"#a60\"/>");
        drawn(&used, &none);
        let all = "<path d=\"M0 0H8V4H0Z\"/>";
        let clip = format!("<clipPath id=\"c\" class=\"{long}\"></clipPath>");
        let clipped =
            |uses: usize| drawn(&[&clip, &*"<g clip-path=\"url(#c)\"></g>".repeat(uses), all].concat(), &none)[0][0];
        assert_eq!([1, 2000].map(clipped), [0, 255], "a clip is paid for each time it is read");
        let deep = 2 * html::DEEPEST;
        drawn(&["<g>".repeat(deep), "</g>".repeat(deep)].concat(), &none);
        let mut vast = png::encode(1, 1, &[0]);
        // Two headers of this size claim as many pixels as the least of files may paint.
        [18, 22].into_iter().for_each(|at| vast[at..at + 2].copy_from_slice(&8192u16.to_be_bytes()));
        let vast =
            format!("<image width=\"8\" height=\"4\" href=\"data:image/png;base64,{}\"/>", base64::encode(&vast));
        let after = |images: usize| drawn(&[&vast.repeat(images), all].concat(), &none)[0][0];
        assert_eq!([0, 1, 2].map(after), [0, 0, 255], "what a picture claims to be is paid for, whatever it is");
        let bare = |depth: usize| {
            let (size, purse) = ((1024, 1024), Purse::of(0));
            let (tokens, ends, names, depth) = (Vec::new(), Vec::new(), Names::new(), Cell::new(depth));
            Drawing { tokens, ends, names, size, setter: &none, depth, purse }
        };
        let masked = |depth: usize| bare(depth).mask().is_some();
        assert_eq!([1, 127, 128].map(masked), [true, true, false], "masks within masks are no more than are held");
        let photograph = base64::encode(include_bytes!("../../assets/pictures/baseline_420.jpg"));
        let image = format!("width=\"1e9\" height=\"1e9\" href=\"data:image/jpeg;base64,{photograph}\"");
        let is_left = |bytes: usize| {
            let (drawing, mut picture) = (bare(0), Picture::new(1, 1, WHITE));
            let clip = Clip { area: picture.area(), mask: None };
            drawing.purse.spend(outline::GROWTH_LEAST - bytes);
            drawing.draw(0, "image", &image, (&Style::default(), &Map::SAME, &clip), &mut picture);
            drawing.purse.spend(0)
        };
        // Its 72 by 52 pixels lie in units that reach to 96 by 64, of which 16 cost a byte.
        assert_eq!([384, 385].map(is_left), [false, true], "an image that does not fit was unpacked all the same");
    }

    #[test]
    fn pictures_lie_where_their_map_leads() {
        let data = base64::encode(&png::encode(2, 1, &[0, 100]));
        let image = format!(
            "<image transform=\"matrix(2,0,0,2,1,1)\" width=\"2\" height=\"1\" xlink:href=\"data:image/png;base64,{data}\"/>"
        );
        let rows = drawn(&image, &none);
        assert_eq!(rows[1], [255, 0, 0, 100, 100, 255, 255, 255]);
        assert_eq!((&rows[0], &rows[2], &rows[3]), (&vec![255; 8], &rows[1], &rows[0]));
        let [jpeg, webp]: [&[u8]; 2] = [
            include_bytes!("../../assets/pictures/baseline_444.jpg"),
            include_bytes!("../../assets/pictures/lossy_fine.webp"),
        ];
        for (kind, photograph) in [("jpeg", jpeg), ("webp", webp)] {
            let data = base64::encode(photograph);
            let image = format!("<image width=\"8\" height=\"4\" href=\"data:image/{kind};base64,{data}\"/>");
            assert!(drawn(&image, &none).concat().iter().any(|pixel| *pixel < 100), "a file of {kind} is read as well");
        }
    }

    #[test]
    fn words_fill_their_box_and_no_more() {
        // Letters of four by two pixels, of an em of four, with white around them.
        let setter = |words: &str, ems: f32, lines: usize| {
            assert_eq!((words, lines), ("A & b", if ems == 2.0 { 2 } else { 1 }), "as many lines as its height takes");
            let mut set = Picture::new(6, 6, WHITE);
            set.fill(&Rect { left: 1, top: 2, width: 4, height: 2 }, BLACK);
            Some((set, 4.0))
        };
        let words = |em: &str| {
            let words = format!("<foreignObject width=\"4\" height=\"4\" font-size=\"{em}\">A &amp; b</foreignObject>");
            drawn(&words, &setter)
        };
        let row = [0, 0, 0, 0, 255, 255, 255, 255];
        let set = words("4");
        assert_eq!((&set[0], &set[1], &set[2], &set[3]), (&vec![255; 8], &row.to_vec(), &row.to_vec(), &vec![255; 8]));
        assert_eq!(words("8"), set, "words that are too large for it are made to fit");
        let small: usize = words("2").iter().flatten().filter(|pixel| **pixel < 255).count();
        assert_eq!(small, 2, "and smaller ones stay so");
    }
}
