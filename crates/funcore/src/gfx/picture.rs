use alloc::vec;
use alloc::vec::Vec;

use crate::gfx::Rect;

/// The most a pixel of a shape is covered: a shape holds 4 bits a pixel, as the panel tells 16 grays apart.
pub const FULL_COVER: u8 = 15;

/// A gray picture, one byte a pixel, black at 0, rows from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

/// How much of each pixel a figure covers: 4 bits a pixel, the left pixel in a byte's high half, each row a whole number of bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape<'a> {
    pub width: usize,
    pub height: usize,
    pub cover: &'a [u8],
}

impl Shape<'_> {
    /// The bytes one row of a shape of this width takes.
    pub fn row_bytes(width: usize) -> usize {
        width.div_ceil(2)
    }

    fn cover_at(&self, x: usize, y: usize) -> u8 {
        let byte = self.cover[y * Self::row_bytes(self.width) + x / 2];
        if x.is_multiple_of(2) { byte >> 4 } else { byte & 0x0F }
    }
}

impl Picture {
    pub fn new(width: usize, height: usize, gray: u8) -> Self {
        Self { width, height, pixels: vec![gray; width * height] }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn area(&self) -> Rect {
        Rect { left: 0, top: 0, width: self.width as i32, height: self.height as i32 }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The rows of the part of the area that lies in the picture, each with the place of its first pixel.
    pub fn rows(&self, area: &Rect) -> impl Iterator<Item = (usize, usize, &[u8])> {
        let area = area.meet(&self.area());
        let (left, width) = (area.left as usize, area.width as usize);
        (area.top as usize..area.bottom() as usize).map(move |y| {
            let start = y * self.width + left;
            (left, y, &self.pixels[start..start + width])
        })
    }

    pub fn fill(&mut self, area: &Rect, gray: u8) {
        let area = area.meet(&self.area());
        for y in area.top as usize..area.bottom() as usize {
            let start = y * self.width + area.left as usize;
            self.pixels[start..start + area.width as usize].fill(gray);
        }
    }

    /// Paints the area's edge, a line of this many pixels inside it.
    pub fn frame(&mut self, area: &Rect, line: i32, gray: u8) {
        let Rect { left, top, width, height } = *area;
        self.fill(&Rect { height: line, ..*area }, gray);
        self.fill(&Rect { top: top + height - line, height: line, ..*area }, gray);
        self.fill(&Rect { width: line, ..*area }, gray);
        self.fill(&Rect { left: left + width - line, width: line, ..*area }, gray);
    }

    /// Lays ink over the picture as far as the shape, its top left corner at (left, top), covers each pixel.
    pub fn cover(&mut self, left: i32, top: i32, shape: &Shape, ink: u8) {
        let whole = Rect { left, top, width: shape.width as i32, height: shape.height as i32 };
        let seen = whole.meet(&self.area());
        for y in seen.top..seen.bottom() {
            for x in seen.left..seen.right() {
                let cover = i32::from(shape.cover_at((x - left) as usize, (y - top) as usize));
                let pixel = &mut self.pixels[y as usize * self.width + x as usize];
                let (from, to) = (i32::from(*pixel), i32::from(ink));
                *pixel = (from + (to - from) * cover / i32::from(FULL_COVER)) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{BLACK, WHITE};

    #[test]
    fn fill_is_clipped() {
        let mut picture = Picture::new(4, 3, WHITE);
        picture.fill(&Rect { left: 2, top: 1, width: 9, height: 9 }, BLACK);
        let rows: Vec<&[u8]> = picture.pixels().chunks(4).collect();
        assert_eq!(
            rows,
            [[255, 255, 255, 255], [255, 255, 0, 0], [255, 255, 0, 0]],
            "only what lies inside is painted"
        );
    }

    #[test]
    fn frame_leaves_its_inside() {
        let mut picture = Picture::new(4, 4, WHITE);
        picture.frame(&picture.area(), 1, BLACK);
        let rows: Vec<&[u8]> = picture.pixels().chunks(4).collect();
        assert_eq!(rows, [[0, 0, 0, 0], [0, 255, 255, 0], [0, 255, 255, 0], [0, 0, 0, 0]], "the edge alone is painted");
    }

    #[test]
    fn cover_blends_by_sixteenths() {
        let mut picture = Picture::new(3, 1, WHITE);
        let shape = Shape { width: 3, height: 1, cover: &[0xF0, 0x50] };
        picture.cover(0, 0, &shape, BLACK);
        assert_eq!(picture.pixels(), [0, 255, 170], "full cover is ink, none leaves the ground, a third is a third");
        picture.cover(2, 0, &shape, BLACK);
        assert_eq!(picture.pixels()[2], 0, "a shape that leaves the picture is cut, not wrapped");
    }

    #[test]
    fn rows_of_an_area() {
        let mut picture = Picture::new(4, 3, WHITE);
        picture.fill(&Rect { left: 1, top: 1, width: 2, height: 1 }, 7);
        let rows: Vec<_> = picture.rows(&Rect { left: 1, top: 1, width: 8, height: 8 }).collect();
        assert_eq!(rows, [(1, 1, &[7, 7, 255][..]), (1, 2, &[255, 255, 255][..])], "the part inside, row by row");
    }
}
