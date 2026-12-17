use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Frame, HAIRLINE, PAD, TARGET, Taps};
use crate::ui::look::Type;

/// The lines the title of an entry has, whether it takes them or not.
const TITLE_LINES: usize = 2;
/// The most lines any other label takes, and what is said of it.
const LABEL_LINES: usize = 3;
const SAID_LINES: usize = 3;
/// The gray of what is read to its end: the panel's lightest that still stands out from white by the 4.5 to 1 that text needs.
const DONE: u8 = 0x66;

/// A line of a list: what it is, what stands for it now, and for a choice whether it is the one taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// The name of the group it is the first row of, which stands over it and again at the top of each further page.
    pub group: String,
    /// Whether a line parts its group from what stands before.
    pub is_parted: bool,
    /// Whether it is an entry: as high as every other one, its lines held together by a bracket.
    pub is_entry: bool,
    /// Of a text to read the facts over its title and those beneath it.
    pub over: Vec<String>,
    pub label: String,
    /// What is said of it, in a sentence, beneath its label.
    pub said: String,
    pub under: Vec<String>,
    /// At the right of its first line.
    pub detail: String,
    pub mark: Option<bool>,
    /// Whether what it leads to is read to its end.
    pub is_done: bool,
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

/// A row as it is set: its lines, each with what it is set in and how far its baseline lies under the first one's, and how far the last one's does.
struct Set {
    lines: Vec<(Type, i32, String)>,
    further: i32,
}

/// Where a painted list can be tapped: its rows, each with its place among all rows, left of which pixel a row's mark is meant, and what stands around them; what the frame leaves for the list, and the rows of each page.
#[derive(Default)]
pub struct Menu {
    pub rows: Vec<(Rect, usize)>,
    pub marks: i32,
    pub content: Rect,
    pub pages: Vec<Range<usize>>,
    pub taps: Taps,
}

/// What the rows of a list are measured by in a look.
struct Measures {
    /// A mark's side.
    side: i32,
    /// From a baseline to the next: between the label's lines, between lines of facts, and from the label to the facts beneath it, clear of what hangs below it.
    line: i32,
    small: i32,
    beneath: i32,
    /// The lines of a text's entry stand closer, as its bracket holds them together: from one of its title's to the next, and from the first baseline to the last.
    close: i32,
    last: i32,
    /// The height of the bracket, and how far what it holds stands in from its left and from its right.
    tall: i32,
    held: [i32; 2],
    /// What the name of a group takes.
    named: i32,
}

/// A list as it is laid out: what is said over it in lines with the height they take, of each row the name of its group and its own height, and the rows of each page.
struct Laid<'a> {
    said: Vec<String>,
    above: i32,
    rows: Vec<(&'a str, i32)>,
    pages: Vec<Range<usize>>,
}

impl Measures {
    fn of(canvas: &Canvas) -> Self {
        let look = canvas.look;
        let (title, label) = (canvas.ascent(look.title), canvas.ascent(look.label));
        let close = title + HAIRLINE;
        let last = TITLE_LINES as i32 * close + label + title / 5;
        Self {
            side: label * 2 / 3,
            line: canvas.line(look.title),
            small: canvas.line(look.label),
            beneath: label + title * 2 / 5,
            close,
            last,
            tall: label + last,
            held: canvas.held(),
            named: canvas.line(look.emphasis),
        }
    }

