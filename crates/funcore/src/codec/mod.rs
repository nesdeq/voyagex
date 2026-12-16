pub mod base64;
pub mod bytes;
pub mod checksum;
pub mod inflate;
pub mod jpeg;
pub mod png;
pub mod webp;

/// The most bytes a decoder holds of what a file unpacks to or claims to be: twice this and the file itself fit the Kindle's free memory.
pub const HELD_MOST: usize = 128 << 20;

/// A stream that is not what its format says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flaw;
