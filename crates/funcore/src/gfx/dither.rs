use core::array;

use crate::gfx::picture::Picture;

/// The grays the panel tells apart.
const GRAYS: u32 = 16;
/// The side of Bayer's pattern, and its thresholds.
const SIDE: usize = 8;
const THRESHOLDS: u32 = (SIDE * SIDE) as u32;
const WHITE: u32 = 255;

/// A pixel's threshold in Bayer's pattern of 8 by 8: the bits of its row and of where its row and column differ, crossed and turned about.
fn threshold(x: usize, y: usize) -> u32 {
    let differs = x ^ y;
    (0..3).fold(0, |threshold, bit| threshold << 2 | (differs >> bit & 1) << 1 | (y >> bit & 1)) as u32
}

/// Takes the picture's grays to the panel's sixteen; a gray between two of them becomes a pattern of both (ordered dither).
pub fn dither(picture: &mut Picture) {
    let pattern: [[u32; SIDE]; SIDE] = array::from_fn(|y| array::from_fn(|x| threshold(x, y)));
    let width = picture.width().max(1);
    for (line, thresholds) in picture.pixels_mut().chunks_mut(width).zip(pattern.iter().cycle()) {
        for (pixel, threshold) in line.iter_mut().zip(thresholds.iter().cycle()) {
            let lifted = u32::from(*pixel) * (GRAYS - 1) * THRESHOLDS + threshold * WHITE;
            let level = (lifted + WHITE / 2) / (WHITE * THRESHOLDS);
            *pixel = (level * WHITE / (GRAYS - 1)) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn thresholds_are_bayers() {
        let corner = [threshold(0, 0), threshold(1, 0), threshold(0, 1), threshold(1, 1)];
        assert_eq!(corner, [0, 32, 48, 16], "the pattern's first four");
        let mut all: Vec<u32> = (0..64).map(|at| threshold(at % 8, at / 8)).collect();
        all.sort_unstable();
        assert_eq!(all, (0..64).collect::<Vec<u32>>(), "each threshold once");
    }

    #[test]
    fn grays_become_the_panels() {
        let mut picture = Picture::of(8, 8, [0, 17, 255, 136].repeat(16));
        let before = picture.clone();
        dither(&mut picture);
        assert_eq!(picture, before, "a gray the panel has stays");
        let mut between = Picture::new(8, 8, 25);
        dither(&mut between);
        let count = |gray: u8| between.pixels().iter().filter(|pixel| **pixel == gray).count();
        assert_eq!((count(17), count(34)), (34, 30), "25 lies 8 of 17 steps from 17 to 34: 30 of 64 pixels are 34");
    }
}
