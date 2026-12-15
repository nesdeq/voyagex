use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Frame, TARGET};
use crate::ui::look::Chrome;

const PAD: i32 = 16;
const LINE: i32 = 2;
/// What the top band says a tap on it does.
pub const BACK: &str = "Back";

/// A line of a menu: what it is, what stands for it now, and for a choice whether it is the one taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub mark: Option<bool>,
}

impl Row {
    pub fn new(label: &str, detail: &str) -> Self {
        Self { label: label.into(), detail: detail.into(), mark: None }
    }

    /// A choice among others, marked where it is the one taken.
    pub fn choice(label: &str, is_taken: bool) -> Self {
        Self { label: label.into(), detail: String::new(), mark: Some(is_taken) }
    }
}

/// Where a painted menu can be tapped: its rows, each with its place among all rows, and the band that goes back.
#[derive(Default)]
pub struct Menu {
    pub rows: Vec<(Rect, usize)>,
    pub pages: usize,
    /// Above this a tap goes back.
    pub top: i32,
}

/// Paints a page of a menu's rows under its title and what is to be said over them.
pub fn paint(canvas: &mut Canvas, title: &str, said: &str, rows: &[Row], page: usize) -> Menu {
    let look = canvas.look;
    let blank = Frame { title, note: BACK, foot: [""; 3], is_closable: true };
    let room = canvas.frame(&blank).content;
    let said = canvas.wrapped(look.regular, said, room.width, usize::MAX);
    let above = if said.is_empty() { 0 } else { (said.len() as i32 + 1) * look.leading };
    let height = (canvas.line(look.title) + 2 * PAD).max(TARGET);
    let fitting = ((room.height - above) / height).max(1) as usize;
    let pages = rows.len().div_ceil(fitting).max(1);
    let page = page.min(pages - 1);
    let turn = if pages > 1 { format!("{} / {pages}", page + 1) } else { String::new() };
    let content = canvas.frame(&Frame { foot: ["", &turn, ""], ..blank }).content;
    let side = canvas.ascent(look.label) * 2 / 3;
    let mut painted = Vec::new();
    for (place, line) in said.iter().enumerate() {
        let baseline = content.top + place as i32 * look.leading + canvas.ascent(look.regular);
        canvas.text(look.regular, content.left, baseline, line);
    }
    for (place, (at, row)) in rows.iter().enumerate().skip(page * fitting).take(fitting).enumerate() {
        let area = Rect { top: content.top + above + place as i32 * height, height, ..content };
        let baseline = area.top + (height + canvas.ascent(look.title)) / 2 - canvas.ascent(look.title) / 6;
        let mut left = area.left;
        if let Some(is_taken) = row.mark {
            let mark = Rect { left, top: baseline - side, width: side, height: side };
            canvas.picture.frame(&mark, LINE, look.ink);
            if is_taken {
                canvas.fill(&mark, look.ink);
            }
            left += side + PAD;
        }
        let detail = canvas.label(&row.detail);
        let detail_width = canvas.width(look.label, &detail);
        let label = canvas.fitted(look.title, &row.label, area.right() - left - detail_width - PAD);
        canvas.text(look.title, left, baseline, &label);
        canvas.flush_right(look.label, area.right(), baseline, &detail);
        if look.chrome != Chrome::Windows {
            canvas.fill(&Rect { top: area.bottom() - LINE, height: LINE, ..area }, look.ink);
        }
        painted.push((area, at));
    }
    Menu { rows: painted, pages, top: content.top }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::Fonts;
    use crate::gfx::picture::Picture;
    use crate::ui::themes;

    #[test]
    fn rows_fill_pages() {
        let (mut picture, fonts, look) =
            (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(Theme::Book, 1));
        let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let rows: Vec<Row> = (0..30).map(|number| Row::choice(&format!("Row {number}"), number == 3)).collect();
        let first = paint(&mut canvas, "Menu", "", &rows, 0);
        assert!(first.pages > 1 && first.rows.len() * first.pages >= 30, "as many rows a page as the room takes");
        assert!(first.rows.iter().all(|(area, _)| area.height >= TARGET), "each row large enough for a finger");
        assert!(first.rows[0].0.top >= first.top, "the rows lie under the band that goes back");
        let last = paint(&mut canvas, "Menu", "", &rows, 99);
        assert_eq!(last.rows.last().map(|(_, at)| *at), Some(29), "a page past the last is the last");
        let told = paint(&mut canvas, "Menu", "Something to say.", &rows, 0);
        assert_eq!(told.rows[0].0.top, first.rows[0].0.top + 2 * look.leading, "the rows lie under what is said");
    }
}
