mod art;

use alloc::vec::Vec;

use crate::domain::settings::{SIZES, Theme};
use crate::gfx::face::{Face, MEDIUM, SCRIPT_PERCENT, TEXT_POINTS, pixels};
use crate::gfx::{BLACK, WHITE};
use crate::ui::elements::Canvas;
use crate::ui::look::{Chrome, Look, Type};

/// The faces of the Mac's text, labels, titles and headlines at each text size, and the pixels one square of the text takes: a face of squares is set only where a square is whole pixels.
const MAC: [(Type, Type, Type, Type, i32); SIZES] = [
    (ark12(2), ark12(2), jersey(2), jersey(3), 2),
    (ark10(3), ark12(2), jersey(2), jersey(3), 3),
    (ark12(3), ark10(3), jersey(3), jersey(4), 3),
    (ark10(4), ark10(3), jersey(3), jersey(4), 4),
    (ark12(4), ark12(3), jersey(4), jersey(5), 4),
];

const fn ark10(square: u16) -> Type {
    Type { face: Face::ArkPixel10, em: 10 * square }
}

const fn ark12(square: u16) -> Type {
    Type { face: Face::ArkPixel12, em: 12 * square }
}

/// Jersey 10 has 56 squares in three ems.
const fn jersey(square: u16) -> Type {
    Type { face: Face::Jersey10, em: (56 * square + 1) / 3 }
}

/// The look of a theme at a text size, counted from the smallest. Text, labels, titles and headlines grow and shrink together; the masthead, the paper's own name, does not.
pub fn look(theme: Theme, size: usize) -> Look {
    let size = size.min(SIZES - 1);
    let em = pixels(TEXT_POINTS[size]);
    let text = |face| Type { face, em };
    let script = |face| Type { face, em: em * SCRIPT_PERCENT / 100 };
    let line = |twentieths: i32| i32::from(em) * twentieths / 20;
    // A face at these points where the text is medium, and in proportion elsewhere.
    let scaled = |face, points: u32| {
        let whole = u32::from(pixels(points)) * TEXT_POINTS[size];
        Type { face, em: ((whole + TEXT_POINTS[MEDIUM] / 2) / TEXT_POINTS[MEDIUM]) as u16 }
    };
    // A margin that keeps the measure: larger text has a wider column.
    let margin = |medium: i32, step: i32| medium - step * (size as i32 - MEDIUM as i32);
    // The sizes 80, 64 and 48 columns of a typewriter's face fill the panel at.
    let fixed = [21, 26, 34].map(|em| Type { face: Face::PlexMono, em });
    match theme {
        Theme::Book => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Literata),
            emphasis: text(Face::LiterataItalic),
            strong: text(Face::LiterataBold),
            script: script(Face::Literata),
            fixed,
            smear: 0,
            leading: line(29),
            is_justified: true,
            indent: i32::from(em),
            gap: 0,
            margin: margin(110, 15),
            apart: 52,
            capital: None,
            headline: scaled(Face::LiterataBold, 16),
            title: scaled(Face::LiterataBold, 10),
            label: scaled(Face::Literata, 8),
            masthead: Type { face: Face::LiterataItalic, em: pixels(14) },
            chrome: Chrome::Bare,
        },
        Theme::Newspaper => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Newsreader),
            emphasis: text(Face::NewsreaderItalic),
            strong: text(Face::NewsreaderBold),
            script: script(Face::Newsreader),
            fixed,
            smear: 0,
            leading: line(27),
            is_justified: true,
            indent: i32::from(em),
            gap: 0,
            margin: margin(64, 8),
            apart: 34,
            capital: Some(Type { face: Face::Playfair, em: em * 29 / 10 }),
            headline: scaled(Face::Playfair, 18),
            title: scaled(Face::Playfair, 10),
            label: scaled(Face::Newsreader, 8),
            masthead: Type { face: Face::Fraktur, em: pixels(28) },
            chrome: Chrome::Ruled,
        },
        Theme::Terminal => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::PlexMono),
            emphasis: text(Face::PlexMonoItalic),
            strong: text(Face::PlexMonoBold),
            script: script(Face::PlexMono),
            fixed,
            smear: 0,
            leading: line(28),
            is_justified: false,
            indent: 0,
            gap: line(28),
            margin: 48,
            apart: 52,
            capital: None,
            headline: scaled(Face::PlexMonoBold, 14),
            title: scaled(Face::PlexMonoBold, 10),
            label: scaled(Face::PlexMono, 8),
            masthead: Type { face: Face::PlexMonoBold, em: pixels(10) },
            chrome: Chrome::Inverse,
        },
        Theme::Mac => {
            let (text, label, title, headline, square) = MAC[size];
            let leading = i32::from(text.em) * 3 / 2;
            let mono = |square: u16| Type { face: Face::ArkPixelMono12, em: 12 * square };
            Look {
                ink: BLACK,
                ground: WHITE,
                regular: text,
                emphasis: text,
                strong: text,
                // Squares of whole pixels leave no size between this and the text's.
                script: label,
                fixed: [mono(2), mono(2), mono(3)],
                smear: square,
                leading,
                is_justified: false,
                indent: 0,
                gap: leading / 2,
                margin: 48,
                apart: 34,
                capital: None,
                headline,
                title,
                label,
                // The menu bar over the window has the paper's name, as large as the window's title.
                masthead: title,
                chrome: Chrome::Windows,
            }
        }
        Theme::Swiss => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Inter),
            emphasis: text(Face::InterItalic),
            strong: text(Face::InterBold),
            script: script(Face::Inter),
            fixed,
            smear: 0,
            leading: line(30),
            is_justified: false,
            indent: 0,
            gap: line(15),
            margin: margin(72, 8),
            apart: 48,
            capital: None,
            headline: scaled(Face::InterBlack, 16),
            title: scaled(Face::InterBold, 10),
            label: scaled(Face::Inter, 7),
            masthead: Type { face: Face::InterBlack, em: pixels(24) },
            chrome: Chrome::Poster,
        },
        Theme::Deco => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Jost),
            emphasis: text(Face::JostItalic),
            strong: text(Face::JostBold),
            script: script(Face::Jost),
            fixed,
            smear: 0,
            leading: line(28),
            is_justified: true,
            indent: i32::from(em),
            gap: 0,
            margin: margin(88, 8),
            apart: 30,
            capital: Some(Type { face: Face::Limelight, em: em * 29 / 10 }),
            headline: scaled(Face::Limelight, 16),
            title: scaled(Face::Limelight, 10),
            label: scaled(Face::Jost, 8),
            masthead: Type { face: Face::Limelight, em: pixels(20) },
            chrome: Chrome::Gilded,
        },
        Theme::Comic => Look {
            ink: BLACK,
            ground: WHITE,
            regular: text(Face::Balsamiq),
            emphasis: text(Face::BalsamiqItalic),
            strong: text(Face::BalsamiqBold),
            script: script(Face::Balsamiq),
            fixed,
            smear: 0,
            leading: line(28),
            is_justified: false,
            indent: 0,
            gap: line(14),
            margin: margin(56, 4),
            apart: 50,
            capital: None,
            headline: scaled(Face::Bangers, 20),
            title: scaled(Face::Bangers, 11),
            label: scaled(Face::Balsamiq, 7),
            masthead: Type { face: Face::Bangers, em: pixels(20) },
            chrome: Chrome::Panels,
        },
    }
}

