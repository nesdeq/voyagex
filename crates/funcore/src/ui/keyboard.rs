use alloc::string::String;
use alloc::vec::Vec;

use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Frame, HAIRLINE, PAD, TARGET, Taps};

/// The keys the widest row holds, which a key's width is the panel's width by.
const ACROSS: i32 = 10;
/// The rows of characters of each layer: small letters, capitals, digits with the common signs, the other signs.
const LAYERS: [[&str; 3]; 4] = [
    ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
    ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"],
    ["1234567890", "-/:;()&@\"", ".,?!'#%"],
    ["[]{}^*+=_\\", "|~<>$`", ""],
];

/// A key of the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Character(char),
    /// To the layer's other half: capitals for letters, the other signs for signs.
    Shift,
    /// Between letters and signs.
    Signs,
    Delete,
    Enter,
}

/// The keyboard with what was typed on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keyboard {
    pub typed: String,
    is_signs: bool,
    is_shifted: bool,
}

/// Where a painted keyboard can be tapped.
#[derive(Default)]
pub struct Painted {
    pub taps: Taps,
    pub keys: Vec<(Rect, Key)>,
    /// What a key's tap changes: the line of what was typed, and the keys.
    pub field: Rect,
    pub board: Rect,
}

impl Keyboard {
    /// Which of the layers is up.
    pub fn layer(&self) -> usize {
        usize::from(self.is_signs) * 2 + usize::from(self.is_shifted)
    }

    /// Takes a key; tells whether it was the one that ends the typing, which takes something typed.
    pub fn press(&mut self, key: Key) -> bool {
        match key {
            Key::Character(character) => {
                self.typed.push(character);
                // A capital is one letter's; the signs stay.
                self.is_shifted &= self.is_signs;
            }
            Key::Shift => self.is_shifted = !self.is_shifted,
            Key::Signs => (self.is_signs, self.is_shifted) = (!self.is_signs, false),
            Key::Delete => drop(self.typed.pop()),
            Key::Enter => return !self.typed.is_empty(),
        }
        false
    }

    /// Paints the whole screen: what is asked for, what was typed, and the keys of the layer that is up.
    pub fn paint(&self, canvas: &mut Canvas, title: &str, asked: &str, enter: &str) -> Painted {
        let look = canvas.look;
        let framed = canvas.frame(&Frame { title, ..Frame::default() });
        let content = framed.content;
        let line = canvas.line(look.title);
        let asked = canvas.fitted(look.title, asked, content.width);
        canvas.text(look.title, content.left, content.top + canvas.ascent(look.title), &asked);
        let field = Rect { top: content.top + line + PAD, height: line + 2 * PAD, ..content };
        let area = canvas.area();
        let unit = area.width / ACROSS;
        let key_height = TARGET + PAD;
        let board = Rect { left: 0, top: content.bottom() - 4 * key_height, width: area.width, height: 4 * key_height };
        let mut painted = Painted { taps: framed.taps, keys: Vec::new(), field, board };
        canvas.fill(&board, look.ground);
        self.paint_field(canvas, &painted);
        let rows = LAYERS[self.layer()];
        let words = [if self.is_signs { "more" } else { "shift" }, if self.is_signs { "abc" } else { "123" }];
        // Each row's keys with how many halves of a letter's width each takes; the rows are ten letters wide or centred.
        let wide = |key: Key, word: &'static str, halves: i32| (key, String::from(word), halves);
        let letters =
            |row: &str| -> Vec<_> { row.chars().map(|letter| (Key::Character(letter), letter.into(), 2)).collect() };
        let mut third = Vec::from([wide(Key::Shift, words[0], 3)]);
        third.extend(letters(rows[2]));
        third.push(wide(Key::Delete, "del", 3 + 2 * (7 - rows[2].chars().count() as i32)));
        let fourth =
            Vec::from([wide(Key::Signs, words[1], 4), wide(Key::Character(' '), "space", 10), wide(Key::Enter, "", 6)]);
        for (number, mut row) in [letters(rows[0]), letters(rows[1]), third, fourth].into_iter().enumerate() {
            if number == 3 {
                row[2].1 = enter.into();
            }
            let halves: i32 = row.iter().map(|(_, _, halves)| halves).sum();
            let mut left = (2 * ACROSS - halves) * unit / 4;
            for (key, word, halves) in row {
                let width = halves * unit / 2;
                let key_area = Rect { left, top: board.top + number as i32 * key_height, width, height: key_height };
                // A word is set smaller than a letter, so that it fits its key at every text size.
                canvas.button(&key_area, if word.chars().count() > 1 { look.label } else { look.typed() }, &word);
                painted.keys.push((key_area, key));
                left += width;
            }
        }
        painted
    }

