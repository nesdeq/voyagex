#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]

extern crate alloc;

pub mod base;
pub mod codec;
pub mod console;
pub mod domain;
pub mod format;
pub mod gfx;
pub mod input;
pub mod net;
pub mod session;
pub mod text;
pub mod ui;
