use alloc::vec;
use alloc::vec::Vec;

use crate::gfx::WHITE;
use crate::gfx::picture::Picture;

/// The parts of a gray the rows' means are kept in between the two passes, so that rounding twice loses nothing seen.
const PARTS: u32 = 16;

/// The samples of a line of `from` that the sample at a place of a line of `to` covers, each with how much of it, in parts of which `from` are the whole.
fn covered(place: usize, from: usize, to: usize) -> Vec<(usize, u32)> {
    let (start, end) = (place * from, (place + 1) * from);
    (start / to..end.div_ceil(to)).map(|at| (at, (((at + 1) * to).min(end) - (at * to).max(start)) as u32)).collect()
}

/// The picture at another size: each pixel the mean of the part of the picture it covers.
pub fn scale(picture: &Picture, width: usize, height: usize) -> Picture {
    let (from_width, from_height) = (picture.width(), picture.height());
    if from_width == 0 || from_height == 0 {
        return Picture::new(width, height, WHITE);
    }
    let columns: Vec<Vec<(usize, u32)>> = (0..width).map(|x| covered(x, from_width, width)).collect();
    let mut across = vec![0u16; width * from_height];
    for (row, means) in picture.pixels().chunks(from_width).zip(across.chunks_mut(width.max(1))) {
        for (mean, samples) in means.iter_mut().zip(&columns) {
            let sum: u32 = samples.iter().map(|(at, part)| part * u32::from(row[*at])).sum();
            *mean = ((sum * PARTS + from_width as u32 / 2) / from_width as u32) as u16;
        }
    }
    let whole = from_height as u32 * PARTS;
    let mut pixels = vec![0; width * height];
    for (y, row) in pixels.chunks_mut(width.max(1)).enumerate() {
        let samples = covered(y, from_height, height);
        for (x, pixel) in row.iter_mut().enumerate() {
            let sum: u32 = samples.iter().map(|(at, part)| part * u32::from(across[at * width + x])).sum();
            *pixel = ((sum + whole / 2) / whole) as u8;
        }
    }
    Picture::of(width, height, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_is_the_mean() {
        let picture = Picture::of(4, 2, vec![0, 100, 200, 255, 100, 200, 100, 45]);
        assert_eq!(scale(&picture, 2, 1).pixels(), [100, 150], "each pixel the mean of the four it covers");
        assert_eq!(scale(&picture, 4, 2), picture, "at its own size it is itself");
        let thirds = Picture::of(3, 1, vec![0, 90, 240]);
        assert_eq!(scale(&thirds, 2, 1).pixels(), [30, 190], "a pixel that covers one and a half: two parts and one");
    }

    #[test]
    fn larger_repeats() {
        let picture = Picture::of(2, 1, vec![10, 250]);
        assert_eq!(scale(&picture, 4, 2).pixels(), [10, 10, 250, 250, 10, 10, 250, 250]);
        assert_eq!(scale(&Picture::new(0, 0, 0), 2, 1).pixels(), [255, 255], "no picture is white");
    }
}
