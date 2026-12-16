use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Foot, Frame, TARGET};

const PAD: i32 = 16;
const LINE: i32 = 2;
/// The height of the bar under a row that shows how far what it leads to is read.
const BAR: i32 = 6;
/// The most lines a label takes, and what is said of it.
const LABEL_LINES: usize = 3;
const SAID_LINES: usize = 3;
/// The gray of what is read to its end: the panel's lightest that still stands out from white by the 4.5 to 1 that text needs.
const DONE: u8 = 0x66;
const WHOLE: u8 = 100;

/// A line of a list: what it is, what stands for it now, and for a choice whether it is the one taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// The name of the group it is the first row of, which stands over it and again at the top of each further page.
    pub group: String,
    /// The facts over its label and those beneath it.
    pub over: Vec<String>,
    pub label: String,
    /// What is said of it, in a sentence, between its label and its facts.
    pub said: String,
    pub under: Vec<String>,
    /// At the right of its first line.
    pub detail: String,
    pub mark: Option<bool>,
    /// How far what it leads to is read, in hundredths; none for what was never opened.
    pub far: Option<u8>,
}

impl Row {
    pub fn new(label: &str, detail: &str) -> Self {
        Self { label: label.into(), detail: detail.into(), ..Self::default() }
    }

    /// A choice among others, marked where it is the one taken.
    pub fn choice(label: &str, is_taken: bool) -> Self {
        Self { label: label.into(), mark: Some(is_taken), ..Self::default() }
    }

    /// The row as the first of a group.
    pub fn under_group(self, group: &str) -> Self {
        Self { group: group.into(), ..self }
    }
}

/// A row as it is set: the name of its group, its facts and its label in lines, how high its first line stands and how far its last baseline lies under its first, and its own height.
struct Set<'a> {
    group: &'a str,
    over: Vec<String>,
    label: Vec<String>,
    under: Vec<String>,
    first: i32,
    further: i32,
    height: i32,
}

/// Where a painted list can be tapped: its rows, each with its place among all rows, and its foot.
#[derive(Default)]
pub struct Menu {
    pub rows: Vec<(Rect, usize)>,
    pub pages: usize,
    /// Above this lies the top band.
    pub top: i32,
    pub foot: [Rect; 2],
}

/// The rows of each page, from the height each takes within a page and at the top of one.
fn paged(heights: &[[i32; 2]], room: i32) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (at, [within, on_top]) in heights.iter().enumerate() {
        if at > start && used + within > room {
            pages.push(start..at);
            (start, used) = (at, 0);
        }
        used += if at == start { on_top } else { within };
    }
    pages.push(start..heights.len());
    pages
}

