mod art;

use alloc::vec::Vec;

use crate::domain::settings::{SIZES, Theme};
use crate::gfx::face::{Face, TEXT_POINTS, pixels};
use crate::gfx::{BLACK, WHITE, Waveform};
use crate::ui::look::{Chrome, Look, Type};

/// The pixel faces of the five text sizes, each with the pixels one of its squares takes.
const MAC_TEXT: [(Face, u16, i32); SIZES] = [
    (Face::ArkPixel12, 36, 3),
    (Face::ArkPixel10, 40, 4),
    (Face::ArkPixel12, 48, 4),
    (Face::ArkPixel10, 50, 5),
    (Face::ArkPixel12, 60, 5),
];

fn set(face: Face, points: u32) -> Type {
    Type { face, em: pixels(points) }
}

/// The look of a theme at a text size, counted from the smallest.
pub fn look(theme: Theme, size: usize) -> Look {
    let em = pixels(TEXT_POINTS[size.min(SIZES - 1)]);
    let text = |face| Type { face, em };
    let line = |twentieths: i32| i32::from(em) * twentieths / 20;
    match theme {
        Theme::Book | Theme::Night => {
            let is_night = theme == Theme::Night;
            Look {
                ink: if is_night { WHITE } else { BLACK },
                ground: if is_night { BLACK } else { WHITE },
                regular: text(Face::Literata),
                emphasis: text(Face::LiterataItalic),
                strong: text(Face::LiterataBold),
                smear: 0,
                leading: line(29),
                is_justified: true,
                indent: i32::from(em),
                gap: 0,
                margin: 110,
                capital: None,
                headline: set(Face::LiterataBold, 22),
                title: set(Face::LiterataBold, 12),
                label: set(Face::Literata, 8),
                masthead: set(Face::LiterataItalic, 14),
                is_label_capitals: true,
                chrome: Chrome::Bare,
                turn: if is_night { Waveform::Gl16 } else { Waveform::Reagl },
                art: art::book,
            }
        }
        Theme::Newspaper => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Newsreader),
            emphasis: text(Face::NewsreaderItalic),
            strong: text(Face::NewsreaderBold),
            smear: 0,
            leading: line(27),
            is_justified: true,
            indent: i32::from(em),
            gap: 0,
            margin: 64,
            capital: Some(Type { face: Face::Playfair, em: em * 29 / 10 }),
            headline: set(Face::Playfair, 24),
            title: set(Face::Playfair, 13),
            label: set(Face::Newsreader, 8),
            masthead: set(Face::Fraktur, 28),
            is_label_capitals: true,
            chrome: Chrome::Ruled,
            turn: Waveform::Reagl,
            art: art::newspaper,
        },
        Theme::Terminal => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::PlexMono),
            emphasis: text(Face::PlexMonoItalic),
            strong: text(Face::PlexMonoBold),
            smear: 0,
            leading: line(28),
            is_justified: false,
            indent: 0,
            gap: line(28),
            margin: 48,
            capital: None,
            headline: set(Face::PlexMonoBold, 14),
            title: set(Face::PlexMonoBold, 10),
            label: set(Face::PlexMono, 8),
            masthead: set(Face::PlexMonoBold, 10),
            is_label_capitals: false,
            chrome: Chrome::Inverse,
            turn: Waveform::Reagl,
            art: art::terminal,
        },
        Theme::Mac => {
            let (face, em, square) = MAC_TEXT[size.min(SIZES - 1)];
            let text = Type { face, em };
            let leading = i32::from(em) * 3 / 2;
            Look {
                ink: BLACK,
                ground: WHITE,
                regular: text,
                emphasis: text,
                strong: text,
                smear: square,
                leading,
                is_justified: false,
                indent: 0,
                gap: leading / 2,
                margin: 48,
                capital: None,
                headline: Type { face: Face::Jersey10, em: 75 },
                title: Type { face: Face::Jersey10, em: 56 },
                label: Type { face: Face::ArkPixel10, em: 30 },
                masthead: Type { face: Face::Jersey10, em: 56 },
                is_label_capitals: false,
                chrome: Chrome::Windows,
                turn: Waveform::Reagl,
                art: art::mac,
            }
        }
    }
}

/// Every face and size a theme sets something in, at any text size.
pub fn strikes(theme: Theme) -> Vec<Type> {
    let mut types: Vec<Type> = Vec::new();
    for kind in (0..SIZES).flat_map(|size| look(theme, size).types().collect::<Vec<_>>()) {
        if !types.contains(&kind) {
            types.push(kind);
        }
    }
    types
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_faces_stand_on_whole_pixels() {
        for theme in Theme::ALL {
            for kind in strikes(theme) {
                if let Some((squares, parts)) = kind.face.squares_per_em() {
                    let side = (u32::from(kind.em) * parts + squares / 2) / squares;
                    let em = (side * squares + parts / 2) / parts;
                    assert_eq!(
                        u32::from(kind.em),
                        em,
                        "{} at {} is a whole number of pixels a square",
                        kind.face.name(),
                        kind.em
                    );
                }
            }
        }
    }

    #[test]
    fn every_theme_has_its_strikes() {
        let book = strikes(Theme::Book);
        assert!(book.contains(&Type { face: Face::Literata, em: 42 }), "the text at 10 pt");
        assert!(book.contains(&Type { face: Face::LiterataBold, em: 92 }), "the headline at 22 pt");
        assert_eq!(strikes(Theme::Night), book, "Night is set in Book's faces");
    }
}