    /// Sets a row's lines in a column of a width.
    fn set(&self, canvas: &Canvas, row: &Row, width: i32) -> Set {
        let (look, last) = (canvas.look, self.last);
        let mark = if row.mark.is_some() { self.side + PAD } else { 0 };
        let beside = width - mark - if row.is_entry { self.held[0] + self.held[1] } else { 0 };
        let before = beside - canvas.width(look.label, &row.detail) - PAD;
        let mut lines = Vec::new();
        let mut stand = |kind: Type, first: i32, step: i32, texts: Vec<String>| {
            lines.extend(texts.into_iter().enumerate().map(|(place, text)| (kind, first + place as i32 * step, text)));
        };
        if row.over.is_empty() {
            let label = canvas.wrapped(look.title, &row.label, before, LABEL_LINES);
            let said = canvas.wrapped(look.label, &row.said, beside, SAID_LINES);
            let under = (label.len() as i32 - 1).max(0) * self.line + self.beneath;
            stand(look.title, 0, self.line, label);
            stand(look.label, under, self.small, said);
            let further = lines.last().map_or(0, |(_, under, _)| *under);
            return Set { lines, further };
        }
        // The facts of every text lie at the same places, whatever its title leaves between them.
        let title = canvas.wrapped(look.title, &row.label, beside, TITLE_LINES);
        let is_short = title.len() < TITLE_LINES;
        stand(look.label, 0, 0, [canvas.told(&row.over, before)].into());
        stand(look.title, self.close, self.close, title);
        if is_short {
            stand(look.label, last - self.small, 0, [canvas.fitted(look.label, &row.said, beside)].into());
        }
        stand(look.label, last, 0, [canvas.told(&row.under, beside)].into());
        Set { lines, further: last }
    }

    /// The height of a row; that of an entry is the same whatever it tells.
    fn height(&self, canvas: &Canvas, row: &Row, width: i32) -> i32 {
        match row.is_entry {
            true => self.tall + canvas.look.apart,
            false => {
                let further = self.set(canvas, row, width).further;
                (canvas.ascent(canvas.look.title) + further + 5 * PAD / 2).max(TARGET)
            }
        }
    }

    /// The room over a row of a group for the group's name: clear of the row before it, and clear of the line where one parts them.
    fn name(&self, row: &Row, group: &str, is_on_top: bool) -> i32 {
        match (is_on_top, row.group.is_empty(), row.is_parted) {
            (true, _, _) if group.is_empty() => 0,
            (true, _, _) => self.named + PAD / 2,
            (false, true, _) => 0,
            (false, false, false) => self.named + 3 * PAD / 2,
            (false, false, true) => self.named + 5 * PAD / 2,
        }
    }

    fn lay<'a>(&self, canvas: &Canvas, content: &Rect, said: &str, rows: &'a [Row]) -> Laid<'a> {
        let look = canvas.look;
        let said = canvas.wrapped(look.regular, said, content.width, usize::MAX);
        let above = if said.is_empty() { 0 } else { (said.len() as i32 + 1) * look.leading };
        let mut group = "";
        let grouped = rows.iter().map(|row| {
            group = if row.group.is_empty() { group } else { &row.group };
            (group, self.height(canvas, row, content.width))
        });
        let grouped: Vec<(&str, i32)> = grouped.collect();
        let heights = rows.iter().zip(&grouped);
        let heights =
            heights.map(|(row, (group, height))| [false, true].map(|top| self.name(row, group, top) + height));
        let pages = paged(&heights.collect::<Vec<_>>(), content.height - above);
        Laid { said, above, rows: grouped, pages }
    }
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

/// How many pages a list's rows take under what is to be said over them, in what a frame leaves for it.
pub fn pages(canvas: &Canvas, content: &Rect, said: &str, rows: &[Row]) -> usize {
    Measures::of(canvas).lay(canvas, content, said, rows).pages.len()
}

