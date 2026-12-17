use alloc::vec;
use alloc::vec::Vec;

use crate::gfx::{Rect, WHITE};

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

    /// The cover of a shape of this width from how far each of its pixels is covered, rows from the top.
    pub fn pack(width: usize, levels: &[u8]) -> Vec<u8> {
        let byte = |pair: &[u8]| pair[0] << 4 | pair.get(1).unwrap_or(&0);
        levels.chunks(width).flat_map(|row| row.chunks(2).map(byte)).collect()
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

    /// A picture of these pixels, rows from the top; where they are not its size's count they are cut, or white fills up.
    pub fn of(width: usize, height: usize, mut pixels: Vec<u8>) -> Self {
        pixels.resize(width * height, WHITE);
        Self { width, height, pixels }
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

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// Copies another picture in, its top left corner at (left, top).
    pub fn draw(&mut self, left: i32, top: i32, other: &Self) {
        let seen = Rect { left, top, width: other.width as i32, height: other.height as i32 }.meet(&self.area());
        let width = seen.width as usize;
        for y in seen.top..seen.bottom() {
            let from = (y - top) as usize * other.width + (seen.left - left) as usize;
            let to = y as usize * self.width + seen.left as usize;
            self.pixels[to..to + width].copy_from_slice(&other.pixels[from..from + width]);
        }
    }

    /// The smallest area that holds every pixel in which the picture differs from another of its size.
    pub fn changed(&self, before: &Self) -> Rect {
        let mut changed = Rect::default();
        let rows = self.pixels.chunks_exact(self.width.max(1)).zip(before.pixels.chunks_exact(self.width.max(1)));
        for (top, (now, then)) in rows.enumerate().filter(|(_, (now, then))| now != then) {
            let differs = |x: &usize| now[*x] != then[*x];
            let (first, last) = ((0..self.width).find(differs), (0..self.width).rev().find(differs));
            let (left, right) = (first.unwrap_or(0) as i32, last.unwrap_or(0) as i32 + 1);
            changed = changed.join(&Rect { left, top: top as i32, width: right - left, height: 1 });
        }
        changed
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
    use crate::gfx::BLACK;

    #[test]
    fn picture_drawn_into_another() {
        let mut picture = Picture::new(4, 3, WHITE);
        picture.draw(2, 1, &Picture::of(3, 3, (1..=9).collect()));
        let rows: Vec<&[u8]> = picture.pixels().chunks(4).collect();
        assert_eq!(
            rows,
            [[255, 255, 255, 255], [255, 255, 1, 2], [255, 255, 4, 5]],
            "its part that lies inside, from its corner"
        );
        assert_eq!(Picture::of(2, 2, alloc::vec![7]).pixels(), [7, 255, 255, 255], "white fills what is missing");
    }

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
        let (painted, beside) = (picture.clone(), Rect { left: 9, top: 0, width: 2, height: 3 });
        picture.fill(&beside, BLACK);
        picture.draw(9, 0, &Picture::new(2, 3, BLACK));
        assert!(picture == painted && picture.rows(&beside).next().is_none(), "nothing of what lies beside it");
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
    fn packed_levels_read_back() {
        let levels: Vec<u8> = (1..=15).collect();
        let cover = Shape::pack(5, &levels);
        let shape = Shape { width: 5, height: 3, cover: &cover };
        assert_eq!(cover.len(), 3 * Shape::row_bytes(5), "each row a whole number of bytes");
        let read: Vec<u8> = (0..15).map(|pixel| shape.cover_at(pixel % 5, pixel / 5)).collect();
        assert_eq!(read, levels);
    }

    #[test]
    fn what_changed_between_two_pictures() {
        let before = Picture::new(6, 5, WHITE);
        let mut picture = before.clone();
        assert!(picture.changed(&before).is_empty(), "nothing");
        picture.fill(&Rect { left: 1, top: 1, width: 1, height: 1 }, BLACK);
        picture.fill(&Rect { left: 3, top: 3, width: 2, height: 1 }, BLACK);
        assert_eq!(picture.changed(&before), Rect { left: 1, top: 1, width: 4, height: 3 }, "the box around it all");
    }

    #[test]
    fn rows_of_an_area() {
        let mut picture = Picture::new(4, 3, WHITE);
        picture.fill(&Rect { left: 1, top: 1, width: 2, height: 1 }, 7);
        let rows: Vec<_> = picture.rows(&Rect { left: 1, top: 1, width: 8, height: 8 }).collect();
        assert_eq!(rows, [(1, 1, &[7, 7, 255][..]), (1, 2, &[255, 255, 255][..])], "the part inside, row by row");
    }
}
