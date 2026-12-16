use crate::input::evdev::Event;

const EV_KEY: u16 = 0x01;
const KEY_PAGEUP: u16 = 104;
const KEY_PAGEDOWN: u16 = 109;
const KEY_POWER: u16 = 116;
const RELEASED: i32 = 0;
const PRESSED: i32 = 1;

/// The page key driver's mapping in which both sensors of the left side send `KEY_PAGEUP` and both of the right `KEY_PAGEDOWN`.
pub const MAPPING: &str = "2";

/// A key by what it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Next,
    Previous,
    Power,
}

/// What a record tells of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Pressed(Key),
    Released(Key),
}

impl Key {
    pub const ALL: [Self; 3] = [Self::Next, Self::Previous, Self::Power];

    /// The key a record tells of, and whether it went down or came up.
    pub fn stroke(event: &Event) -> Option<Stroke> {
        let key = match (event.kind, event.code) {
            (EV_KEY, KEY_PAGEDOWN) => Self::Next,
            (EV_KEY, KEY_PAGEUP) => Self::Previous,
            (EV_KEY, KEY_POWER) => Self::Power,
            _ => return None,
        };
        match event.value {
            PRESSED => Some(Stroke::Pressed(key)),
            RELEASED => Some(Stroke::Released(key)),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Power => "power",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_of_the_keys() {
        let press = Event { seconds: 0, micros: 0, kind: EV_KEY, code: KEY_POWER, value: PRESSED };
        assert_eq!(Key::stroke(&press), Some(Stroke::Pressed(Key::Power)), "the power key going down");
        assert_eq!(Key::stroke(&Event { value: 0, ..press }), Some(Stroke::Released(Key::Power)), "and coming up");
        assert_eq!(Key::stroke(&Event { value: 2, ..press }), None, "a repeat is neither");
        let next = Event { code: KEY_PAGEDOWN, ..press };
        assert_eq!(Key::stroke(&next), Some(Stroke::Pressed(Key::Next)), "a page key of the right side");
        let previous = Event { code: KEY_PAGEUP, ..press };
        assert_eq!(Key::stroke(&previous), Some(Stroke::Pressed(Key::Previous)), "and one of the left");
        assert_eq!(Key::stroke(&Event { code: 330, ..press }), None, "the panel's touch button is no key of ours");
        assert_eq!(Key::stroke(&Event { kind: 3, ..press }), None, "an axis with a key's code is none");
    }
}
