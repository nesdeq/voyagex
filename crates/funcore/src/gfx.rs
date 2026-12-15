use core::fmt;
use core::ops::Range;

/// The kernel's code for one gray byte per pixel, black at 0 (`GRAYSCALE_8BIT`).
const GRAY_8BIT: u32 = 1;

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

/// The drive scheme a picture asks of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waveform {
    /// All 16 grays at full fidelity, with a flash.
    Gc16,
}

/// What the panel is told once a picture is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refresh {
    pub waveform: Waveform,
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
}
