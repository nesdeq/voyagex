use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::domain::library::{Entry, Index, Progress};
use crate::gfx::Rect;
use crate::ui::elements::{Canvas, Frame, TARGET};
use crate::ui::look::Chrome;

const NAME: &str = "Voyagex";
const PAD: i32 = 16;
const LINE: i32 = 2;
const DOT: char = '\u{B7}';
/// The most lines a title takes.
const TITLE_LINES: usize = 2;

/// Where the front page's rows lie, each with its entry's place in the index, and how many pages the list has.
pub struct Front {
    pub rows: Vec<(Rect, usize)>,
    pub pages: usize,
}

/// An entry's title as the list shows it, in its lines.
fn title(canvas: &Canvas, entry: &Entry, is_current: bool, width: i32) -> Vec<String> {
    let look = canvas.look;
    let shown = match is_current && look.chrome == Chrome::Inverse {
        true => format!("> {}", entry.title),
        false => entry.title.clone(),
    };
    canvas.wrapped(look.title, &shown, width, TITLE_LINES)
}

/// The entries of each page of rows of these heights.
fn pages(heights: &[i32], room: i32) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (at, height) in heights.iter().enumerate() {
        if used + height > room && at > start {
            pages.push(start..at);
            (start, used) = (at, 0);
        }
        used += height;
    }
    pages.push(start..heights.len());
    pages
}

/// Paints a page of the list of every article, newest first.
pub fn paint(canvas: &mut Canvas, index: &Index, page: usize, date: &str, current: Option<usize>) -> Front {
    let look = canvas.look;
    let name = if look.chrome == Chrome::Windows { "Edition" } else { NAME };
    let blank = Frame { title: name, note: date, foot: [""; 3], is_closable: false };
    let room = canvas.frame(&blank).content;
    let side = canvas.ascent(look.label) * 2 / 3;
    let width = room.width - side - PAD;
    let lines = |entry: &Entry, at: usize| title(canvas, entry, current == Some(at), width).len() as i32;
    let around = 2 * canvas.ascent(look.label) + 5 * PAD / 2;
    let height = |entry: &Entry, at: usize| (around + lines(entry, at) * canvas.line(look.title)).max(TARGET);
    let heights: Vec<i32> = index.entries.iter().enumerate().map(|(at, entry)| height(entry, at)).collect();
    let pages = pages(&heights, room.height);
    let page = page.min(pages.len() - 1);
    let unread = index.entries.iter().filter(|entry| entry.progress == Progress::Unread).count();
    let (turn, count) = (format!("{} / {}", page + 1, pages.len()), format!("{unread} unread"));
    let content = canvas.frame(&Frame { foot: ["", &turn, &count], ..blank }).content;
    let mut rows = Vec::new();
    let mut top = content.top;
    for at in pages[page].clone() {
        let area = Rect { top, height: heights[at], ..content };
        row(canvas, &area, &index.entries[at], current == Some(at), side);
        rows.push((area, at));
        top += heights[at];
    }
    Front { rows, pages: pages.len() }
}

/// An article's line of the list: its mark, where and when it appeared, its title, who wrote it and how long it is.
fn row(canvas: &mut Canvas, area: &Rect, entry: &Entry, is_current: bool, side: i32) {
    let look = canvas.look;
    let label = look.label;
    let left = area.left + side + PAD;
    let mut baseline = area.top + PAD / 2 + canvas.ascent(label);

    let mark = Rect { left: area.left, top: baseline - side, width: side, height: side };
    canvas.picture.frame(&mark, LINE, look.ink);
    let filled = match entry.progress {
        Progress::Unread => side,
        Progress::Begun(_, far) => side * i32::from(far) / 100,
        Progress::Read => 0,
    };
    canvas.fill(&Rect { width: filled, ..mark }, look.ink);

    let facts = canvas.label(&format!("{} {DOT} {}", entry.source, entry.published));
    canvas.text(label, left, baseline, &facts);
    for line in title(canvas, entry, is_current, area.right() - left) {
        baseline += canvas.line(look.title);
        canvas.text(look.title, left, baseline, &line);
    }
    baseline += canvas.ascent(label) + PAD;
    let mut facts: Vec<String> = Vec::new();
    facts.extend((!entry.author.is_empty()).then(|| entry.author.clone()));
    facts.push(format!("{} words", entry.words));
    facts.extend(entry.has_brief.then(|| "brief".into()));
    let mut x = left;
    if entry.is_blocked {
        lock(canvas, x, baseline, side);
        x += side + PAD / 2;
        facts.push("blocked".into());
    }
    let facts = canvas.label(&facts.join(&format!(" {DOT} ")));
    canvas.text(label, x, baseline, &facts);
    if look.chrome == Chrome::Ruled {
        canvas.fill(&Rect { top: area.bottom() - LINE, height: LINE, ..*area }, look.ink);
    }
}

/// A padlock: a body with a shackle over it.
fn lock(canvas: &mut Canvas, left: i32, baseline: i32, side: i32) {
    let ink = canvas.look.ink;
    let body = Rect { left, top: baseline - side * 3 / 5, width: side, height: side * 3 / 5 };
    canvas.fill(&body, ink);
    let shackle = Rect { left: left + side / 5, top: baseline - side, width: side * 3 / 5, height: side / 2 };
    canvas.picture.frame(&shackle, LINE, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fill_pages() {
        assert_eq!(pages(&[40, 40, 40, 40, 40], 100), [0..2, 2..4, 4..5], "as many rows as the room takes");
        assert_eq!(pages(&[150, 40], 100), [0..1, 1..2], "a row taller than the room has a page of its own");
        assert_eq!(pages(&[], 100).len(), 1, "an empty list has one empty page");
    }
}
