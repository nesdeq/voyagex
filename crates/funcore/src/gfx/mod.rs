pub mod dither;
pub mod drawing;
pub mod face;
pub mod font;
pub mod outline;
pub mod picture;
pub mod scale;

use core::fmt;
use core::ops::Range;

/// The kernel's code for one gray byte per pixel, black at 0 (`GRAYSCALE_8BIT`).
const GRAY_8BIT: u32 = 1;

pub const BLACK: u8 = 0x00;
pub const WHITE: u8 = 0xFF;

/// The framebuffer's visible picture as the kernel reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub left: u32,
    pub top: u32,
    pub bits: u32,
    pub gray: u32,
}

impl Geometry {
    /// The visible bytes of a mapping of `mapped` bytes, where its format is one gray byte per pixel.
    pub fn visible(&self, mapped: usize) -> Option<Range<usize>> {
        if self.bits != 8 || self.gray != GRAY_8BIT || self.stride < self.width {
            return None;
        }
        let stride = self.stride as usize;
        let rows_above_last = self.height.checked_sub(1)? as usize;
        let start = (self.top as usize).checked_mul(stride)?.checked_add(self.left as usize)?;
        let end = start.checked_add(stride.checked_mul(rows_above_last)?)?.checked_add(self.width as usize)?;
        (end <= mapped).then_some(start..end)
    }
}

impl fmt::Display for Geometry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { width, height, stride, left, top, bits, gray } = self;
        write!(f, "display {width}x{height} stride {stride} offset {left},{top} bits {bits} gray {gray}")
    }
}

/// The width and height a line of the framebuffer's `modes` file tells, as `U:1072x1448p-0` does.
pub fn parse_mode(line: &str) -> Option<(usize, usize)> {
    let (_, size) = line.split_once(':')?;
    let (width, rest) = size.split_once('x')?;
    let height = rest.split(|character: char| !character.is_ascii_digit()).next()?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// A rectangle of pixels; one of no width or height holds none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn right(&self) -> i32 {
        self.left + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.top + self.height
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn columns(&self) -> Range<i32> {
        self.left..self.right()
    }

    pub fn rows(&self) -> Range<i32> {
        self.top..self.bottom()
    }

    /// What is left of it inside an edge of this many pixels.
    pub fn inset(&self, by: i32) -> Self {
        Self { left: self.left + by, top: self.top + by, width: self.width - 2 * by, height: self.height - 2 * by }
    }

    /// The pixels both hold; the empty rectangle at the corner where they share none.
    pub fn meet(&self, other: &Self) -> Self {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        let met = Self { left, top, width: right - left, height: bottom - top };
        if met.is_empty() { Self::default() } else { met }
    }

    /// The smallest rectangle that holds the pixels of both.
    pub fn join(&self, other: &Self) -> Self {
        match (self.is_empty(), other.is_empty()) {
            (true, _) => *other,
            (_, true) => *self,
            _ => {
                let (left, top) = (self.left.min(other.left), self.top.min(other.top));
                let (right, bottom) = (self.right().max(other.right()), self.bottom().max(other.bottom()));
                Self { left, top, width: right - left, height: bottom - top }
            }
        }
    }
}

/// The drive scheme a change asks of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    /// All 16 grays at full fidelity.
    Gc16,
    /// 16 grays for text on white, without the flash.
    Reagl,
    /// Black and white only, fast.
    Du,
}

/// What the panel is told once a picture has changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refresh {
    pub area: Rect,
    pub waveform: Waveform,
    /// Whether every pixel of the area is driven, which flashes, or only those that changed.
    pub is_full: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Geometry = Geometry { width: 4, height: 3, stride: 6, left: 0, top: 0, bits: 8, gray: GRAY_8BIT };

    #[test]
    fn visible_range() {
        assert_eq!(PANEL.visible(16), Some(0..16), "the last row ends at its last pixel, not at its stride");
        assert_eq!(Geometry { left: 1, top: 2, ..PANEL }.visible(64), Some(13..29), "an offset moves the start");
        assert_eq!(PANEL.visible(15), None, "a mapping shorter than the picture holds none of it");
    }

    #[test]
    fn foreign_formats_refused() {
        assert_eq!(Geometry { bits: 16, ..PANEL }.visible(64), None, "16 bits a pixel is not gray bytes");
        assert_eq!(Geometry { gray: 0, ..PANEL }.visible(64), None, "a colour format is not gray bytes");
        assert_eq!(Geometry { height: 0, ..PANEL }.visible(64), None, "no rows are no picture");
        assert_eq!(Geometry { stride: 3, ..PANEL }.visible(64), None, "a stride shorter than a row is no layout");
    }

    #[test]
    fn mode_line() {
        assert_eq!(parse_mode("U:1072x1448p-0"), Some((1072, 1448)), "the panel's own line");
        assert_eq!(parse_mode("1072 by 1448"), None, "a line of another form");
    }

    #[test]
    fn rects_meet_and_join() {
        let a = Rect { left: 0, top: 0, width: 10, height: 10 };
        let b = Rect { left: 5, top: 8, width: 10, height: 10 };
        assert_eq!(a.meet(&b), Rect { left: 5, top: 8, width: 5, height: 2 }, "the overlap");
        assert_eq!(a.join(&b), Rect { left: 0, top: 0, width: 15, height: 18 }, "the box around both");
        assert_eq!(a.meet(&Rect { left: 20, ..a }), Rect::default(), "apart, they share nothing");
        assert_eq!(Rect::default().join(&b), b, "an empty rectangle adds nothing");
        assert_eq!(b.inset(2), Rect { left: 7, top: 10, width: 6, height: 6 }, "an edge of two pixels all around");
    }
}
