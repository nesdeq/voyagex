pub mod evdev;
pub mod keys;
pub mod touch;

use alloc::vec::Vec;
use core::fmt;

use crate::input::keys::Key;
use crate::input::touch::{Gesture, Point};

const TAP: &str = "tap";
const SWIPE: &str = "swipe";
const KEY: &str = "key";

/// What reaches the interface from the panel, a key or the console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Gesture(Gesture),
    Key(Key),
}

impl Input {
    /// The input of a line like `tap 500 700`, `swipe 900 700 200 700` or `key next`.
    pub fn parse(line: &str) -> Option<Self> {
        let words: Vec<&str> = line.split_ascii_whitespace().collect();
        let point = |x: &str, y: &str| Some(Point { x: x.parse().ok()?, y: y.parse().ok()? });
        match words.as_slice() {
            [TAP, x, y] => Some(Self::Gesture(Gesture::Tap(point(x, y)?))),
            [SWIPE, x1, y1, x2, y2] => Some(Self::Gesture(Gesture::between(point(x1, y1)?, point(x2, y2)?))),
            [KEY, name] => Key::ALL.into_iter().find(|key| key.name() == *name).map(Self::Key),
            _ => None,
        }
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gesture(Gesture::Tap(at)) => write!(f, "{TAP} {} {}", at.x, at.y),
            Self::Gesture(Gesture::Swipe { from, to }) => write!(f, "{SWIPE} {} {} {} {}", from.x, from.y, to.x, to.y),
            Self::Key(key) => write!(f, "{KEY} {}", key.name()),
        }
    }
}

/// An input device by what its records are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Panel,
    Keys,
}

impl Device {
    /// The device the kernel gives this name.
    pub fn of_name(name: &str) -> Option<Self> {
        match name {
            "cyttsp4_mt" => Some(Self::Panel),
            "fsr_keypad" | "max77696-onkey" => Some(Self::Keys),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_round_trip() {
        let swipe = Gesture::Swipe { from: Point { x: 900, y: 700 }, to: Point { x: 200, y: 700 } };
        let inputs = [
            (Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 })), "tap 500 700"),
            (Input::Gesture(swipe), "swipe 900 700 200 700"),
            (Input::Key(Key::Next), "key next"),
            (Input::Key(Key::Previous), "key previous"),
            (Input::Key(Key::Power), "key power"),
        ];
        for (input, line) in inputs {
            assert_eq!(input.to_string(), line, "the line of the log and of the console");
            assert_eq!(Input::parse(line), Some(input), "a line reads back as what wrote it");
        }
    }

    #[test]
    fn lines_that_name_no_input() {
        let short = Input::parse("swipe 500 700 510 700");
        assert_eq!(
            short,
            Some(Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }))),
            "a swipe of 10 pixels is a tap"
        );
        assert_eq!(Input::parse("tap 500"), None, "a tap has two numbers");
        assert_eq!(Input::parse("tap here there"), None, "and they are numbers");
        assert_eq!(Input::parse("key home"), None, "a key that does not exist");
    }

    #[test]
    fn devices_by_name() {
        assert_eq!(Device::of_name("cyttsp4_mt"), Some(Device::Panel), "the touch panel");
        assert_eq!(Device::of_name("fsr_keypad"), Some(Device::Keys), "the page keys");
        assert_eq!(Device::of_name("max77696-onkey"), Some(Device::Keys), "the power key");
        assert_eq!(Device::of_name("gpio-keys"), None, "a device this Kindle does not have");
    }
}
