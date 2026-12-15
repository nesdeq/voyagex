use alloc::vec::Vec;
use core::ops::Range;

/// A paragraph of more lines than this is not left with one line alone at a page's top or foot.
const SHORT_PARAGRAPH: usize = 3;

/// A line on its way into pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The block the line is of, and the line's place among that block's lines.
    pub block: usize,
    pub line: usize,
    /// How many lines its block has.
    pub lines: usize,
    pub is_heading: bool,
    pub height: i32,
    /// The space above it where it does not begin a page.
    pub gap: i32,
}

/// The rows of each page: whole lines, no heading last on a page, no line of a longer paragraph alone at a page's top or foot. A first page too short for the first row holds none.
pub fn paginate(rows: &[Row], first_height: i32, height: i32) -> Vec<Range<usize>> {
    let mut pages = Vec::new();
    let mut start = 0;
    if rows.first().is_some_and(|row| row.height > first_height) {
        pages.push(0..0);
    }
    while start < rows.len() {
        let room = if pages.is_empty() { first_height } else { height };
        let mut used = 0;
        let mut end = start;
        while end < rows.len() {
            let row = &rows[end];
            let needed = row.height + if end > start { row.gap } else { 0 };
            if used + needed > room && end > start {
                break;
            }
            used += needed;
            end += 1;
        }
        let end = settle(rows, start, end);
        pages.push(start..end);
        start = end;
    }
    pages
}

/// Moves a page's end back until it parts nothing that belongs together, as long as the page keeps a row.
fn settle(rows: &[Row], start: usize, end: usize) -> usize {
    let mut at = end;
    while at < rows.len() && at > start + 1 {
        let (last, next) = (&rows[at - 1], &rows[at]);
        let is_long = |row: &Row| row.lines > SHORT_PARAGRAPH;
        let is_widow = is_long(next) && next.block == last.block && next.line + 1 == next.lines;
        let is_orphan = is_long(last) && last.line == 0 && next.block == last.block;
        if !(last.is_heading || is_widow || is_orphan) {
            return at;
        }
        at -= 1;
    }
    if at > start + 1 || at == rows.len() { at } else { end }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of 10 high for blocks of these line counts; a count below zero is a heading of one line.
    fn rows(blocks: &[i32]) -> Vec<Row> {
        let mut rows = Vec::new();
        for (block, count) in blocks.iter().enumerate() {
            let lines = count.unsigned_abs() as usize;
            let row = |line| Row { block, line, lines, is_heading: *count < 0, height: 10, gap: 0 };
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
        assert_eq!(paginate(&rows, 9, 30), [0..0, 0..3, 3..6], "a first page with no room for a line holds none");
    }

    #[test]
    fn nothing_is_parted_that_belongs_together() {
        assert_eq!(paginate(&rows(&[2, -1, 3]), 30, 30), [0..2, 2..5, 5..6], "a heading goes over with its text");
        assert_eq!(paginate(&rows(&[2, 5]), 60, 60), [0..5, 5..7], "a last line takes the one before it along");
        assert_eq!(paginate(&rows(&[2, 5]), 30, 60), [0..2, 2..7], "a first line does not stay behind alone");
        assert_eq!(paginate(&rows(&[2, 3]), 30, 30), [0..3, 3..5], "a paragraph of three lines may part anywhere");
        assert_eq!(paginate(&rows(&[-1, -1, 4]), 20, 40), [0..2, 2..6], "a page of headings alone is left as it is");
    }
}
