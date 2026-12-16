use alloc::vec::Vec;
use core::ops::Range;

use crate::format::markdown::{Block, Style};
use crate::text::breaks::{self, FILL, FORCED, Item, WHOLE};
use crate::text::hyphen::Patterns;

/// Plain TeX's `\hyphenpenalty`.
const HYPHEN_COST: i32 = 50;
/// A space stretches by half its width and shrinks by a third, as the space of TeX's text fonts does.
const STRETCH_PART: i32 = 2;
const SHRINK_PART: i32 = 3;
const HYPHEN: &str = "-";
/// The marks after which a word may break without a hyphen added.
const DASHES: [char; 4] = ['-', '\u{2010}', '\u{2013}', '\u{2014}'];

/// How wide text is in each style, in 64ths of a pixel.
pub trait Metrics {
    fn width(&self, text: &str, style: Style) -> i32;
}

/// The column a paragraph is set in.
pub struct Column<'a> {
    pub width: i32,
    /// How far the first line stands in.
    pub indent: i32,
    /// The patterns words are hyphenated by; none sets ragged lines by first fit.
    pub patterns: Option<&'a Patterns>,
    pub drop: Option<Drop>,
}

/// A large first letter: the lines that stand beside it, the width it takes from them, and its bytes, which the lines leave out.
pub struct Drop {
    pub lines: usize,
    pub width: i32,
    pub skip: usize,
}

/// A stretch of one style on a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// From the column's left edge.
    pub x: i32,
    /// The bytes of the block's text.
    pub text: Range<usize>,
    pub style: Style,
    /// Whether a hyphen is set after it, the line breaking a word there.
    pub is_hyphenated: bool,
}

/// The runs of each line of a block set in the column.
pub fn set(block: &Block, column: &Column, metrics: &impl Metrics) -> Vec<Vec<Run>> {
    let mut items = Vec::new();
    let mut pieces: Vec<Option<(Range<usize>, Style)>> = Vec::new();
    let mut push = |item: Item, piece: Option<(Range<usize>, Style)>| {
        items.push(item);
        pieces.push(piece);
    };
    if column.indent > 0 {
        push(Item::Box { width: column.indent }, None);
    }
    let text = block.text.as_str();
    let (mut at, mut is_begun) = (0, false);
    for word in text.split(' ') {
        let (start, end) = (at, at + word.len());
        at = end + 1;
        if word.is_empty() {
            continue;
        }
        // A large first letter that is a word of its own leaves no space before the next.
        if is_begun {
            let space = metrics.width(" ", block.style_at(start - 1));
            push(Item::Glue { width: space, stretch: space / STRETCH_PART, shrink: space / SHRINK_PART }, None);
        }
        let skip = column.drop.as_ref().filter(|_| start == 0).map_or(0, |drop| drop.skip);
        for part in parts(block, (start + skip).min(end)..end, column.patterns)
            .into_iter()
            .filter(|part| !part.range.is_empty())
        {
            is_begun = true;
            let style = block.style_at(part.range.start);
            push(Item::Box { width: metrics.width(&text[part.range.clone()], style) }, Some((part.range, style)));
            if let Some(hyphen) = part.hyphen {
                let width = if hyphen { metrics.width(HYPHEN, style) } else { 0 };
                push(Item::Penalty { width, cost: HYPHEN_COST, is_flagged: true }, None);
            }
        }
    }
    push(Item::Glue { width: 0, stretch: FILL, shrink: 0 }, None);
    push(Item::Penalty { width: 0, cost: FORCED, is_flagged: false }, None);

    let fit = |items: &[Item], width: i32| match column.patterns {
        Some(_) => breaks::total_fit(items, width),
        None => breaks::first_fit(items, width),
    };
    let lines = match &column.drop {
        Some(drop) => {
            let mut lines = fit(&items, column.width - drop.width);
            if let Some(next) = lines.get(drop.lines).map(|line| line.start) {
                lines.truncate(drop.lines);
                let rest = fit(&items[next..], column.width).into_iter();
                lines.extend(rest.map(|line| breaks::Line { start: line.start + next, end: line.end + next, ..line }));
            }
            lines
        }
        None => fit(&items, column.width),
    };
    lines.iter().map(|line| runs(&items, &pieces, line)).collect()
}

/// A part of a word that a line may end after: with a hyphen added, without one, or not at all.
struct Part {
    range: Range<usize>,
    hyphen: Option<bool>,
}

/// The parts of a word: at each change of style, after each dash, and at the places the patterns give.
fn parts(block: &Block, word: Range<usize>, patterns: Option<&Patterns>) -> Vec<Part> {
    let text = &block.text[word.clone()];
    let mut cuts: Vec<(usize, Option<bool>)> = Vec::new();
    let styles = block.spans.iter().map(|(end, _)| *end).filter(|end| word.start < *end && *end < word.end);
    cuts.extend(styles.map(|end| (end, None)));
    if patterns.is_some() {
        let dashes = text.char_indices().filter(|(_, character)| DASHES.contains(character));
        let after_dash =
            dashes.map(|(offset, dash)| word.start + offset + dash.len_utf8()).filter(|end| *end < word.end);
        cuts.extend(after_dash.map(|end| (end, Some(false))));
    }
    cuts.sort_by_key(|(end, _)| *end);
    cuts.dedup_by_key(|(end, _)| *end);
    cuts.push((word.end, None));

    let mut parts = Vec::new();
    let mut start = word.start;
    for (end, hyphen) in cuts {
        let stretch = start;
        for at in patterns.map(|patterns| patterns.breaks(&block.text[stretch..end])).unwrap_or_default() {
            parts.push(Part { range: start..stretch + at, hyphen: Some(true) });
            start = stretch + at;
        }
        parts.push(Part { range: start..end, hyphen });
        start = end;
    }
    parts
}