    /// Paints what was typed into its line, the end of it where it is longer than the line.
    pub fn paint_field(&self, canvas: &mut Canvas, painted: &Painted) {
        let (look, field) = (canvas.look, painted.field);
        canvas.fill(&field, look.ground);
        canvas.picture.frame(&field, HAIRLINE, look.ink);
        let (kind, room) = (look.typed(), field.width - 2 * PAD);
        let mut shown = self.typed.as_str();
        while canvas.width(kind, shown) > room {
            shown = &shown[shown.chars().next().map_or(0, char::len_utf8)..];
        }
        let end = canvas.text(kind, field.left + PAD, canvas.middle(kind, &field, 0), shown);
        canvas.fill(
            &Rect { left: end + HAIRLINE, top: field.top + PAD / 2, width: HAIRLINE, height: field.height - PAD },
            look.ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::Fonts;
    use crate::gfx::picture::Picture;
    use crate::ui::themes;

    fn keys(keyboard: &Keyboard) -> Vec<(Rect, Key)> {
        let (mut picture, fonts, look) =
            (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(Theme::Book, 1));
        let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        keyboard.paint(&mut canvas, "Wi-Fi", "Passphrase of Home", "join").keys
    }

    #[test]
    fn every_character_of_a_passphrase_has_a_key() {
        let mut keyboard = Keyboard::default();
        let mut reached = String::new();
        for _ in 0..2 {
            for _ in 0..2 {
                reached.extend(keys(&keyboard).iter().filter_map(|(_, key)| match key {
                    Key::Character(character) => Some(*character),
                    _ => None,
                }));
                keyboard.press(Key::Shift);
            }
            keyboard.press(Key::Signs);
        }
        let missing: String = (' '..='~').filter(|character| !reached.contains(*character)).collect();
        assert_eq!(missing, "", "every printable character of ASCII is on some layer");
    }

    #[test]
    fn what_is_typed_tells_small_letters_from_capitals() {
        for theme in Theme::ALL {
            assert!(themes::look(theme, 1).typed().face.has_small_letters(), "{theme:?}");
        }
    }

    #[test]
    fn keys_are_large_and_lie_apart() {
        let keys = keys(&Keyboard::default());
        assert_eq!(keys.len(), 10 + 9 + 9 + 3, "three rows of letters with shift and delete, and the last row");
        assert!(keys.iter().all(|(area, _)| area.width >= TARGET && area.height >= TARGET), "each takes a finger");
        let overlaps = |a: &Rect, b: &Rect| !a.meet(b).is_empty();
        let clear = keys
            .iter()
            .enumerate()
            .all(|(at, (area, _))| keys[at + 1..].iter().all(|(other, _)| !overlaps(area, other)));
        assert!(clear, "no key lies over another");
        assert!(keys.iter().all(|(area, _)| area.left >= 0 && area.right() <= 1072), "none leaves the panel");
    }

    #[test]
    fn typing_with_shift_signs_and_delete() {
        let mut keyboard = Keyboard::default();
        assert!(!keyboard.press(Key::Enter), "nothing typed is no passphrase");
        let presses = [
            Key::Shift,
            Key::Character('H'),
            Key::Character('i'),
            Key::Signs,
            Key::Character('1'),
            Key::Character('!'),
            Key::Character('x'),
            Key::Delete,
        ];
        assert!(presses.into_iter().all(|key| !keyboard.press(key)), "none of them ends the typing");
        assert_eq!(keyboard.typed, "Hi1!", "what the keys gave, less what was deleted");
        assert!(keyboard.is_signs && !keyboard.is_shifted, "the signs stay up; a capital was for one letter");
        assert!(keyboard.press(Key::Enter), "enter ends it");
    }
}