/// Paints the picture the Kindle sleeps with, on a canvas in the theme's look.
pub fn paint_art(theme: Theme, canvas: &mut Canvas) {
    let paint = match theme {
        Theme::Book => art::book,
        Theme::Newspaper => art::newspaper,
        Theme::Terminal => art::terminal,
        Theme::Mac => art::mac,
        Theme::Swiss => art::swiss,
        Theme::Deco => art::deco,
        Theme::Comic => art::comic,
    };
    paint(canvas);
}

/// Every face and size a theme sets something in at a text size.
pub fn strikes(theme: Theme, size: usize) -> Vec<Type> {
    let mut types: Vec<Type> = Vec::new();
    for kind in look(theme, size).types() {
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
        for (theme, size) in Theme::ALL.into_iter().flat_map(|theme| (0..SIZES).map(move |size| (theme, size))) {
            for kind in strikes(theme, size) {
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
    fn everything_grows_with_the_text() {
        for theme in Theme::ALL {
            let looks: Vec<Look> = (0..SIZES).map(|size| look(theme, size)).collect();
            for pair in looks.windows(2) {
                let (small, large) = (&pair[0], &pair[1]);
                assert!(small.regular.em < large.regular.em && small.leading < large.leading);
                for (before, after) in
                    [(small.label, large.label), (small.title, large.title), (small.headline, large.headline)]
                {
                    assert!(before.em <= after.em, "{} {} then {}", before.face.name(), before.em, after.em);
                }
                assert!(small.label.em <= small.regular.em && small.title.em > small.regular.em);
                assert!(small.headline.em > small.title.em, "a headline stands out");
            }
        }
        let book = strikes(Theme::Book, MEDIUM);
        assert!(book.contains(&Type { face: Face::Literata, em: 38 }), "the text at 9 pt");
        assert!(book.contains(&Type { face: Face::LiterataBold, em: 67 }), "the headline at 16 pt");
    }
}
