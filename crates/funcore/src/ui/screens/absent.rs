use alloc::string::String;

use crate::ui::elements::{Canvas, Foot, Frame, Taps};

/// What stands for a text that is not here yet: where it belongs, its state with what can be done about it, the headline it will have, what is to be said of it, and the words at the right of its foot.
pub struct Absent<'a> {
    pub band: &'a str,
    pub status: (&'a str, [&'a str; 2]),
    pub title: &'a str,
    pub facts: &'a [String],
    pub said: &'a str,
    pub actions: [&'a str; 2],
}

/// Paints the page of a text that is not here yet.
pub fn paint(canvas: &mut Canvas, absent: &Absent) -> Taps {
    let look = canvas.look;
    let foot = Foot::Back { actions: absent.actions };
    let framed = canvas.frame(&Frame { title: absent.band, status: Some(absent.status), foot, ..Frame::default() });
    let content = framed.content;
    let headline = canvas.wrapped(look.headline, absent.title, content.width, usize::MAX);
    let facts = canvas.facts(absent.facts, content.width);
    let mut y = canvas.head(content.left, content.top, &headline, &facts) + look.leading;
    for line in canvas.wrapped(look.regular, absent.said, content.width, usize::MAX) {
        canvas.text(look.regular, content.left, y + canvas.ascent(look.regular), &line);
        y += look.leading;
    }
    framed.taps
}
