use alloc::string::String;
use alloc::vec::Vec;

use crate::format::markdown::Style;
use crate::gfx::Rect;
use crate::gfx::face::{Face, Fonts, LOWER, RAISE};
use crate::gfx::font::{PIXEL, Strike};
use crate::gfx::picture::Picture;
use crate::input::touch::Point;
use crate::ui::look::{Chrome, Look, Type};

/// Nothing that is tapped is smaller than this: 9 mm at 300 pixels an inch.
pub const TARGET: i32 = 106;
/// The thinnest line, and the room around and between what is painted.
pub const HAIRLINE: i32 = 2;
pub const PAD: i32 = 16;
const RULE: i32 = 6;
const ELLIPSIS: char = '\u{2026}';
/// What stands between two facts of a line.
pub const BETWEEN: &str = " \u{B7} ";
/// What a tap on the top band of every screen opens, and what those at the left of its foot do.
const MENU: &str = "Menu";
const BACK: &str = "Back";
const HOME: &str = "Home";
/// The most lines the name of a section takes in its half of the foot.
const SECTION_LINES: usize = 2;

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
}

/// What of a screen's chrome a finger meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Menu,
    /// What the row of state offers to do.
    Status,
    Back,
    Home,
    /// What the screen does, at the right of its foot.
    Action,
    /// The section at this place.
    Section(usize),
}

/// Where a screen's chrome is tapped; what is not there is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taps {
    /// Above this lies the top band.
    pub top: i32,
    pub status: Rect,
    pub back: Rect,
    pub home: Rect,
    pub action: Rect,
    pub sections: [Rect; 2],
}

impl Taps {
    pub fn at(&self, at: Point) -> Option<Touch> {
        let [first, second] = self.sections;
        let areas = [
            (self.status, Touch::Status),
            (self.back, Touch::Back),
            (self.home, Touch::Home),
            (self.action, Touch::Action),
            (first, Touch::Section(0)),
            (second, Touch::Section(1)),
        ];
        let touched = areas.into_iter().find(|(area, _)| at.is_in(area)).map(|(_, touch)| touch);
        touched.or((at.y < self.top).then_some(Touch::Menu))
    }
}

/// What stands at a screen's foot.
#[derive(Clone, Copy, Debug)]
pub enum Foot<'a> {
    /// The ways back and home, the page that is shown, and what the screen does.
    Back { turn: &'a str, action: &'a str },
    /// The front page's two sections, the one at this place open.
    Sections([&'a str; 2], usize),
}

impl Default for Foot<'_> {
    fn default() -> Self {
        Self::Back { turn: "", action: "" }
    }
}