/// Paints a page of a list's rows in its frame, under what is to be said over them.
pub fn paint(canvas: &mut Canvas, frame: &Frame, said: &str, rows: &[Row], page: usize) -> Menu {
    let look = canvas.look;
    let framed = canvas.frame(frame);
    let (content, measures) = (framed.content, Measures::of(canvas));
    let Laid { said, above, rows: laid, pages } = measures.lay(canvas, &content, said, rows);
    let page = page.min(pages.len() - 1);
    if pages.len() > 1 {
        canvas.number(&framed, page, pages.len());
    }
    let Measures { side, tall, held: [held, clear], named, .. } = measures;
    let shown = pages[page].clone();
    let name = |at: usize| measures.name(&rows[at], laid[at].0, at == shown.start);
    // The entries of a page share what it leaves free, as if it held all it has room for, so that they stand alike on a full one and on one that is not.
    let used: i32 = shown.clone().map(|at| name(at) + laid[at].1).sum();
    let (free, entry) = ((content.height - above - used).max(0), tall + look.apart);
    let count = rows[shown.clone()].iter().filter(|row| row.is_entry).count() as i32;
    let spread = free % entry / (count + free / entry).max(1);
    let mut painted = Vec::new();
    for (place, line) in said.iter().enumerate() {
        let baseline = content.top + place as i32 * look.leading + canvas.ascent(look.regular);
        canvas.text(look.regular, content.left, baseline, line);
    }
    let mut top = content.top + above;
    for at in shown.clone() {
        let (row, (group, height), set) = (&rows[at], laid[at], measures.set(canvas, &rows[at], content.width));
        let name = name(at);
        if name > 0 {
            if row.is_parted && at != shown.start {
                canvas.part(&content, top + PAD);
            }
            let group = canvas.fitted(look.emphasis, group, content.width);
            canvas.text(look.emphasis, content.left, top + name - named + canvas.ascent(look.emphasis), &group);
        }
        let height = height + if row.is_entry { spread } else { 0 };
        let area = Rect { top: top + name, height, ..content };
        let bracket = area.top + (look.apart + spread) / 2;
        // The capitals of a text's first line, three quarters as high as that line's ascent, reach up to the bracket's top.
        let baseline = match row.over.is_empty() {
            true => canvas.middle(look.title, &area, set.further),
            false => bracket + canvas.ascent(look.label) * 3 / 4,
        };
        let (mut left, mut right) = (area.left, area.right());
        if let Some(is_taken) = row.mark {
            let mark = Rect { left, top: baseline - side, width: side, height: side };
            canvas.picture.frame(&mark, HAIRLINE, look.ink);
            if is_taken {
                canvas.fill(&mark, look.ink);
            }
            left += side + PAD;
        }
        if row.is_entry {
            canvas.bracket(&Rect { left, top: bracket, width: right - left, height: tall });
            (left, right) = (left + held, right - clear);
        }
        canvas.flush_right(look.label, right, baseline, &row.detail);
        for (kind, under, shown) in &set.lines {
            let gray = if row.is_done && *kind == look.title { DONE } else { look.ink };
            canvas.text_in(*kind, left, baseline + under, shown, gray);
        }
        painted.push((area, at));
        top = area.bottom();
    }
    Menu { rows: painted, marks: (content.left + side + PAD).max(TARGET), content, pages, taps: framed.taps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::Theme;
    use crate::gfx::WHITE;
    use crate::gfx::face::{Fonts, MEDIUM};
    use crate::gfx::font::samples;
    use crate::gfx::picture::Picture;
    use crate::ui::elements::Foot;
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
        let pages = first.pages.len();
        assert!(pages > 1 && first.rows.len() * pages >= 30, "as many rows a page as the room takes");
        assert!(first.rows.iter().all(|(area, _)| area.height >= TARGET), "each row large enough for a finger");
        assert!(first.rows[0].0.top >= first.taps.top, "the rows lie under the header");
        assert!(first.marks >= TARGET && first.marks > first.rows[0].0.left, "and so is what stands before its label");
        let (last, ..) = shown("", &rows, 99);
        assert_eq!(last.rows.last().map(|(_, at)| *at), Some(29), "a page past the last is the last");
        let (told, ..) = shown("Something to say.", &rows, 0);
        assert_eq!(told.rows[0].0.top, first.rows[0].0.top + 2 * look.leading, "the rows lie under what is said");
    }

    #[test]
    fn groups_stand_over_their_rows() {
        let written = Row { said: "What it is".into(), ..Row::new("A Piece", "Unread") };
        let rows = [Row::new("One", "").under_group("Group"), Row::new("Two", ""), written];
        let (menu, ..) = shown("", &rows, 0);
        let [(one, _), (two, _), (piece, _)] = menu.rows[..] else { panic!("three rows") };
        assert!(
            one.top > menu.taps.top + PAD && two.top == one.bottom(),
            "the group's name takes room over its first row alone"
        );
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
    fn entries_are_of_one_height() {
        let (mut picture, mut fonts) = (Picture::new(1072, 1448, WHITE), Fonts::default());
        let look = themes::look(Theme::Terminal, MEDIUM);
        [look.title, look.label].into_iter().for_each(|kind| fonts.add(kind.face, kind.em, samples::strike()));
        let entry = |label: &str, said: &str, under: &str| Row {
            is_entry: true,
            over: Vec::from(["Aeon".into()]),
            said: said.into(),
            under: Vec::from([under.into()]),
            ..Row::new(label, "Finished")
        };
        let long = "word ".repeat(200);
        let ticked = Row { mark: Some(true), ..entry("Short", "", "") };
        let source = Row { is_entry: true, said: "What it holds".into(), ..Row::new("A Source", "") };
        let rows = [source, entry(&long, &long, &long), entry("Short", &long, "A. Writer"), ticked];
        let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let menu = paint(&mut canvas, &Frame::default(), "", &rows, 0);
        let mark = canvas.ascent(look.label) * 2 / 3 + PAD;
        let [(first, _), (second, _), (third, _), (ticked, _)] = menu.rows[..] else { panic!("four rows") };
        assert!([second, third, ticked].iter().all(|row| row.height == first.height), "whatever they tell");
        // How many pixels of a row's height the bracket's line takes, that far from the row's left edge.
        let held = |row: &Rect, from: i32| {
            let left = (row.left + from + 1) as usize;
            row.rows().filter(|y| picture.pixels()[*y as usize * picture.width() + left] == look.ink).count()
        };
        assert!(held(&first, 0) > TARGET as usize, "with a bracket along each");
        assert_eq!([held(&second, 0), held(&third, 0), held(&ticked, mark)], [held(&first, 0); 3], "behind its mark");
    }

    #[test]
    fn page_holds_five_entries_in_every_theme() {
        let entry = |group: &str| Row { is_entry: true, is_parted: true, ..Row::new("Title", "").under_group(group) };
        let front = Frame { foot: Foot::Sections { names: ["One", "Two"], open: 0 }, ..Frame::default() };
        let list = Frame { status: Some(("List from 17:40", ["Refresh", ""])), ..Frame::default() };
        for theme in Theme::ALL {
            let (mut picture, fonts, look) =
                (Picture::new(1072, 1448, WHITE), Fonts::default(), themes::look(theme, MEDIUM));
            let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
            for (frame, groups) in [(front, ["Sources", "Opened"]), (list, ["", ""])] {
                let mut rows: Vec<Row> = (0..15).map(|_| entry("")).collect();
                (rows[0], rows[3]) = (entry(groups[0]), entry(groups[1]));
                let content = canvas.frame(&frame).content;
                assert_eq!(pages(&canvas, &content, "", &rows), 3, "as is known without painting");
                for page in 0..3 {
                    let menu = paint(&mut canvas, &frame, "", &rows, page);
                    assert_eq!(menu.pages, [0..5, 5..10, 10..15], "{theme:?}, {groups:?}");
                    assert_eq!(menu.content, content);
                    let left = content.bottom() - menu.rows[4].0.bottom();
                    assert!((0..5).contains(&left), "they fill page {page} down to its foot: {left}, {theme:?}");
                }
                let full = paint(&mut canvas, &frame, "", &rows, 0).rows;
                let begun = paint(&mut canvas, &frame, "", &rows[..4], 0).rows;
                assert_eq!(begun, full[..4], "and stand at the same places where one is still to come");
            }
        }
    }

    #[test]
    fn line_stands_only_where_a_group_is_parted() {
        let lines = |is_parted: bool| {
            let rows = [Row::new("One", ""), Row { is_parted, ..Row::new("Two", "").under_group("Group") }];
            let (menu, picture, look) = shown("", &rows, 0);
            let [(one, _), (two, _)] = menu.rows[..] else { panic!("two rows") };
            let dark = |y: &i32| picture.pixels()[*y as usize * picture.width() + one.left as usize] == look.ink;
            ((one.bottom()..two.top).filter(dark).count(), (one.top..one.bottom()).filter(dark).count())
        };
        assert_eq!(
            (lines(true), lines(false)),
            ((HAIRLINE as usize, 0), (0, 0)),
            "over its name, and none under a row"
        );
    }
}