/// Paints a page of a list's rows in its frame, under what is to be said over them. The page's number stands at the foot, or where the foot holds the sections beside the last group's name.
pub fn paint(canvas: &mut Canvas, frame: &Frame, said: &str, rows: &[Row], page: usize) -> Menu {
    let look = canvas.look;
    let room = canvas.frame(frame).content;
    let said = canvas.wrapped(look.regular, said, room.width, usize::MAX);
    let above = if said.is_empty() { 0 } else { (said.len() as i32 + 1) * look.leading };
    let side = canvas.ascent(look.label) * 2 / 3;
    // From a baseline to the next: between the label's lines, between lines of facts, and from the label to the facts beneath it, clear of what hangs below it.
    let (line, small) = (canvas.line(look.title), canvas.line(look.label));
    let beneath = canvas.ascent(look.label) + canvas.ascent(look.title) * 2 / 5;
    let mut group = "";
    let set: Vec<Set> = rows
        .iter()
        .map(|row| {
            if !row.group.is_empty() {
                group = &row.group;
            }
            let mark = if row.mark.is_some() { side + PAD } else { 0 };
            let detail = canvas.width(look.label, &row.detail) + PAD;
            let room = room.width - mark;
            let over = canvas.facts(&row.over, room - detail);
            let label = if over.is_empty() { room - detail } else { room };
            let label = canvas.wrapped(look.title, &row.label, label, LABEL_LINES);
            let mut under = canvas.wrapped(look.label, &row.said, room, SAID_LINES);
            under.extend(canvas.facts(&row.under, room));
            let steps = |lines: usize, first: i32, step: i32| match lines as i32 {
                0 => 0,
                lines => first + (lines - 1) * step,
            };
            let further =
                steps(over.len(), line, small) + steps(label.len(), 0, line) + steps(under.len(), beneath, small);
            let first = canvas.ascent(if over.is_empty() { look.title } else { look.label });
            Set { group, over, label, under, first, further, height: (first + further + 5 * PAD / 2).max(TARGET) }
        })
        .collect();
    let name = |at: usize, is_on_top: bool| {
        let is_named = !rows[at].group.is_empty() || is_on_top && !set[at].group.is_empty();
        if is_named { small + 2 * PAD } else { 0 }
    };
    let heights: Vec<[i32; 2]> =
        (0..rows.len()).map(|at| [false, true].map(|top| name(at, top) + set[at].height)).collect();
    let pages = paged(&heights, room.height - above);
    let page = page.min(pages.len() - 1);
    let turn = if pages.len() > 1 { format!("{} / {}", page + 1, pages.len()) } else { String::new() };
    let foot = match frame.foot {
        Foot::Back { action, .. } => Foot::Back { turn: &turn, action },
        sections => sections,
    };
    let framed = canvas.frame(&Frame { foot, ..*frame });
    let content = framed.content;
    let mut painted = Vec::new();
    for (place, line) in said.iter().enumerate() {
        let baseline = content.top + place as i32 * look.leading + canvas.ascent(look.regular);
        canvas.text(look.regular, content.left, baseline, line);
    }
    let mut top = content.top + above;
    let mut named = None;
    for at in pages[page].clone() {
        let (row, set) = (&rows[at], &set[at]);
        let name = name(at, at == pages[page].start);
        if name > 0 {
            let group = canvas.fitted(look.label, set.group, content.width - canvas.width(look.label, &turn) - PAD);
            let baseline = top + PAD + canvas.ascent(look.label);
            canvas.text(look.label, content.left, baseline, &group);
            canvas.fill(&Rect { top: top + name - LINE, height: LINE, ..content }, look.ink);
            named = Some(baseline);
        }
        let area = Rect { top: top + name, height: set.height, ..content };
        // The lines stand in the row's middle, a little above it, as what hangs below a baseline weighs less.
        let mut baseline = area.top + (set.height + set.first - set.further) / 2 - set.first / 6;
        let mut left = area.left;
        if let Some(is_taken) = row.mark {
            let mark = Rect { left, top: baseline - side, width: side, height: side };
            canvas.picture.frame(&mark, LINE, look.ink);
            if is_taken {
                canvas.fill(&mark, look.ink);
            }
            left += side + PAD;
        }
        canvas.flush_right(look.label, area.right(), baseline, &row.detail);
        for (place, shown) in set.over.iter().enumerate() {
            canvas.text(look.label, left, baseline, shown);
            baseline += if place + 1 < set.over.len() { small } else { line };
        }
        let gray = if row.far == Some(WHOLE) { DONE } else { look.ink };
        for (place, shown) in set.label.iter().enumerate() {
            baseline += if place > 0 { line } else { 0 };
            canvas.text_in(look.title, left, baseline, shown, gray);
        }
        for (place, shown) in set.under.iter().enumerate() {
            baseline += if place > 0 { small } else { beneath };
            canvas.text(look.label, left, baseline, shown);
        }
        canvas.fill(&Rect { top: area.bottom() - LINE, height: LINE, ..area }, look.ink);
        if let Some(far) = row.far {
            let width = area.width * i32::from(far) / i32::from(WHOLE);
            canvas.fill(&Rect { top: area.bottom() - BAR, height: BAR, width, ..area }, gray);
        }
        painted.push((area, at));
        top = area.bottom();
    }
    if let (Foot::Sections(..), Some(baseline)) = (foot, named) {
        canvas.flush_right(look.label, content.right(), baseline, &turn);
    }
    Menu { rows: painted, pages: pages.len(), top: content.top, foot: framed.foot }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::{Fonts, MEDIUM};
    use crate::gfx::picture::Picture;
    use crate::ui::look::Look;
    use crate::ui::themes;

    /// A page of a list in Book at the medium size, without strikes, and the picture it is painted into.
    fn shown(said: &str, rows: &[Row], page: usize) -> (Menu, Picture, Look) {
        let (mut picture, fonts) = (Picture::new(1072, 1448, WHITE), Fonts::default());
        let look = themes::look(Theme::Book, MEDIUM);
        let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let menu = paint(&mut canvas, &Frame { title: "Menu", ..Frame::default() }, said, rows, page);
        (menu, picture, look)
    }

    #[test]
    fn pages_take_what_fits() {
        assert_eq!(paged(&[[40; 2]; 5], 100), [0..2, 2..4, 4..5], "as many rows as the room takes");
        assert_eq!(paged(&[[150; 2], [40; 2]], 100), [0..1, 1..2], "a row taller than the room has a page of its own");
        assert_eq!(paged(&[[40, 60]; 4], 100), [0..2, 2..4], "a row at the top of a page has its group's name over it");
        assert_eq!(paged(&[], 100).len(), 1, "an empty list has one empty page");
    }

    #[test]
    fn rows_fill_pages() {
        let rows: Vec<Row> = (0..30).map(|number| Row::choice(&format!("Row {number}"), number == 3)).collect();
        let (first, _, look) = shown("", &rows, 0);
        assert!(first.pages > 1 && first.rows.len() * first.pages >= 30, "as many rows a page as the room takes");
        assert!(first.rows.iter().all(|(area, _)| area.height >= TARGET), "each row large enough for a finger");
        assert!(first.rows[0].0.top >= first.top, "the rows lie under the top band");
        let (last, ..) = shown("", &rows, 99);
        assert_eq!(last.rows.last().map(|(_, at)| *at), Some(29), "a page past the last is the last");
        let (told, ..) = shown("Something to say.", &rows, 0);
        assert_eq!(told.rows[0].0.top, first.rows[0].0.top + 2 * look.leading, "the rows lie under what is said");
    }

    #[test]
    fn groups_stand_over_their_rows() {
        let written = Row { under: Vec::from(["A. Writer".into()]), ..Row::new("A Piece", "Unread") };
        let rows = [Row::new("One", "").under_group("Group"), Row::new("Two", ""), written];
        let (menu, ..) = shown("", &rows, 0);
        let [(one, _), (two, _), (piece, _)] = menu.rows[..] else { panic!("three rows") };
        assert!(one.top > menu.top && two.top == one.bottom(), "the group's name takes room over its first row alone");
        assert_eq!((one.height, two.height), (TARGET, TARGET), "and is no part of what is tapped");
        assert!(piece.height >= two.height, "a row with something beneath its label is no lower");
        let mut many: Vec<Row> = (0..30).map(|_| Row::new("Row", "")).collect();
        many[0].group = "Group".into();
        let (first, second) = (shown("", &many, 0).0, shown("", &many, 1).0);
        assert_eq!(second.rows[0].0.top, first.rows[0].0.top, "a page that goes on with a group names it again");
        let many: Vec<Row> = many.into_iter().map(|row| row.under_group("Group")).collect();
        let (full, ..) = shown("", &many, 0);
        assert!(
            full.rows.iter().all(|(area, _)| area.bottom() <= 1448 - TARGET / 2),
            "groups count for what fits a page"
        );
    }

    #[test]
    fn bar_shows_how_far_a_row_is_read() {
        let rows = [None, Some(50), Some(100)].map(|far| Row { far, ..Row::new("A Piece", "") });
        let (menu, picture, _) = shown("", &rows, 0);
        let bar = |place: usize, hundredth: i32| {
            let area = menu.rows[place].0;
            let (x, y) = (area.left + (area.width - 1) * hundredth / 100, area.bottom() - BAR);
            picture.pixels()[y as usize * picture.width() + x as usize]
        };
        assert_eq!((bar(0, 0), bar(0, 100)), (WHITE, WHITE), "none under what was never opened");
        assert_eq!((bar(1, 40), bar(1, 60)), (0, WHITE), "half of the row's width");
        assert_eq!((bar(2, 0), bar(2, 100)), (DONE, DONE), "all of it, in gray, under what is finished");
    }
}
