use alloc::vec::Vec;
use core::ops::Range;

/// A line on its way into pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The block the line is of, and the line's place among that block's lines.
    pub block: usize,
    pub line: usize,
    /// Whether it stays on a page with the line that follows it, as a heading does and a line beside a large first letter.
    pub is_kept: bool,
    pub height: i32,
    /// The space above it where it does not begin a page.
    pub gap: i32,
    /// Its top lies a multiple of this under the page's: a line of text stands on one of the page's lines, a row that stands anywhere has 1.
    pub grid: i32,
}

impl Row {
    /// Where it begins on a page whose rows before it end at `used`: under its gap, on its grid.
    pub fn top(&self, used: i32, is_first: bool) -> i32 {
        let top = used + if is_first { 0 } else { self.gap };
        (top + self.grid - 1) / self.grid * self.grid
    }
}

/// The rows of each page: whole lines, no line last on a page that is kept with the next. A first page that is shorter than the others, and too short for the rows that belong together at its top, holds none.
pub fn paginate(rows: &[Row], first_height: i32, height: i32) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let room = if pages.is_empty() { first_height } else { height };
        let mut used = 0;
        let mut end = start;
        while end < rows.len() {
            let row = &rows[end];
            let bottom = row.top(used, end == start) + row.height;
            if bottom > room && end > start {
                break;
            }
            used = bottom;
            end += 1;
        }
        let is_short = pages.is_empty() && first_height < height;
        let end = match settle(rows, start, end) {
            Some(end) if !is_short || rows[0].height <= first_height => end,
            None if !is_short => end,
            _ => start,
        };
        pages.push(start..end);
        start = end;
    }
    pages
}

/// Moves a page's end back until it parts nothing that belongs together; none where no row is left on the page then.
fn settle(rows: &[Row], start: usize, end: usize) -> Option<usize> {
    let mut at = end;
    while at < rows.len() && at > start && rows[at - 1].is_kept {
        at -= 1;
    }
    (at > start).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of 10 high for blocks of these line counts; a count below zero is a heading of one line.
    fn rows(blocks: &[i32]) -> Vec<Row> {
        let mut rows = Vec::new();
        for (block, count) in blocks.iter().enumerate() {
            let lines = count.unsigned_abs() as usize;
            let row = |line| Row { block, line, is_kept: *count < 0, height: 10, gap: 0, grid: 1 };
            rows.extend((0..lines).map(row));
        }
        rows
    }

    #[test]
    fn pages_hold_whole_lines() {
        let rows = rows(&[2, 2, 2]);
        assert_eq!(
            paginate(&rows, 20, 30),
            [0..2, 2..5, 5..6],
            "the first page is shorter, the others take three lines"
        );
        let gapped: Vec<Row> = rows.iter().map(|row| Row { gap: if row.line == 0 { 5 } else { 0 }, ..*row }).collect();
        assert_eq!(
            paginate(&gapped, 24, 24),
            [0..2, 2..4, 4..6],
            "the gap above a paragraph counts, but not at a page's top"
        );
        let lined: Vec<Row> = rows.iter().map(|row| Row { height: 7, grid: 10, ..*row }).collect();
        assert_eq!(
            paginate(&lined, 30, 30),
            [0..3, 3..6],
            "a row on a grid begins on it, not where the one before ends"
        );
        assert_eq!(paginate(&rows, 9, 30), [0..0, 0..3, 3..6], "a first page with no room for a line holds none");
    }

    #[test]
    fn nothing_is_parted_that_belongs_together() {
        assert_eq!(paginate(&rows(&[2, -1, 3]), 30, 30), [0..2, 2..5, 5..6], "a heading goes over with its text");
        assert_eq!(paginate(&rows(&[2, 5]), 60, 60), [0..6, 6..7], "a paragraph parts before its last line");
        assert_eq!(paginate(&rows(&[2, 5]), 30, 60), [0..3, 3..7], "and after its first");
        assert_eq!(paginate(&rows(&[-1, -1, 4]), 20, 40), [0..0, 0..4, 4..6], "headings go over to their text");
        assert_eq!(paginate(&rows(&[-1, -1, -1]), 20, 20), [0..2, 2..3], "a page of headings alone is left as it is");
        let mut beside = rows(&[5]);
        beside[0].is_kept = true;
        assert_eq!(paginate(&beside, 10, 60), [0..0, 0..5], "the lines beside a large letter stay together");
    }
}
