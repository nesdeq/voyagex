pub mod formula;
pub mod html;
pub mod json;
pub mod markdown;
pub mod plain;
pub mod rss;

use crate::codec::HELD_MOST;

/// The most tokens a page is taken apart into: what is made of one takes up to 125 bytes (measured), so that all of them take no more than twice what a decoder holds.
pub const TOKENS_MOST: usize = HELD_MOST / 64;
/// The most bytes of a text that is taken apart into words, lines or values: what is made of one takes up to 75 (measured), which the Kindle's free memory holds.
pub const TEXT_MOST: usize = HELD_MOST / 32;