/// The words of a screen's chrome.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame<'a> {
    pub title: &'a str,
    /// What stands before the menu's name in the top band.
    pub note: &'a str,
    /// The row under the top band: what is the case, and the word for what can be done about it.
    pub status: Option<(&'a str, &'a str)>,
    pub foot: Foot<'a>,
    /// How far the text it shows is read, in hundredths, which its foot's rule shows.
    pub progress: Option<u8>,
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

    /// From a baseline up to the top of the tallest letters, and from one baseline to the next: alike for every face, as the faces' own measures of them lie far apart.
    pub fn ascent(&self, kind: Type) -> i32 {
        // Jersey's letters fill half of its em.
        i32::from(kind.em) * if kind.face == Face::Jersey10 { 4 } else { 5 } / 5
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

    /// The text in lines of the width, word by word, the last of at most `most` lines cut where it is too long.
    pub fn wrapped(&self, kind: Type, text: &str, width: i32, most: usize) -> Vec<String> {
        let mut lines = self.joined(kind, text.split_ascii_whitespace(), " ", (width, most), String::from);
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

    pub fn fill(&mut self, area: &Rect, gray: u8) {
        self.picture.fill(area, gray);
    }

    /// A box to tap, its word in the middle.
    pub fn button(&mut self, area: &Rect, kind: Type, word: &str) {
        let look = self.look;
        let inner = Rect {
            left: area.left + PAD / 2,
            top: area.top + PAD / 2,
            width: area.width - PAD,
            height: area.height - PAD,
        };
        let (ink, ground) = match look.chrome {
            Chrome::Inverse => (look.ground, look.ink),
            _ => (look.ink, look.ground),
        };
        self.picture.fill(&inner, ground);
        self.picture.frame(&inner, if look.chrome == Chrome::Bare { HAIRLINE } else { RULE / 2 }, look.ink);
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

    /// Paints a row of state from a place on, as wide as it is told: what is the case, and at its right a button for what can be done about it. Returns the row, and where the button is tapped.
    pub fn status(&mut self, column: &Rect, (told, action): (&str, &str)) -> (Rect, Rect) {
        let label = self.look.label;
        let width = if action.is_empty() { 0 } else { (self.width(label, action) + 4 * PAD).max(TARGET) };
        let lines = self.wrapped(label, told, column.width - width - PAD, usize::MAX);
        let (line, count) = (self.line(label), lines.len() as i32);
        let row = Rect { height: TARGET.max(count * line + PAD), ..*column };
        let first = self.middle(label, &row, (count - 1) * line);
        for (place, shown) in lines.iter().enumerate() {
            self.text(label, row.left, first + place as i32 * line, shown);
        }
        if action.is_empty() {
            return (row, Rect::default());
        }
        let top = row.top + (row.height - TARGET) / 2;
        let button = Rect { left: row.right() - width + PAD / 2, top, width, height: TARGET };
        self.button(&button, label, action);
        (row, button)
    }

    /// Paints a screen's chrome over the whole picture, and returns what it leaves for the content.
    pub fn frame(&mut self, frame: &Frame) -> Framed {
        let (look, area) = (self.look, self.area());
        self.picture.fill(&area, look.ground);
        let label = look.label;
        let (label_line, label_ascent) = (self.line(label), self.ascent(label));
        let column = Rect { left: look.margin, top: 0, width: area.width - 2 * look.margin, height: area.height };
        let note = if frame.note.is_empty() { MENU.into() } else { [frame.note, BETWEEN, MENU].concat() };
        // The masthead's face is the paper's name's alone, which the front page has.
        let (face, names, foot_height) = match frame.foot {
            Foot::Back { .. } => (look.title, Vec::new(), label_line + 2 * PAD),
            Foot::Sections(names, _) => {
                let width = (area.width - look.margin) / 2 - 2 * PAD;
                let names = Vec::from(names.map(|name| self.wrapped(label, name, width, SECTION_LINES)));
                let lines = names.iter().map(Vec::len).max().unwrap_or(0);
                (look.masthead, names, TARGET.max(lines as i32 * label_line + PAD))
            }
        };
        let beside = if look.chrome == Chrome::Ruled { 0 } else { self.width(label, &note) + 2 * PAD };
        let title = self.fitted(face, frame.title, column.width - beside);
        // The floor is what the foot lies on, and the bar what a text's progress fills, in this gray.
        let floor = Rect { top: area.height - foot_height, height: foot_height, ..area };
        let edge = Rect { top: floor.top, height: HAIRLINE, ..if names.is_empty() { column } else { area } };
        let rule = |bottom: i32| Rect { top: bottom - (RULE - HAIRLINE) / 2, height: RULE, ..column };
        let (top, floor, bar, gray) = match look.chrome {
            Chrome::Bare => {
                let top = TARGET + PAD;
                let baseline = self.middle(face, &Rect { height: top, ..area }, 0);
                self.text(face, column.left, baseline, &title);
                self.flush_right(label, column.right(), baseline, &note);
                self.picture.fill(&Rect { top: top - HAIRLINE, height: HAIRLINE, ..column }, look.ink);
                self.picture.fill(&edge, look.ink);
                (top + PAD, floor, rule(floor.top), look.ink)
            }
            Chrome::Ruled => {
                self.centred(face, &column, PAD + self.ascent(face), &title);
                let rule_top = PAD + self.line(face) + PAD / 2;
                self.picture.fill(&Rect { top: rule_top, height: RULE, ..column }, look.ink);
                let note_baseline = rule_top + RULE + PAD / 2 + label_ascent;
                self.centred(label, &column, note_baseline, &note);
                let top = rule_top + RULE + label_line + PAD;
                self.picture.fill(&Rect { top: top - HAIRLINE, height: HAIRLINE, ..column }, look.ink);
                self.picture.fill(&edge, look.ink);
                (top + PAD, floor, rule(floor.top), look.ink)
            }
            Chrome::Inverse => {
                let band = Rect { height: TARGET, ..area };
                self.picture.fill(&band, look.ink);
                let baseline = self.middle(face, &band, 0);
                self.text_in(face, look.margin, baseline, &title, look.ground);
                let left = column.right() - self.width(label, &note);
                self.text_in(label, left, baseline, &note, look.ground);
                self.picture.fill(if names.is_empty() { &floor } else { &edge }, look.ink);
                (TARGET + PAD, floor, Rect { top: floor.top + HAIRLINE, height: RULE, ..column }, look.ground)
            }
            Chrome::Windows => {
                let square = look.smear;
                let menu = Rect { height: self.line(look.title) + PAD, ..area };
                let inset = look.margin / 2;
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
                self.text(look.title, look.margin, menu_baseline, "Voyagex");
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
                let bottom = window.bottom() - foot_height;
                self.picture.fill(&Rect { top: bottom, height: square, ..window }, look.ink);
                // The window's line over its foot is a square thick, of which the floor holds a hairline.
                let top = bottom + square - HAIRLINE;
                let width = window.width - 2 * square;
                let floor = Rect { left: window.left + square, top, width, height: window.bottom() - square - top };
                (bar.bottom() + PAD, floor, Rect { top: bottom - square, height: 3 * square, ..window }, look.ink)
            }
        };
        let bottom = floor.top;
        if let Some(far) = frame.progress {
            self.picture.fill(&Rect { width: bar.width * i32::from(far) / 100, ..bar }, gray);
        }
        let inner = if look.chrome == Chrome::Windows {
            Rect { left: column.left + look.margin / 2, width: column.width - look.margin, ..column }
        } else {
            column
        };
        let mut taps = Taps { top, ..Taps::default() };
        match frame.foot {
            Foot::Back { turn, action } => {
                let baseline = bottom + PAD + label_ascent;
                let ink = if look.chrome == Chrome::Inverse { look.ground } else { look.ink };
                // The ways back and home at the column's left edge, the page in its middle, what the screen does at its right edge.
                let action = self.fitted(label, action, (inner.width - self.width(label, turn)) / 2 - PAD);
                let [back, home, middle, last] = [BACK, HOME, turn, &action].map(|word| self.width(label, word));
                let home_left = inner.left + back + TARGET / 2;
                let words = [
                    (BACK, inner.left),
                    (HOME, home_left),
                    (turn, inner.left + (inner.width - middle) / 2),
                    (&action, inner.right() - last),
                ];
                for (word, left) in words {
                    self.text_in(label, left, baseline, word, ink);
                }
                // A finger has as much on either side of a word as lies between it and the next, at the edges all there is.
                let reach = |left: i32, right: i32| Rect {
                    left,
                    top: area.height - TARGET,
                    width: right - left,
                    height: TARGET,
                };
                let between = home_left - TARGET / 4;
                taps.back = reach(area.left, between);
                taps.home = reach(between, (home_left + home + TARGET / 4).max(between + TARGET));
                if !action.is_empty() {
                    taps.action = reach(inner.right() - last - TARGET / 2, area.right());
                }
            }
            Foot::Sections(_, open) => {
                taps.sections = [0, 1].map(|place| {
                    let half = floor.width / 2;
                    // The rule over the foot stays.
                    let top = floor.top + HAIRLINE;
                    let area =
                        Rect { left: floor.left + place as i32 * half, top, width: half, height: floor.bottom() - top };
                    let (ink, ground) = if place == open { (look.ground, look.ink) } else { (look.ink, look.ground) };
                    self.picture.fill(&area, ground);
                    let lines = &names[place];
                    let mut baseline = self.middle(label, &area, (lines.len() as i32 - 1) * label_line);
                    for line in lines {
                        self.text_in(label, area.left + (half - self.width(label, line)) / 2, baseline, line, ink);
                        baseline += label_line;
                    }
                    Rect { height: foot_height.max(TARGET), ..area }
                })
            }
        }
        let mut content = Rect { left: inner.left, top, width: inner.width, height: bottom - PAD - top };
        if let Some(status) = frame.status {
            // The row begins at the top band's edge, and a rule as thin as those between rows ends it.
            let (row, button) = self.status(&Rect { top: top - PAD, ..content }, status);
            self.picture.fill(&Rect { top: row.bottom(), height: HAIRLINE, ..row }, look.ink);
            taps.status = button;
            let below = row.bottom() + HAIRLINE + PAD;
            content = Rect { top: below, height: content.bottom() - below, ..content };
        }
        // A window stands in from the panel's edge by half a margin.
        let edge = if look.chrome == Chrome::Windows { look.margin / 2 + PAD } else { PAD };
        Framed { content, wide: Rect { left: edge, width: area.width - 2 * edge, ..content }, taps }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::MEDIUM;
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
    }

    #[test]
    fn foot_is_wide_enough_for_a_finger() {
        let names = ["Magazines & Digests", "Aggregators & Archives"];
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            let front = canvas.frame(&Frame { foot: Foot::Sections(names, 1), ..Frame::default() });
            let [left, right] = front.taps.sections;
            assert!(left.width == right.width && left.width >= 4 * TARGET && left.height >= TARGET, "{left:?}");
            assert!(left.right() <= right.left && front.content.bottom() < left.top, "halves under the content");
            let dark = |canvas: &Canvas, area: &Rect| {
                canvas.picture.pixels()[(area.top as usize + 20) * 1072 + area.left as usize + 20]
            };
            assert_eq!((dark(&canvas, &left), dark(&canvas, &right)), (WHITE, 0), "the open one is inverted");
            let Taps { back, home, action, .. } = canvas.frame(&Frame::default()).taps;
            assert!(action.is_empty() && home.width >= TARGET && home.height >= TARGET, "{home:?}");
            assert!(back.right() <= home.left && home.right() < 1072 / 2, "the way home stands next to the way back");
        }
    }

    #[test]
    fn row_of_state_stands_under_the_top_band() {
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            let bare = canvas.frame(&Frame::default());
            let told = canvas.frame(&Frame { status: Some(("No articles yet", "Fetch now")), ..Frame::default() });
            let button = told.taps.status;
            assert!(button.width >= TARGET && button.height >= TARGET, "{button:?}");
            assert!(button.top >= bare.taps.top - PAD && button.bottom() <= told.content.top, "over the content");
            assert_eq!((told.taps.top, told.content.bottom()), (bare.taps.top, bare.content.bottom()));
            let touched = |x: i32, y: i32| told.taps.at(Point { x, y });
            assert_eq!(touched(button.left + 1, button.top + 1), Some(Touch::Status));
            assert_eq!((touched(500, 20), touched(500, 700)), (Some(Touch::Menu), None));
            let quiet = canvas.frame(&Frame { status: Some(("Writing the brief", "")), ..Frame::default() });
            assert!(quiet.taps.status.is_empty() && quiet.content == told.content, "with nothing to do about it");
        }
    }
}
