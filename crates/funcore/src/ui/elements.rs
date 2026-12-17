use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::format::markdown::Style;
use crate::gfx::face::{Fonts, LOWER, RAISE};
use crate::gfx::font::{PIXEL, Strike};
use crate::gfx::picture::Picture;
use crate::gfx::{Rect, drawing};
use crate::input::touch::Point;
use crate::ui::look::{Chrome, Look, Type};

/// Nothing that is tapped is smaller than this: 9 mm at 300 pixels an inch.
pub const TARGET: i32 = 106;
/// The thinnest line, and the room around and between what is painted.
pub const HAIRLINE: i32 = 2;
pub const PAD: i32 = 16;
/// How wide the bracket before an entry of a list is.
const BRACKET: i32 = 3 * PAD / 2;
const RULE: i32 = 6;
/// How far a frame around the page keeps everything from the panel's edge, and how far its corners step in.
const RIM: i32 = 3 * PAD / 2;
const STEP: i32 = PAD;
/// The squares a band of dots is made of, each with a dot in its middle and a quarter of one in each corner, and a dot's radius.
const DOTS: i32 = PAD;
const DOT: i32 = 5;
const ELLIPSIS: char = '\u{2026}';
/// The paper's name, as its front page and the sleep screens have it.
pub const NAME: &str = "Voyagex";
/// What stands between two facts of a line.
pub const BETWEEN: &str = " \u{B7} ";
/// What a tap on the header of every screen opens, and what those at the left of its foot do.
const MENU: &str = "Menu";
const BACK: &str = "Back";
const HOME: &str = "Home";
/// The most lines the name of a section takes in its part of the foot, and the widest number of a page, which stands between the two.
const SECTION_LINES: usize = 2;
const WIDEST_TURN: &str = "00 / 00";

/// A picture being painted in a look.
pub struct Canvas<'a> {
    pub picture: &'a mut Picture,
    pub fonts: &'a Fonts,
    pub look: &'a Look,
}

/// What a screen's chrome leaves for its content, between its margins and as wide as the chrome lets anything be, and where the chrome is tapped.
pub struct Framed {
    pub content: Rect,
    pub wide: Rect,
    pub taps: Taps,
    number: Number,
}

/// Where the number of the page that is shown stands at the foot: in the middle of this area's width, on a baseline, in a gray.
struct Number {
    area: Rect,
    baseline: i32,
    ink: u8,
}

/// What of a screen's chrome a finger meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Menu,
    /// The word at this place among those for what can be done about the screen's state.
    Status(usize),
    Back,
    Home,
    /// The word at this place among those for what the screen does, at the right of its foot.
    Action(usize),
    /// The section at this place.
    Section(usize),
}

/// Where a screen's chrome is tapped; what is not there is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taps {
    /// Above this lies the header.
    pub top: i32,
    pub status: [Rect; 2],
    pub back: Rect,
    pub home: Rect,
    pub actions: [Rect; 2],
    pub sections: [Rect; 2],
}

impl Taps {
    pub fn at(&self, at: Point) -> Option<Touch> {
        let among =
            |areas: &[Rect; 2], touch: fn(usize) -> Touch| areas.iter().position(|area| at.is_in(area)).map(touch);
        among(&self.status, Touch::Status)
            .or(at.is_in(&self.back).then_some(Touch::Back))
            .or(at.is_in(&self.home).then_some(Touch::Home))
            .or(among(&self.actions, Touch::Action))
            .or(among(&self.sections, Touch::Section))
            .or((at.y < self.top).then_some(Touch::Menu))
    }
}

/// What stands at a screen's foot.
#[derive(Clone, Copy, Debug)]
pub enum Foot<'a> {
    /// The ways back and home, and up to two words for what the screen does.
    Back { actions: [&'a str; 2] },
    /// The front page's two sections, the one at this place open.
    Sections { names: [&'a str; 2], open: usize },
}

impl Default for Foot<'_> {
    fn default() -> Self {
        Self::Back { actions: [""; 2] }
    }
}

/// The words of a screen's chrome.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame<'a> {
    pub title: &'a str,
    /// What stands before the menu's name.
    pub note: &'a str,
    /// What is the case, and up to two words for what can be done about it: a row under the title, on the front page in place of the note.
    pub status: Option<(&'a str, [&'a str; 2])>,
    pub foot: Foot<'a>,
}

/// The whole pixels that so many 64ths of one take.
fn whole(width: i32) -> i32 {
    (width + PIXEL - 1) / PIXEL
}

