#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]

extern crate alloc;

pub mod codec;
pub mod console;
pub mod gfx;
pub mod input;
pub mod session;
pub mod ui;
