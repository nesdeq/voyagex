use alloc::string::String;
use alloc::vec::Vec;

use crate::format::markdown::Style;
use crate::gfx::Rect;
use crate::gfx::face::Fonts;
use crate::gfx::font::{PIXEL, Strike};
use crate::gfx::picture::Picture;
use crate::ui::look::{Chrome, Look, Type};

/// Nothing that is tapped is smaller than this: 9 mm at 300 pixels an inch.
pub const TARGET: i32 = 106;
const HAIRLINE: i32 = 2;
const RULE: i32 = 6;
const PAD: i32 = 16;
const ELLIPSIS: char = '\u{2026}';

/// A picture being painted in a look.
pub struct Canvas<'a> {
    pub picture: &'a mut Picture,
    pub fonts: &'a Fonts,
    pub look: &'a Look,
}

/// What a screen's chrome leaves for its content, and where a tap closes the screen.
pub struct Framed {
    pub content: Rect,
    pub close: Option<Rect>,
}

/// The words of a screen's chrome.
pub struct Frame<'a> {
    pub title: &'a str,
    pub note: &'a str,
    pub foot: [&'a str; 3],
    /// Whether the screen is one that is left by closing it.
    pub is_closable: bool,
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
        (self.measure(kind, text) + PIXEL - 1) / PIXEL
    }

    /// From a baseline up to the top of the tallest letters, and down to the next baseline as the face's designer set it.
    pub fn ascent(&self, kind: Type) -> i32 {
        self.strike(kind).map_or(i32::from(kind.em), |strike| strike.ascent())
    }

    pub fn line(&self, kind: Type) -> i32 {
        self.strike(kind).map_or(i32::from(kind.em), |strike| strike.line_height())
    }

    /// Sets text from a pixel on a baseline in a gray, and returns the pixel it ends at.
    pub fn text_in(&mut self, kind: Type, x: i32, baseline: i32, text: &str, gray: u8) -> i32 {
        match self.fonts.strike(kind.face, kind.em) {
            Some(strike) => (strike.draw(self.picture, x * PIXEL, baseline, text, gray) + PIXEL - 1) / PIXEL,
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
        let mut cut: String = text.into();
        while cut.pop().is_some() {
            let shown: String = cut.trim_end().chars().chain([ELLIPSIS]).collect();
            if self.width(kind, &shown) <= width {
                return shown;
            }
        }
        String::new()
    }

    /// The text in lines of the width, word by word, the last of at most `most` lines cut where it is too long.
    pub fn wrapped(&self, kind: Type, text: &str, width: i32, most: usize) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_ascii_whitespace() {
            let joined = lines.last().map(|line| [line.as_str(), " ", word].concat());
            match joined.filter(|joined| self.width(kind, joined) <= width || lines.len() == most) {
                Some(joined) => *lines.last_mut().expect("a line was joined to") = joined,
                None => lines.push(word.into()),
            }
        }
        if let Some(last) = lines.last_mut() {
            *last = self.fitted(kind, last, width);
        }
        lines
    }

    /// A label's text as the look sets labels.
    pub fn label(&self, text: &str) -> String {
        if self.look.is_label_capitals { text.to_uppercase() } else { text.into() }
    }

    pub fn fill(&mut self, area: &Rect, gray: u8) {
        self.picture.fill(area, gray);
    }

    /// A box to tap, its word in the middle.
    pub fn button(&mut self, area: &Rect, word: &str) {
        let (look, kind) = (self.look, self.look.title);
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
        let baseline = inner.top + (inner.height + self.ascent(kind)) / 2 - self.ascent(kind) / 6;
        let left = inner.left + (inner.width - self.width(kind, word)) / 2;
        self.text_in(kind, left, baseline, word, ink);
    }

    /// Paints a screen's chrome over the whole picture, and returns what it leaves for the content.
    pub fn frame(&mut self, frame: &Frame) -> Framed {
        let (look, area) = (self.look, self.area());
        self.picture.fill(&area, look.ground);
        let label = look.label;
        let (label_line, label_ascent) = (self.line(label), self.ascent(label));
        let foot_height = label_line + 2 * PAD;
        let column = Rect { left: look.margin, top: 0, width: area.width - 2 * look.margin, height: area.height };
        let foot: [String; 3] = [self.label(frame.foot[0]), self.label(frame.foot[1]), self.label(frame.foot[2])];
        let (top, bottom, close) = match look.chrome {
            Chrome::Bare => {
                let top = TARGET + PAD;
                let baseline = (top + self.ascent(look.masthead)) / 2;
                self.text(look.masthead, column.left, baseline, frame.title);
                let note = self.label(frame.note);
                self.flush_right(label, column.right(), baseline, &note);
                self.picture.fill(&Rect { top: top - HAIRLINE, height: HAIRLINE, ..column }, look.ink);
                let bottom = area.height - foot_height;
                self.picture.fill(&Rect { top: bottom, height: HAIRLINE, ..column }, look.ink);
                (top + PAD, bottom, None)
            }
            Chrome::Ruled => {
                let masthead_line = self.line(look.masthead);
                let title_baseline = PAD + self.ascent(look.masthead);
                self.centred(look.masthead, &column, title_baseline, frame.title);
                let rule_top = PAD + masthead_line;
                self.picture.fill(&Rect { top: rule_top, height: RULE, ..column }, look.ink);
                let note_baseline = rule_top + RULE + PAD / 2 + label_ascent;
                let note = self.label(frame.note);
                self.centred(label, &column, note_baseline, &note);
                let top = rule_top + RULE + label_line + PAD;
                self.picture.fill(&Rect { top: top - HAIRLINE, height: HAIRLINE, ..column }, look.ink);
                let bottom = area.height - foot_height;
                self.picture.fill(&Rect { top: bottom, height: HAIRLINE, ..column }, look.ink);
                (top + PAD, bottom, None)
            }
            Chrome::Inverse => {
                let top = TARGET;
                self.picture.fill(&Rect { height: top, ..area }, look.ink);
                let baseline = (top + self.ascent(look.masthead)) / 2;
                self.text_in(look.masthead, look.margin, baseline, frame.title, look.ground);
                let note = self.label(frame.note);
                let left = column.right() - self.width(label, &note);
                self.text_in(label, left, baseline, &note, look.ground);
                let bottom = area.height - foot_height;
                self.picture.fill(&Rect { top: bottom, height: foot_height, ..area }, look.ink);
                (top + PAD, bottom, None)
            }
            Chrome::Windows => {
                let square = look.smear;
                for y in (0..area.height).step_by(square as usize) {
                    for x in (((y / square) % 2) * square..area.width).step_by(2 * square as usize) {
                        self.picture.fill(&Rect { left: x, top: y, width: square, height: square }, look.ink);
                    }
                }
                let menu = Rect { height: self.line(look.title) + PAD, ..area };
                self.picture.fill(&menu, look.ground);
                self.picture.fill(&Rect { top: menu.bottom(), height: square, ..area }, look.ink);
                let menu_baseline = menu.top + PAD / 2 + self.ascent(look.title);
                self.text(look.title, look.margin, menu_baseline, "Voyagex");
                let note = self.label(frame.note);
                self.flush_right(label, area.width - look.margin, menu_baseline, &note);

                let inset = look.margin / 2;
                let window = Rect {
                    left: inset,
                    top: menu.bottom() + square + inset,
                    width: area.width - 2 * inset,
                    height: area.height - menu.bottom() - square - 2 * inset,
                };
                self.picture
                    .fill(&Rect { left: window.left + 2 * square, top: window.top + 2 * square, ..window }, look.ink);
                self.picture.fill(&window, look.ground);
                self.picture.frame(&window, square, look.ink);
                let bar = Rect { height: TARGET, ..window };
                for y in (bar.top + 3 * square..bar.bottom() - 2 * square).step_by(2 * square as usize) {
                    let stripe =
                        Rect { left: bar.left + 2 * square, top: y, width: bar.width - 4 * square, height: square };
                    self.picture.fill(&stripe, look.ink);
                }
                self.picture.fill(&Rect { top: bar.bottom() - square, height: square, ..bar }, look.ink);
                let title = self.fitted(look.title, frame.title, bar.width - 4 * TARGET);
                let title_width = self.width(look.title, &title) + 2 * PAD;
                let patch = Rect {
                    left: bar.left + (bar.width - title_width) / 2,
                    top: bar.top + square,
                    width: title_width,
                    height: bar.height - 2 * square,
                };
                self.picture.fill(&patch, look.ground);
                let bar_baseline = bar.top + (bar.height + self.ascent(look.title)) / 2 - self.ascent(look.title) / 6;
                self.centred(look.title, &bar, bar_baseline, &title);
                let close = frame.is_closable.then(|| {
                    let side = TARGET / 2;
                    let drawn = Rect { left: bar.left + side / 2, top: bar.top + side / 2, width: side, height: side };
                    self.picture
                        .fill(&Rect { left: drawn.left - square, width: side + 2 * square, ..drawn }, look.ground);
                    self.picture.frame(&drawn, square, look.ink);
                    Rect { left: bar.left, top: bar.top, width: TARGET + side, height: TARGET }
                });
                let bottom = window.bottom() - foot_height;
                self.picture.fill(&Rect { top: bottom, height: square, ..window }, look.ink);
                (bar.bottom() + PAD, bottom, close)
            }
        };
        let foot_baseline = bottom + PAD + label_ascent;
        let foot_ink = if look.chrome == Chrome::Inverse { look.ground } else { look.ink };
        let foot_column = if look.chrome == Chrome::Windows {
            Rect { left: column.left + look.margin / 2, width: column.width - look.margin, ..column }
        } else {
            column
        };
        self.text_in(label, foot_column.left, foot_baseline, &foot[0], foot_ink);
        let centre = foot_column.left + (foot_column.width - self.width(label, &foot[1])) / 2;
        self.text_in(label, centre, foot_baseline, &foot[1], foot_ink);
        let right = foot_column.right() - self.width(label, &foot[2]);
        self.text_in(label, right, foot_baseline, &foot[2], foot_ink);
        Framed {
            content: Rect { left: foot_column.left, top, width: foot_column.width, height: bottom - PAD - top },
            close,
        }
    }
}