impl Canvas<'_> {
    pub fn area(&self) -> Rect {
        self.picture.area()
    }

    fn strike(&self, kind: Type) -> Option<Strike<'_>> {
        self.fonts.strike(kind.face, kind.em)
    }

    /// The width of text in 64ths of a pixel.
    pub fn measure(&self, kind: Type, text: &str) -> i32 {
        self.strike(kind).map_or(0, |strike| strike.width(text))
    }

    /// The width of text in pixels.
    pub fn width(&self, kind: Type, text: &str) -> i32 {
        whole(self.measure(kind, text))
    }

    /// From a baseline up to the top of the tallest letters, and from one baseline to the next.
    pub fn ascent(&self, kind: Type) -> i32 {
        i32::from(kind.em) * kind.face.ascent_fifths() / 5
    }

    pub fn line(&self, kind: Type) -> i32 {
        self.ascent(kind) * 5 / 4
    }

    /// The baseline of text in the middle of an area, a little above it, as what hangs below a baseline weighs less; the first of several, the last of which lies `further` below it.
    pub fn middle(&self, kind: Type, area: &Rect, further: i32) -> i32 {
        let ascent = self.ascent(kind);
        area.top + (area.height - further + ascent) / 2 - ascent / 6
    }

    /// Sets text from a pixel on a baseline in a gray, and returns the pixel it ends at.
    pub fn text_in(&mut self, kind: Type, x: i32, baseline: i32, text: &str, gray: u8) -> i32 {
        match self.fonts.strike(kind.face, kind.em) {
            Some(strike) => whole(strike.draw(self.picture, x * PIXEL, baseline, text, gray)),
            None => x,
        }
    }

    pub fn text(&mut self, kind: Type, x: i32, baseline: i32, text: &str) -> i32 {
        self.text_in(kind, x, baseline, text, self.look.ink)
    }

    pub fn centred(&mut self, kind: Type, area: &Rect, baseline: i32, text: &str) {
        self.text(kind, area.left + (area.width - self.width(kind, text)) / 2, baseline, text);
    }

    pub fn flush_right(&mut self, kind: Type, right: i32, baseline: i32, text: &str) {
        self.text(kind, right - self.width(kind, text), baseline, text);
    }

    /// Sets a run of an article's text at 64ths of a pixel, with a hyphen after it where its line breaks a word.
    pub fn run(&mut self, style: Style, x: i32, baseline: i32, text: &str, is_hyphenated: bool) {
        let (kind, look) = (self.look.of(style), self.look);
        let Some(strike) = self.fonts.strike(kind.face, kind.em) else { return };
        let em = i32::from(look.regular.em);
        let baseline = match style {
            Style::Raised => baseline - em * RAISE / 1000,
            Style::Lowered => baseline + em * LOWER / 1000,
            _ => baseline,
        };
        let mut end = strike.draw(self.picture, x, baseline, text, look.ink);
        if is_hyphenated {
            end = strike.draw(self.picture, end, baseline, "-", look.ink);
        }
        match style {
            Style::Strong if look.smear > 0 => {
                strike.draw(self.picture, x + look.smear * PIXEL, baseline, text, look.ink);
            }
            Style::Emphasis if look.smear > 0 => {
                let under =
                    Rect { left: x / PIXEL, top: baseline + look.smear, width: (end - x) / PIXEL, height: look.smear };
                self.picture.fill(&under, look.ink);
            }
            _ => {}
        }
    }

    /// The text, or as much of it as the width takes with an ellipsis after it.
    pub fn fitted(&self, kind: Type, text: &str, width: i32) -> String {
        if self.width(kind, text) <= width {
            return text.into();
        }
        let (Some(strike), Some((last, _))) = (self.strike(kind), text.char_indices().next_back()) else {
            return String::new();
        };
        let (mut pen, mut before) = (0, None);
        // Where the longest beginning ends that fits with the ellipsis after its last letter.
        let mut end = (whole(strike.step(None, ELLIPSIS)) <= width).then_some(0);
        for (at, character) in text[..last].char_indices() {
            pen += strike.step(before.replace(character), character);
            if !character.is_whitespace() && whole(pen + strike.step(before, ELLIPSIS)) <= width {
                end = Some(at + character.len_utf8());
            }
        }
        end.map_or_else(String::new, |end| text[..end].chars().chain([ELLIPSIS]).collect())
    }

    /// Texts with what stands between two of them in lines of the width, the last of at most `most` lines holding all that are left; `first` sets the one a line begins with.
    fn joined<'t>(
        &self,
        kind: Type,
        texts: impl Iterator<Item = &'t str>,
        between: &str,
        (width, most): (i32, usize),
        first: impl Fn(&'t str) -> String,
    ) -> Vec<String> {
        let strike = self.strike(kind);
        let further =
            |line: &str, text: &str| strike.as_ref().map_or(0, |strike| strike.further(line.chars().next_back(), text));
        let (mut lines, mut pen): (Vec<String>, i32) = (Vec::new(), 0);
        for text in texts {
            let is_last = lines.len() == most;
            if let Some(line) = lines.last_mut() {
                let end = pen + further(line, between) + further(between, text);
                if whole(end) <= width || is_last {
                    line.extend([between, text]);
                    pen = end;
                    continue;
                }
            }
            let line = first(text);
            pen = further("", &line);
            lines.push(line);
        }
        lines
    }

    /// The text in lines of the width, word by word; a word wider than a line is cut, as is the last of at most `most` lines where it is too long.
    pub fn wrapped(&self, kind: Type, text: &str, width: i32, most: usize) -> Vec<String> {
        let words = text.split_ascii_whitespace();
        let mut lines = self.joined(kind, words, " ", (width, most), |word| self.fitted(kind, word, width));
        if let Some(last) = lines.last_mut() {
            *last = self.fitted(kind, last, width);
        }
        lines
    }

    /// Facts as lines of labels with dots between them, an empty one left out; a line ends between two facts, and a fact wider than a line is cut.
    pub fn facts(&self, facts: &[String], width: i32) -> Vec<String> {
        let label = self.look.label;
        let told = facts.iter().map(String::as_str).filter(|fact| !fact.is_empty());
        self.joined(label, told, BETWEEN, (width, usize::MAX), |fact| self.fitted(label, fact, width))
    }

    /// Facts as one line of labels with dots between them, an empty one left out; where they are too long together the first is cut.
    pub fn told(&self, facts: &[String], width: i32) -> String {
        let label = self.look.label;
        let mut told = facts.iter().map(String::as_str).filter(|fact| !fact.is_empty());
        let first = told.next().unwrap_or_default();
        let others: String = told.flat_map(|fact| [BETWEEN, fact]).collect();
        let line = self.fitted(label, first, width - self.width(label, &others)) + &others;
        self.fitted(label, line.strip_prefix(BETWEEN).unwrap_or(&line), width)
    }

    pub fn fill(&mut self, area: &Rect, gray: u8) {
        self.picture.fill(area, gray);
    }

    /// How far what a bracket holds stands in from its area's left and from its right.
    pub fn held(&self) -> [i32; 2] {
        [BRACKET + PAD / 2, if self.look.chrome == Chrome::Panels { BRACKET } else { 0 }]
    }

    /// Paints over an area, at its left, the bracket that holds its lines together, in the theme's manner.
    pub fn bracket(&mut self, area: &Rect) {
        let (ink, arm) = (self.look.ink, BRACKET * 5 / 8);
        match self.look.chrome {
            Chrome::Bare => self.brace(area),
            // The thick and the thin line that stand between a newspaper's columns.
            Chrome::Ruled => {
                for (from, width) in [(0, RULE), (2 * RULE - HAIRLINE, HAIRLINE)] {
                    self.picture.fill(&Rect { left: area.left + from, width, ..*area }, ink);
                }
            }
            // A dash for each line of text, the first and the last with a corner.
            Chrome::Inverse => {
                const DASHES: i32 = 4;
                let pen = RULE * 2 / 3;
                for dash in 0..DASHES {
                    let [top, bottom] = [dash, dash + 1].map(|dash| area.top + (area.height + PAD / 2) * dash / DASHES);
                    self.picture.fill(&Rect { left: area.left, top, width: pen, height: bottom - top - PAD / 2 }, ink);
                }
                for top in [area.top, area.bottom() - pen] {
                    self.picture.fill(&Rect { left: area.left, top, width: arm, height: pen }, ink);
                }
            }
            // A scroll bar, as wide as whole squares let it be.
            Chrome::Windows => {
                let square = self.look.smear;
                let bar = Rect { width: (BRACKET - square) / square * square, ..*area };
                self.weave(&bar, |x, y| ((x - bar.left) / square + (y - bar.top) / square) % 2 == 0);
                self.picture.frame(&bar, square, ink);
            }
            Chrome::Poster => self.picture.fill(&Rect { width: RULE, ..*area }, ink),
            // One square bracket within another.
            Chrome::Gilded => {
                for (by, line) in [(0, RULE / 2), (RULE, RULE / 2)] {
                    let (left, height) = (area.left + by, area.height - 2 * by);
                    self.picture.fill(&Rect { left, top: area.top + by, width: line, height }, ink);
                    for top in [area.top + by, area.bottom() - by - line] {
                        self.picture.fill(&Rect { left, top, width: arm - by, height: line }, ink);
                    }
                }
            }
            Chrome::Panels => {
                let room = 3 * PAD / 4;
                self.panel(&Rect { top: area.top - room, height: area.height + 2 * room + RULE, ..*area });
            }
        }
    }

    /// Paints a brace at the left of an area, which swells in the middle of each half and tapers to its ends and its point.
    fn brace(&mut self, area: &Rect) {
        // The line around its shape lies half outside of that.
        let (line, height, swell) = (HAIRLINE as f32 / 2.0, area.height as f32, RULE as f32 / 2.0);
        let (right, top, middle, bottom) = (BRACKET as f32 - line, line, height / 2.0, height - line);
        // Down one side of it and up the other, over the heights at which its curves meet and those of their handles.
        let heights = [0.1, 0.25, 0.4, 0.6, 0.75, 0.9].map(|part| height * part);
        let side = |x: f32, [a, b, c, d, e, f]: [f32; 6], [from, to]: [f32; 2]| {
            format!(
                "C{x} {from} {x} {a} {x} {b}C{x} {c} {x} {middle} 0 {middle}C{x} {middle} {x} {d} {x} {e}C{x} {f} {x} {to} {right} {to}"
            )
        };
        let stem = right * 5.0 / 8.0;
        let mut back = heights;
        back.reverse();
        let path = [side(stem - swell, heights, [top, bottom]), side(stem + swell, back, [bottom, top])].concat();
        // No drawing is made more than twice as high as it is wide.
        let width = BRACKET.max((area.height + 1) / 2);
        let file = format!(
            "<svg viewBox=\"0 0 {width} {height}\"><path d=\"M{right} {top}{path}Z\" stroke=\"black\" stroke-width=\"{HAIRLINE}\"/></svg>",
        );
        if let Some(drawn) = drawing::paint(&file, width as usize, &|_, _, _| None) {
            self.picture.draw(area.left, area.top, &drawn);
        }
    }

    /// Paints an empty box with a thick line around it, which throws a shadow within the area.
    pub fn panel(&mut self, area: &Rect) {
        let look = self.look;
        let sheet = Rect { width: area.width - RULE, height: area.height - RULE, ..*area };
        self.picture.fill(&Rect { left: sheet.left + RULE, top: sheet.top + RULE, ..sheet }, look.ink);
        self.picture.fill(&sheet, look.ground);
        self.picture.frame(&sheet, RULE * 2 / 3, look.ink);
    }

    /// Paints dots over an area, in rows that stand between each other.
    pub fn dots(&mut self, area: &Rect) {
        let near = |x: i32, y: i32, shift: i32| {
            let off = |place: i32| (place + shift).rem_euclid(DOTS) - DOTS / 2;
            off(x) * off(x) + off(y) * off(y) <= DOT * DOT
        };
        self.weave(area, |x, y| near(x, y, 0) || near(x, y, DOTS / 2));
    }

    /// Paints a pattern over an area: the pixels that are dark in it.
    fn weave(&mut self, area: &Rect, is_dark: impl Fn(i32, i32) -> bool) {
        let (look, area) = (self.look, area.meet(&self.area()));
        let width = self.picture.width();
        let pixels = self.picture.pixels_mut();
        for y in area.rows() {
            for x in area.columns().filter(|x| is_dark(*x, y)) {
                pixels[y as usize * width + x as usize] = look.ink;
            }
        }
    }

    /// Paints a diamond around a point.
    fn diamond(&mut self, (x, y): (i32, i32), radius: i32, gray: u8) {
        for row in -radius..=radius {
            let reach = radius - row.abs();
            self.picture.fill(&Rect { left: x - reach, top: y + row, width: 2 * reach + 1, height: 1 }, gray);
        }
    }

    /// Paints the double frame around the page.
    pub fn rim(&mut self) {
        self.stepped(RIM - 2 * RULE, RULE / 2);
        self.stepped(RIM - RULE / 2, HAIRLINE);
    }

    /// Paints a frame around the page that far from the panel's edge, its corners stepped in.
    fn stepped(&mut self, by: i32, line: i32) {
        let (area, ink) = (self.area(), self.look.ink);
        let (right, bottom) = (area.width - by, area.height - by);
        for top in [by, bottom - line] {
            self.picture.fill(&Rect { left: by + STEP, top, width: right - by - 2 * STEP, height: line }, ink);
        }
        for left in [by, right - line] {
            self.picture.fill(&Rect { left, top: by + STEP, width: line, height: bottom - by - 2 * STEP }, ink);
        }
        for (left, across) in [(by + STEP, by), (right - STEP - line, right - STEP)] {
            for (top, down) in [(by + STEP, by), (bottom - STEP - line, bottom - STEP)] {
                self.picture.fill(&Rect { left, top: down, width: line, height: STEP }, ink);
                self.picture.fill(&Rect { left: across, top, width: STEP, height: line }, ink);
            }
        }
    }

    /// A box to tap, its word in the middle.
    pub fn button(&mut self, area: &Rect, kind: Type, word: &str) {
        let (look, inner) = (self.look, area.inset(PAD / 2));
        let (ink, ground) = match look.chrome {
            Chrome::Inverse => (look.ground, look.ink),
            _ => (look.ink, look.ground),
        };
        self.picture.fill(&inner, ground);
        match look.chrome {
            Chrome::Panels => self.panel(&inner),
            Chrome::Bare => self.picture.frame(&inner, HAIRLINE, look.ink),
            _ => self.picture.frame(&inner, RULE / 2, look.ink),
        }
        if look.chrome == Chrome::Gilded {
            self.picture.frame(&inner.inset(RULE), HAIRLINE, look.ink);
        }
        if look.chrome == Chrome::Windows {
            // A rounded button: its corners are taken off.
            for (x, y) in [(0, 0), (1, 0), (0, 1)] {
                let corner = RULE / 2;
                for (left, top) in [
                    (inner.left + x * corner, inner.top + y * corner),
                    (inner.right() - (x + 1) * corner, inner.top + y * corner),
                    (inner.left + x * corner, inner.bottom() - (y + 1) * corner),
                    (inner.right() - (x + 1) * corner, inner.bottom() - (y + 1) * corner),
                ] {
                    self.picture.fill(&Rect { left, top, width: corner, height: corner }, look.ground);
                }
            }
        }
        let left = inner.left + (inner.width - self.width(kind, word)) / 2;
        self.text_in(kind, left, self.middle(kind, &inner, 0), word, ink);
    }

    /// Paints a desktop of squares over the ground, and on it a window with its shadow.
    pub fn desktop(&mut self, window: &Rect) {
        let (look, area, square) = (self.look, self.area(), self.look.smear);
        for top in [0, square] {
            for left in (top..area.width).step_by(2 * square as usize) {
                self.picture.fill(&Rect { left, top, width: square, height: square }, look.ink);
            }
        }
        // Two lines of squares are the whole pattern.
        let pattern = 2 * square as usize * self.picture.width();
        let pixels = self.picture.pixels_mut();
        for at in (pattern..pixels.len()).step_by(pattern) {
            pixels.copy_within(..pattern.min(pixels.len() - at), at);
        }
        self.picture.fill(&Rect { left: window.left + 2 * square, top: window.top + 2 * square, ..*window }, look.ink);
        self.picture.fill(window, look.ground);
        self.picture.frame(window, square, look.ink);
    }

    /// Paints words for what can be done, the last of them up to a place at the right, and returns where each is tapped, in the rows of this area: half of what lies between two is each one's, and at the panel's edge all there is.
    fn words(&mut self, words: [&str; 2], right: i32, baseline: i32, rows: &Rect, ink: u8) -> [Rect; 2] {
        let label = self.look.label;
        let (mut taps, mut end, mut till) = ([Rect::default(); 2], right, self.area().right());
        for (place, word) in words.into_iter().enumerate().rev().filter(|(_, word)| !word.is_empty()) {
            let left = end - self.width(label, word);
            self.text_in(label, left, baseline, word, ink);
            let from = (left - TARGET / 4).min(till - TARGET);
            taps[place] = Rect { left: from, width: till - from, ..*rows };
            (end, till) = (left - TARGET / 2, from);
        }
        taps
    }

    /// Paints a row of state from a place on, as wide as it is told: what is the case at its left, and at its right the words for what can be done about it, or in the menu a box with the one there is. Returns the row, and where each word is tapped.
    pub fn status(&mut self, column: &Rect, (told, words): (&str, [&str; 2]), is_boxed: bool) -> (Rect, [Rect; 2]) {
        let (look, label) = (self.look, self.look.label);
        let beside = if is_boxed { 4 * PAD } else { TARGET / 2 };
        let taken = words.map(|word| if word.is_empty() { 0 } else { (self.width(label, word) + beside).max(TARGET) });
        let lines = self.wrapped(label, told, column.width - taken[0] - taken[1] - PAD, usize::MAX);
        let (line, count) = (self.line(label), lines.len() as i32);
        let row = Rect { height: TARGET.max(count * line + PAD), ..*column };
        let ink = if look.chrome == Chrome::Inverse && !is_boxed { look.ground } else { look.ink };
        let first = self.middle(label, &row, (count - 1) * line);
        for (place, shown) in lines.iter().enumerate() {
            self.text_in(label, row.left, first + place as i32 * line, shown, ink);
        }
        let place = Rect { top: row.top + (row.height - TARGET) / 2, height: TARGET, ..row };
        if !is_boxed {
            return (row, self.words(words, row.right(), self.middle(label, &place, 0), &place, ink));
        }
        // A box has its line half a step within it.
        let button = Rect { left: row.right() - taken[0] + PAD / 2, width: taken[0], ..place };
        if taken[0] > 0 {
            self.button(&button, label, words[0]);
        }
        (row, [button, Rect::default()])
    }

    /// Paints the line that parts what a screen is run with from what it shows, or two kinds of the latter, down to a place.
    pub fn part(&mut self, column: &Rect, bottom: i32) {
        let look = self.look;
        match look.chrome {
            Chrome::Ruled | Chrome::Panels => {
                self.picture.fill(&Rect { top: bottom - RULE, height: RULE, ..*column }, look.ink);
            }
            Chrome::Poster => {
                let bar = Rect { top: bottom - 2 * RULE, width: TARGET, height: 2 * RULE, ..*column };
                self.picture.fill(&bar, look.ink);
            }
            Chrome::Gilded => {
                for top in [bottom - HAIRLINE, bottom - HAIRLINE - RULE] {
                    self.picture.fill(&Rect { top, height: HAIRLINE, ..*column }, look.ink);
                }
                let middle = (column.left + column.width / 2, bottom - HAIRLINE - RULE / 2);
                self.diamond(middle, 2 * RULE + HAIRLINE, look.ground);
                self.diamond(middle, 3 * RULE / 2, look.ink);
            }
            _ => self.picture.fill(&Rect { top: bottom - HAIRLINE, height: HAIRLINE, ..*column }, look.ink),
        }
    }

    /// Paints a screen's chrome over the whole picture, and returns what it leaves for the content.
    pub fn frame(&mut self, frame: &Frame) -> Framed {
        let (look, area) = (self.look, self.area());
        self.picture.fill(&area, look.ground);
        let label = look.label;
        let (label_line, label_ascent) = (self.line(label), self.ascent(label));
        let column = Rect { left: look.margin, top: 0, width: area.width - 2 * look.margin, height: area.height };
        // A window stands in from the panel's edge by half a margin, and its content from the window's by a whole one.
        let inset = if look.chrome == Chrome::Windows { look.margin / 2 } else { 0 };
        let inner = Rect { left: column.left + inset, width: column.width - 2 * inset, ..column };
        // What a frame around the page takes above and below, and at its sides.
        let (rim, side) = if look.chrome == Chrome::Gilded { (RIM, RIM + STEP) } else { (0, 0) };
        // The front page tells its state where the date stands, so that nothing on it moves.
        let is_front = matches!(frame.foot, Foot::Sections { .. });
        let state = frame.status.filter(|_| !is_front);
        let news = frame.status.filter(|_| is_front).map(|(told, [word, _])| [word, " ", told].concat());
        let dated = news.as_deref().unwrap_or(frame.note);
        let note = if dated.is_empty() { MENU.into() } else { [dated, BETWEEN, MENU].concat() };
        let gap = self.width(label, WIDEST_TURN);
        // The masthead's face is the paper's name's alone, which the front page has. A foot of one line is as high on every screen, so that the page's number stands at one place.
        let (face, names, foot_height) = match frame.foot {
            Foot::Back { .. } => (look.title, Vec::new(), label_line + 2 * PAD),
            Foot::Sections { names, .. } => {
                let width = (area.width - 2 * (inset + side) - gap) / 2 - PAD;
                let names = Vec::from(names.map(|name| self.wrapped(label, name, width, SECTION_LINES)));
                let lines = names.iter().map(Vec::len).max().unwrap_or(0);
                (look.masthead, names, lines as i32 * label_line + 2 * PAD)
            }
        };
        let is_masthead = matches!(look.chrome, Chrome::Ruled | Chrome::Gilded) && is_front;
        let beside = if is_masthead { 0 } else { self.width(label, &note) + 2 * PAD };
        let title = self.fitted(face, frame.title, column.width - beside);
        // What the foot lies on, and the line over it.
        let floor = Rect {
            left: side,
            top: area.height - rim - foot_height,
            width: area.width - 2 * side,
            height: foot_height,
        };
        let brink = if look.chrome == Chrome::Panels { RULE } else { HAIRLINE };
        let edge = Rect { top: floor.top, height: brink, ..if is_front { floor } else { column } };
        let mut status = [Rect::default(); 2];
        let (header, floor) = match look.chrome {
            Chrome::Bare | Chrome::Ruled | Chrome::Poster | Chrome::Gilded => {
                let mut bottom = rim + (TARGET + PAD).max(self.line(face) + PAD);
                if look.chrome == Chrome::Gilded {
                    self.rim();
                }
                if is_masthead {
                    self.centred(face, &column, rim + PAD + self.ascent(face), &title);
                    let top = rim + PAD + self.line(face);
                    self.text(label, column.left, top + label_ascent, dated);
                    self.flush_right(label, column.right(), top + label_ascent, MENU);
                    bottom = top + label_line + PAD / 2 + RULE;
                } else {
                    let baseline = self.middle(face, &Rect { top: rim, height: bottom - rim, ..column }, 0);
                    self.text(face, column.left, baseline, &title);
                    self.flush_right(label, column.right(), baseline, &note);
                }
                if let Some(state) = state {
                    let (row, taps) = self.status(&Rect { top: bottom - PAD, ..column }, state, false);
                    (bottom, status) = (row.bottom(), taps);
                }
                match look.chrome {
                    // The bar runs off the page at its right.
                    Chrome::Poster => {
                        let (top, width) = (bottom - 2 * RULE, area.width - column.left);
                        self.picture.fill(&Rect { top, width, height: 2 * RULE, ..column }, look.ink);
                    }
                    _ => self.part(&column, bottom),
                }
                self.picture.fill(&edge, look.ink);
                (bottom, floor)
            }
            Chrome::Panels => {
                let mut bottom = TARGET.max(self.line(face) + PAD) + PAD;
                self.dots(&Rect { height: bottom - RULE, ..area });
                self.picture.fill(&Rect { top: bottom - RULE, height: RULE, ..area }, look.ink);
                for (kind, words, is_first) in [(face, &title, true), (label, &note, false)] {
                    let width = self.width(kind, words);
                    let left = if is_first { column.left } else { column.right() - width };
                    let sheet =
                        Rect { left: left - PAD, top: PAD, width: width + 2 * PAD, height: bottom - 2 * PAD - RULE };
                    self.panel(&Rect { width: sheet.width + RULE, height: sheet.height + RULE, ..sheet });
                    self.text(kind, left, self.middle(kind, &sheet, 0), words);
                }
                if let Some(state) = state {
                    let (row, taps) = self.status(&Rect { top: bottom, ..column }, state, false);
                    (bottom, status) = (row.bottom(), taps);
                    self.part(&column, bottom);
                }
                self.picture.fill(&edge, look.ink);
                (bottom, floor)
            }
            Chrome::Inverse => {
                let mut band = Rect { height: TARGET, ..area };
                if let Some(state) = state {
                    // The words of the row make the band's height, so they are set once to know it and once more on the band.
                    let place = Rect { top: TARGET - PAD, ..column };
                    band.height = self.status(&place, state, false).0.bottom() + PAD;
                    self.picture.fill(&band, look.ink);
                    status = self.status(&place, state, false).1;
                } else {
                    self.picture.fill(&band, look.ink);
                }
                let baseline = self.middle(face, &Rect { height: TARGET, ..column }, 0);
                self.text_in(face, column.left, baseline, &title, look.ground);
                self.text_in(label, column.right() - self.width(label, &note), baseline, &note, look.ground);
                self.picture.fill(&floor, look.ink);
                (band.bottom(), floor)
            }
            Chrome::Windows => {
                let square = look.smear;
                let menu = Rect { height: self.line(look.title) + PAD, ..area };
                let window = Rect {
                    left: inset,
                    top: menu.bottom() + square + inset,
                    width: area.width - 2 * inset,
                    height: area.height - menu.bottom() - square - 2 * inset,
                };
                self.desktop(&window);
                self.picture.fill(&menu, look.ground);
                self.picture.fill(&Rect { top: menu.bottom(), height: square, ..area }, look.ink);
                let menu_baseline = menu.top + PAD / 2 + self.ascent(look.title);
                self.text(look.title, look.margin, menu_baseline, NAME);
                self.flush_right(label, area.width - look.margin, menu_baseline, &note);

                let bar = Rect { height: TARGET, ..window };
                for y in (bar.top + 3 * square..bar.bottom() - 2 * square).step_by(2 * square as usize) {
                    let stripe =
                        Rect { left: bar.left + 2 * square, top: y, width: bar.width - 4 * square, height: square };
                    self.picture.fill(&stripe, look.ink);
                }
                self.picture.fill(&Rect { top: bar.bottom() - square, height: square, ..bar }, look.ink);
                let title = self.fitted(look.title, frame.title, bar.width - 2 * TARGET);
                let title_width = self.width(look.title, &title) + 2 * PAD;
                let patch = Rect {
                    left: bar.left + (bar.width - title_width) / 2,
                    top: bar.top + square,
                    width: title_width,
                    height: bar.height - 2 * square,
                };
                self.picture.fill(&patch, look.ground);
                self.centred(look.title, &bar, self.middle(look.title, &bar, 0), &title);
                let mut bottom = bar.bottom();
                if let Some(state) = state {
                    let (row, taps) = self.status(&Rect { top: bottom, ..inner }, state, false);
                    (bottom, status) = (row.bottom(), taps);
                    self.picture.fill(&Rect { top: bottom - square, height: square, ..window }, look.ink);
                }
                let line = window.bottom() - foot_height;
                self.picture.fill(&Rect { top: line, height: square, ..window }, look.ink);
                // The window's line over its foot is a square thick, of which the floor holds a hairline.
                let top = line + square - HAIRLINE;
                let width = window.width - 2 * square;
                (bottom, Rect { left: window.left + square, top, width, height: window.bottom() - square - top })
            }
        };
        if news.is_some() {
            let (width, left) = (self.width(label, dated) + 2 * PAD, column.right() - self.width(label, &note) - PAD);
            let masthead = Rect { left: column.left - PAD, top: header - TARGET, width, height: TARGET };
            status[0] = if is_masthead { masthead } else { Rect { left, top: 0, width, height: header.max(TARGET) } };
        }
        let mut taps = Taps { top: header, status, ..Taps::default() };
        let ink = if look.chrome == Chrome::Inverse { look.ground } else { look.ink };
        // The last line of the foot, which the page's number stands on.
        let baseline = floor.top + foot_height - PAD - label_line + label_ascent;
        let number = Number { area: if is_front { floor } else { inner }, baseline, ink };
        match frame.foot {
            Foot::Back { actions } => {
                // The ways back and home at the column's left edge, what the screen does at its right edge.
                let [back, home] = [BACK, HOME].map(|word| self.width(label, word));
                let home_left = inner.left + back + TARGET / 2;
                for (word, left) in [(BACK, inner.left), (HOME, home_left)] {
                    self.text_in(label, left, baseline, word, ink);
                }
                // A finger has half of what lies between two words, and at the edges all there is.
                let reach = Rect { top: area.height - TARGET, height: TARGET, ..area };
                let between = home_left - TARGET / 4;
                taps.back = Rect { width: between, ..reach };
                taps.home = Rect { left: between, width: (home + TARGET / 2).max(TARGET), ..reach };
                taps.actions = self.words(actions, inner.right(), baseline, &reach, ink);
            }
            Foot::Sections { open, .. } => {
                let is_band = look.chrome == Chrome::Inverse;
                let ground = if is_band { look.ink } else { look.ground };
                taps.sections = [0, 1].map(|place| {
                    let half = (floor.width - gap) / 2;
                    // In a band the open section is a piece of the page over it; elsewhere the line over the foot stays.
                    let top = floor.top + if is_band { 0 } else { brink };
                    let left = floor.left + place as i32 * (half + gap);
                    let area = Rect { left, top, width: half, height: floor.bottom() - top };
                    let (ink, ground) = if place == open { (ground, ink) } else { (ink, ground) };
                    self.picture.fill(&area, ground);
                    let lines = &names[place];
                    let spare = foot_height - 2 * PAD - lines.len() as i32 * label_line;
                    let mut baseline = floor.top + PAD + spare / 2 + label_ascent;
                    for line in lines {
                        self.text_in(label, area.left + (half - self.width(label, line)) / 2, baseline, line, ink);
                        baseline += label_line;
                    }
                    let height = foot_height.max(TARGET);
                    Rect { top: floor.bottom() - height, height, ..area }
                });
            }
        }
        let top = header + PAD;
        let content = Rect { left: inner.left, top, width: inner.width, height: floor.top - PAD - top };
        // A frame around the page has its own room about it.
        let beside = if rim > 0 { rim } else { inset + PAD };
        Framed { content, wide: Rect { left: beside, width: area.width - 2 * beside, ..content }, taps, number }
    }

    /// Paints at a screen's foot which of its pages is shown.
    pub fn number(&mut self, framed: &Framed, page: usize, pages: usize) {
        let (label, Number { area, baseline, ink }) = (self.look.label, &framed.number);
        let told = format!("{} / {pages}", page + 1);
        let left = area.left + (area.width - self.width(label, &told)) / 2;
        self.text_in(label, left, *baseline, &told, *ink);
    }

    /// Paints what stands over a text from a place on, its headline and under it lines of facts, and returns where they end.
    pub fn head(&mut self, left: i32, top: i32, headline: &[String], facts: &[String]) -> i32 {
        let look = self.look;
        let mut y = top;
        for (kind, lines, after) in [(look.headline, headline, PAD), (look.label, facts, 0)] {
            for line in lines {
                self.text(kind, left, y + self.ascent(kind), line);
                y += self.line(kind);
            }
            y += after;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::{Face, MEDIUM};
    use crate::gfx::font::samples;
    use crate::ui::themes;

    #[test]
    fn facts_break_between_facts() {
        let (mut picture, mut fonts, look) =
            (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(Theme::Terminal, MEDIUM));
        // Every character but a, b and c is half an em wide, which is 4 pixels in the sample.
        fonts.add(look.label.face, look.label.em, samples::strike());
        let canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let facts = ["No One", "", "12 w", "via X"].map(String::from);
        assert_eq!(canvas.facts(&facts, 400), ["No One \u{B7} 12 w \u{B7} via X"], "an empty one is left out");
        assert_eq!(canvas.facts(&facts, 60), ["No One \u{B7} 12 w", "via X"], "one that does not fit begins a line");
        assert_eq!(canvas.facts(&facts[..1], 16), ["No\u{2026}"], "one wider than a line is cut");
        assert_eq!(canvas.told(&facts, 400), "No One \u{B7} 12 w \u{B7} via X", "on one line");
        assert_eq!(canvas.told(&facts, 76), "No\u{2026} \u{B7} 12 w \u{B7} via X", "the first gives way to the others");
        assert_eq!(canvas.told(&facts, 60), "12 w \u{B7} via X", "or is left out");
        assert_eq!(canvas.told(&[], 60), "");
        let wrapped = canvas.wrapped(look.label, "No unbroken word is over", 24, usize::MAX);
        assert!(wrapped.len() > 2 && wrapped.iter().all(|line| canvas.width(look.label, line) <= 24), "{wrapped:?}");
    }

    #[test]
    fn every_theme_has_a_bracket_of_its_own() {
        let area = Rect { left: 40, top: 20, width: 300, height: 200 };
        let mut known: Vec<Picture> = Vec::new();
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(400, 240, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            Canvas { picture: &mut picture, fonts: &fonts, look: &look }.bracket(&area);
            let drawn = picture.changed(&Picture::new(400, 240, WHITE));
            if theme == Theme::Comic {
                assert!(drawn.width == area.width && drawn.meet(&area) == area, "a panel goes around it: {drawn:?}");
            } else {
                assert_eq!(drawn, Rect { width: drawn.width, ..area }, "as high as what it holds, {theme:?}");
                assert!(drawn.width <= BRACKET, "and clear of it: {drawn:?}");
            }
            assert!(!known.contains(&picture), "{theme:?} has another's");
            known.push(picture);
        }
    }

    #[test]
    fn eighty_columns_fit_the_page() {
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let wide = Canvas { picture: &mut picture, fonts: &fonts, look: &look }.frame(&Frame::default()).wide;
            // A character is six tenths of Plex Mono's em wide, and half of Ark Pixel's.
            let [least, ..] = look.fixed;
            let tenths = if least.face == Face::PlexMono { 6 } else { 5 };
            assert!(wide.width * 10 >= 80 * i32::from(least.em) * tenths, "{theme:?}: {wide:?}");
        }
    }

    #[test]
    fn foot_is_wide_enough_for_a_finger() {
        let names = ["Magazines & Digests", "Aggregators & Archives"];
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            let front = canvas.frame(&Frame { foot: Foot::Sections { names, open: 1 }, ..Frame::default() });
            let [left, right] = front.taps.sections;
            assert!(left.width == right.width && left.width >= 4 * TARGET && left.height >= TARGET, "{left:?}");
            assert!(left.right() <= right.left && left.bottom() > 1448 - TARGET, "apart, at the foot");
            let shown = |canvas: &Canvas, area: &Rect| {
                canvas.picture.pixels()[(area.bottom() as usize - 20) * 1072 + area.left as usize + 20]
            };
            let (closed, open) = if theme == Theme::Terminal { (0, WHITE) } else { (WHITE, 0) };
            assert_eq!((shown(&canvas, &left), shown(&canvas, &right)), (closed, open), "the open one is inverted");
            let other = canvas.frame(&Frame::default());
            assert_eq!(front.content.bottom(), other.content.bottom(), "one foot, so that the page's number stays");
            let Taps { back, home, actions, .. } = other.taps;
            assert!(actions[0].is_empty() && home.width >= TARGET && home.height >= TARGET, "{home:?}");
            assert!(back.right() <= home.left && home.right() < 1072 / 2, "the way home stands next to the way back");
            let foot = Foot::Back { actions: ["Hide", "Brief"] };
            let [hide, brief] = canvas.frame(&Frame { foot, ..Frame::default() }).taps.actions;
            assert!(hide.right() == brief.left && brief.right() == 1072 && hide.left > 1072 / 2, "{hide:?} {brief:?}");
            assert!([hide, brief].iter().all(|word| word.width >= TARGET && word.height >= TARGET));
        }
    }

    #[test]
    fn state_stands_over_the_content() {
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            let bare = canvas.frame(&Frame::default());
            let told = canvas.frame(&Frame { status: Some(("2 ticked", ["Hide", "Delete"])), ..Frame::default() });
            let [hide, delete] = told.taps.status;
            for word in [hide, delete] {
                assert!(word.width >= TARGET && word.height >= TARGET && word.bottom() <= told.content.top, "{word:?}");
            }
            assert!(hide.right() <= delete.left && delete.right() == 1072, "{hide:?} {delete:?}");
            assert!(told.content.top > bare.content.top && told.content.bottom() == bare.content.bottom());
            let touched = |at: &Rect| told.taps.at(Point { x: at.left + 1, y: at.top + 1 });
            assert_eq!((touched(&hide), touched(&delete)), (Some(Touch::Status(0)), Some(Touch::Status(1))));
            let place = |x: i32, y: i32| told.taps.at(Point { x, y });
            assert_eq!((place(500, 20), place(500, 700)), (Some(Touch::Menu), None));
            let quiet = canvas.frame(&Frame { status: Some(("Writing the brief", [""; 2])), ..Frame::default() });
            assert!(quiet.taps.status.iter().all(Rect::is_empty) && quiet.content == told.content);
        }
    }

    #[test]
    fn front_page_tells_its_state_without_moving() {
        let foot = Foot::Sections { names: ["One", "Two"], open: 0 };
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            let dated = canvas.frame(&Frame { note: "15 December 2026", foot, ..Frame::default() });
            let news = canvas.frame(&Frame { status: Some(("2 new", ["Show", ""])), foot, ..Frame::default() });
            assert_eq!(news.content, dated.content, "in the date's place");
            let [show, _] = news.taps.status;
            assert!(show.height >= TARGET && show.bottom() <= news.content.top && dated.taps.status[0].is_empty());
        }
    }
}
