use alloc::format;

use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Frame, TARGET};
use crate::ui::look::Chrome;
use crate::ui::screens::menu::BACK;

const NAME: &str = "Voyagex";
const NOTE: &str = "Brief";
const DOT: char = '\u{B7}';
const PAD: i32 = 16;
const BUTTON_WIDTH: i32 = 5 * TARGET;

/// Where the page that stands for a brief that is not there can be tapped.
#[derive(Default)]
pub struct Offer {
    /// Above this a tap goes back to the article.
    pub top: i32,
    pub button: Option<Rect>,
}

/// Paints the page of a brief that is not there: what is to be said of it, and the button that asks for it where there is one.
pub fn paint(canvas: &mut Canvas, title: &str, paragraphs: &[&str], button: Option<&str>) -> Offer {
    let look = canvas.look;
    let title = if look.chrome == Chrome::Windows { title } else { NAME };
    let note = format!("{NOTE} {DOT} {BACK}");
    let content = canvas.frame(&Frame { title, note: &note, foot: [""; 3], is_closable: true }).content;
    let mut y = content.top + look.leading;
    for paragraph in paragraphs {
        for line in canvas.wrapped(look.regular, paragraph, content.width, usize::MAX) {
            canvas.text(look.regular, content.left, y + canvas.ascent(look.regular), &line);
            y += look.leading;
        }
        y += look.leading;
    }
    let button = button.map(|word| {
        let area = Rect { left: content.left, top: y, width: BUTTON_WIDTH.min(content.width), height: TARGET + PAD };
        canvas.button(&area, word);
        area
    });
    Offer { top: content.top, button }
}
