pub mod base64;
pub mod bytes;
pub mod checksum;
pub mod inflate;
pub mod jpeg;
pub mod png;
pub mod webp;

/// The most bytes a decoder holds of what a file unpacks to or claims to be: twice this and the file itself fit the Kindle's free memory.
pub const HELD_MOST: usize = 128 << 20;
/// The longest side of a picture, a JPEG's: a scale is reckoned for no longer one.
pub const SIDE_MOST: usize = u16::MAX as usize;

/// How many pixels a picture of this size has; none where it is empty or larger than is held.
pub fn pixels(width: usize, height: usize) -> Option<usize> {
    let count = width.checked_mul(height).filter(|_| width.max(height) <= SIDE_MOST);
    count.filter(|count| (1..=HELD_MOST).contains(count))
}

/// A stream that is not what its format says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flaw;
