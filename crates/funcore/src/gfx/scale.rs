use alloc::vec;
use alloc::vec::Vec;

use crate::gfx::WHITE;
use crate::gfx::picture::Picture;

/// The parts of a gray the rows' means are kept in between the two passes, so that rounding twice loses nothing seen.
const PARTS: u32 = 16;

/// The samples of a line of `from` that the sample at a place of a line of `to` covers, each with how much of it, in parts of which `from` are the whole.
fn covered(place: usize, from: usize, to: usize) -> impl Iterator<Item = (usize, u32)> {
    let (start, end) = (place * from, (place + 1) * from);
    (start / to..end.div_ceil(to)).map(move |at| (at, (((at + 1) * to).min(end) - (at * to).max(start)) as u32))
}

/// Divides by a number without the division that the Kindle's processor lacks; exact where what is divided, times the divisor, is under 2^50, as it is for sides up to 65535.
fn quotient(divisor: u32) -> impl Fn(u32) -> u32 {
    const SHIFT: u32 = 50;
    let part = (1u64 << SHIFT) / u64::from(divisor) + 1;
    move |number| ((u64::from(number) * part) >> SHIFT) as u32
}

/// The picture at another size: each pixel the mean of the part of the picture it covers.
pub fn scale(picture: &Picture, width: usize, height: usize) -> Picture {
    let (from_width, from_height) = (picture.width(), picture.height());
    if from_width == 0 || from_height == 0 {
        return Picture::new(width, height, WHITE);
    }
    // Each column with a sample of a row that it covers, and how much of that.
    let columns: Vec<(usize, usize, u32)> =
        (0..width).flat_map(|x| covered(x, from_width, width).map(move |(at, part)| (x, at, part))).collect();
    let whole = from_height as u32 * PARTS;
    let (mean_across, mean_down) = (quotient(from_width as u32), quotient(whole));
    let mut pixels = vec![0; width * height];
    // The row of the picture taken last, across: the next line may cover it too.
    let (mut taken, mut means) = (None, vec![0; width]);
    for (y, line) in pixels.chunks_mut(width.max(1)).enumerate() {
        let mut sums = vec![whole / 2; width];
        for (at, part) in covered(y, from_height, height) {
            if taken.replace(at) != Some(at) {
                let row = &picture.pixels()[at * from_width..][..from_width];
                means.fill(0);
                columns.iter().for_each(|(x, at, part)| means[*x] += part * u32::from(row[*at]));
                means.iter_mut().for_each(|mean| *mean = mean_across(*mean * PARTS + from_width as u32 / 2));
            }
            sums.iter_mut().zip(&means).for_each(|(sum, mean)| *sum += part * mean);
        }
        line.iter_mut().zip(sums).for_each(|(pixel, sum)| *pixel = mean_down(sum) as u8);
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

    #[test]
    fn longest_sides_keep_their_grays() {
        const MOST: usize = u16::MAX as usize;
        for gray in [1, 254, WHITE] {
            assert_eq!(scale(&Picture::new(MOST, 1, gray), 7, 1), Picture::new(7, 1, gray));
            assert_eq!(scale(&Picture::new(1, MOST, gray), 1, 7), Picture::new(1, 7, gray));
        }
        for divisor in [1, 3, MOST as u32, MOST as u32 * PARTS] {
            for number in [divisor - 1, divisor, 255 * divisor - 1, 255 * divisor] {
                assert_eq!(quotient(divisor)(number), number / divisor, "{number} by {divisor}");
            }
        }
    }
}
