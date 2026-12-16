use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Foot, Frame};

/// Where the page that stands for a brief that is not there can be tapped.
#[derive(Default)]
pub struct Offer {
    /// Above this lies the top band.
    pub top: i32,
    pub foot: [Rect; 2],
}

/// Paints the page of a brief that is not there: the title of its article, what is to be said of it, and at its foot the word that asks for it where there is one.
pub fn paint(canvas: &mut Canvas, name: &str, title: &str, paragraphs: &[&str], action: &str) -> Offer {
    let look = canvas.look;
    let framed = canvas.frame(&Frame { title: name, foot: Foot::Back { turn: "", action }, ..Frame::default() });
    let content = framed.content;
    let mut y = content.top;
    for line in canvas.wrapped(look.headline, title, content.width, usize::MAX) {
        canvas.text(look.headline, content.left, y + canvas.ascent(look.headline), &line);
        y += canvas.line(look.headline);
    }
    for paragraph in paragraphs {
        y += look.leading;
        for line in canvas.wrapped(look.regular, paragraph, content.width, usize::MAX) {
            canvas.text(look.regular, content.left, y + canvas.ascent(look.regular), &line);
            y += look.leading;
        }
    }
    Offer { top: content.top, foot: framed.foot }
}
