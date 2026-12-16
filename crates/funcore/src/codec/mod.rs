pub mod base64;
pub mod bytes;
pub mod checksum;
pub mod inflate;
pub mod jpeg;
pub mod png;
pub mod webp;

/// A stream that is not what its format says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flaw;