/// The runs of a line, each box at its place with the line's glue stretched or shrunk.
fn runs(items: &[Item], pieces: &[Option<(Range<usize>, Style)>], line: &breaks::Line) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut x = 0;
    let mut is_joined = false;
    for (item, piece) in items[line.start..line.end].iter().zip(&pieces[line.start..line.end]) {
        match (*item, piece) {
            (Item::Box { width }, Some((text, style))) => {
                match runs.last_mut().filter(|run| is_joined && run.style == *style && run.text.end == text.start) {
                    Some(run) => run.text.end = text.end,
                    None => runs.push(Run { x, text: text.clone(), style: *style, is_hyphenated: false }),
                }
                x += width;
                is_joined = true;
            }
            (Item::Box { width }, None) => x += width,
            (Item::Glue { width, stretch, shrink }, _) => {
                let give = if line.ratio > 0 { stretch } else { shrink };
                x += width + (i64::from(give) * i64::from(line.ratio) / i64::from(WHOLE)) as i32;
                is_joined = false;
            }
            (Item::Penalty { .. }, _) => {}
        }
    }
    if let (Some(Item::Penalty { width, .. }), Some(run)) = (items.get(line.end), runs.last_mut()) {
        run.is_hyphenated = *width > 0;
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::markdown;

    /// Every character 10 wide, strong ones 12.
    struct Fixed;

    impl Metrics for Fixed {
        fn width(&self, text: &str, style: Style) -> i32 {
            text.chars().count() as i32 * if style == Style::Strong { 12 } else { 10 }
        }
    }

    fn lines(text: &str, column: &Column) -> Vec<Vec<(i32, &'static str, bool)>> {
        let block = markdown::parse(text).remove(0);
        let text: &'static str = alloc::boxed::Box::leak(block.text.clone().into_boxed_str());
        let run = |run: Run| (run.x, &text[run.text], run.is_hyphenated);
        set(&block, column, &Fixed).into_iter().map(|line| line.into_iter().map(run).collect()).collect()
    }

    #[test]
    fn ragged_lines_by_first_fit() {
        let column = Column { width: 100, indent: 0, patterns: None, drop: None };
        let set = lines("aaaa bbb cc ddddd", &column);
        let expected = [vec![(0, "aaaa", false), (50, "bbb", false)], vec![(0, "cc", false), (30, "ddddd", false)]];
        assert_eq!(set, expected, "words at their natural places, a word that does not fit on the next line");
    }

    #[test]
    fn justified_lines_fill_the_column() {
        let patterns = Patterns::parse("", "");
        let column = Column { width: 100, indent: 20, patterns: Some(&patterns), drop: None };
        let set = lines("aaa bbb ccccc dddd", &column);
        let first = [(20, "aaa", false), (70, "bbb", false)];
        assert_eq!(set[0], first, "the first line stands in, and its one space takes what is spare");
        assert_eq!(set[1], [(0, "ccccc", false), (60, "dddd", false)], "the last line is set at its natural width");
    }

    #[test]
    fn words_break_at_hyphens_and_dashes() {
        let patterns = Patterns::parse("1c", "");
        let column = Column { width: 70, indent: 0, patterns: Some(&patterns), drop: None };
        let set = lines("aa bbbcdd", &column);
        assert_eq!(
            set,
            [vec![(0, "aa", false), (30, "bbb", true)], vec![(0, "cdd", false)]],
            "a hyphen is set where the pattern breaks"
        );
        let set = lines("aa bbb-cdd", &column);
        assert_eq!(
            set,
            [vec![(0, "aa", false), (30, "bbb-", false)], vec![(0, "cdd", false)]],
            "a dash of the text needs none"
        );
    }

    #[test]
    fn styles_make_runs() {
        let column = Column { width: 1000, indent: 0, patterns: None, drop: None };
        let set = lines("aa **bb**cc dd", &column);
        let expected = [vec![(0, "aa", false), (30, "bb", false), (54, "cc", false), (84, "dd", false)]];
        assert_eq!(set, expected, "a word of two styles is two runs with nothing between them");
    }

    #[test]
    fn lines_beside_a_large_first_letter() {
        let drop = Drop { lines: 1, width: 40, skip: 1 };
        let column = Column { width: 100, indent: 0, patterns: None, drop: Some(drop) };
        let set = lines("Xaaa bb cccc dddd", &column);
        let expected = [vec![(0, "aaa", false), (40, "bb", false)], vec![(0, "cccc", false), (50, "dddd", false)]];
        assert_eq!(
            set, expected,
            "the first line leaves out the letter and is 40 shorter, the next has the whole width"
        );
        assert_eq!(lines("X aa bb", &column)[0][0], (0, "aa", false), "a letter that is a word leaves no space");
    }
}
