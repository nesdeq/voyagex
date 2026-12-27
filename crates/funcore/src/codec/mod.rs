pub mod base64;
pub mod bytes;
pub mod checksum;
pub mod inflate;
pub mod jpeg;
pub mod png;
pub mod webp;

use alloc::vec::Vec;

/// The most bytes a decoder holds of what a file unpacks to or claims to be: twice this and the file itself fit the Kindle's free memory.
pub const HELD_MOST: usize = 128 << 20;
/// The longest side of a picture, a JPEG's: a scale is reckoned for no longer one.
pub const SIDE_MOST: usize = u16::MAX as usize;

/// How many pixels a picture of this size has; none where it is empty or larger than is held.
pub fn pixels(width: usize, height: usize) -> Option<usize> {
    let count = width.checked_mul(height).filter(|_| width.max(height) <= SIDE_MOST);
    count.filter(|count| (1..=HELD_MOST).contains(count))
}

/// The picture of a file of any kind that is read, in gray: its width, its height and its pixels, a byte each, black at 0; a JPEG's may come smaller, as `jpeg::decode` has it.
pub fn decode(file: &[u8], least_width: usize) -> Result<(usize, usize, Vec<u8>), Flaw> {
    jpeg::decode(file, least_width).or_else(|_| png::decode(file)).or_else(|_| webp::decode(file))
}

/// A stream that is not what its format says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flaw;
