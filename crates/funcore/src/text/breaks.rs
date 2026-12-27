use alloc::vec;
use alloc::vec::Vec;

/// A cost at or below this forces a break; one at or above `FORBIDDEN` allows none.
pub const FORCED: i32 = -10_000;
pub const FORBIDDEN: i32 = 10_000;
/// The stretch of the glue that fills a paragraph's last line.
pub const FILL: i32 = 1 << 24;
/// A glue's whole stretch or shrink, as a ratio.
pub const WHOLE: i32 = 1024;

/// Plain TeX's `\linepenalty`, `\tolerance` (as the ratio whose badness it is) and `\doublehyphendemerits`.
const LINE_COST: i64 = 10;
const TOLERANCE: i64 = 1290;
const TWO_HYPHENS: i64 = 10_000;
/// The ratio of a line that no glue can fill.
const WORST: i64 = 100 * WHOLE as i64;

/// A piece of a paragraph, its widths in 64ths of a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// What is set as it is.
    Box { width: i32 },
    /// A space that stretches and shrinks, and vanishes where a line ends.
    Glue { width: i32, stretch: i32, shrink: i32 },
    /// A place a line may end at this cost; its width shows only where one does.
    Penalty { width: i32, cost: i32, is_flagged: bool },
}

/// A line of a broken paragraph: its items, the item it breaks at, and how far its glue stretches (above 0) or shrinks, in 1024ths of the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub ratio: i32,
}

/// The sums of the widths, stretches and shrinks before each item.
struct Sums {
    width: Vec<i64>,
    stretch: Vec<i64>,
    shrink: Vec<i64>,
}

impl Sums {
    fn of(items: &[Item]) -> Self {
        let mut sums = Self { width: vec![0], stretch: vec![0], shrink: vec![0] };
        for (index, item) in items.iter().enumerate() {
            let (width, stretch, shrink) = match *item {
                Item::Box { width } => (width, 0, 0),
                Item::Glue { width, stretch, shrink } => (width, stretch, shrink),
                Item::Penalty { .. } => (0, 0, 0),
            };
            sums.width.push(sums.width[index] + i64::from(width));
            sums.stretch.push(sums.stretch[index] + i64::from(stretch));
            sums.shrink.push(sums.shrink[index] + i64::from(shrink));
        }
        sums
    }

    /// How far the glue of the items from `start` up to a break at `end` stretches or shrinks to fill the width, the worst where that is beyond the tolerance; none where it cannot shrink that far.
    fn ratio(&self, items: &[Item], start: usize, end: usize, width: i32, tolerance: i64) -> Option<i64> {
        let hyphen = match items[end] {
            Item::Penalty { width, .. } => i64::from(width),
            _ => 0,
        };
        let natural = self.width[end] - self.width[start] + hyphen;
        let spare = (i64::from(width) - natural) * i64::from(WHOLE);
        let (stretch, shrink) = (self.stretch[end] - self.stretch[start], self.shrink[end] - self.shrink[start]);
        match spare {
            0 => Some(0),
            // Most lines tried are too loose, which is told without the division that the Kindle's processor lacks.
            spare if spare >= (tolerance + 1) * stretch => Some(WORST),
            spare if spare > 0 => Some(spare / stretch),
            spare if -spare <= shrink * i64::from(WHOLE) => Some(spare / shrink),
            _ => None,
        }
    }
}

fn is_break(items: &[Item], at: usize) -> bool {
    match items[at] {
        Item::Penalty { cost, .. } => cost < FORBIDDEN,
        Item::Glue { .. } => at > 0 && matches!(items[at - 1], Item::Box { .. }),
        Item::Box { .. } => false,
    }
}

/// The first item of the line that follows a break: what does not vanish there.
fn after(items: &[Item], at: usize) -> usize {
    let vanishes = |item: &Item| match item {
        Item::Box { .. } => false,
        Item::Glue { .. } => true,
        Item::Penalty { cost, .. } => *cost > FORCED,
    };
    (at + 1..items.len()).find(|index| !vanishes(&items[*index])).unwrap_or(items.len())
}

/// A break that some way of breaking the paragraph up to it ends with.
struct Node {
    at: usize,
    next: usize,
    ratio: i64,
    is_flagged: bool,
    demerits: i64,
    previous: Option<usize>,
}

/// Breaks a paragraph into lines of the width so that the whole of it is spaced most evenly (Knuth and Plass, 1981); the items end with a forced break.
pub fn total_fit(items: &[Item], width: i32) -> Vec<Line> {
    let sums = Sums::of(items);
    let attempt = |tolerance| fit(items, &sums, width, tolerance);
    attempt(TOLERANCE).or_else(|| attempt(WORST)).unwrap_or_else(|| first_fit(items, width))
}

fn fit(items: &[Item], sums: &Sums, width: i32, tolerance: i64) -> Option<Vec<Line>> {
    let mut nodes = vec![Node { at: 0, next: 0, ratio: 0, is_flagged: false, demerits: 0, previous: None }];
    let mut active = vec![0usize];
    for at in (0..items.len()).filter(|at| is_break(items, *at)) {
        let (cost, is_flagged) = match items[at] {
            Item::Penalty { cost, is_flagged, .. } => (i64::from(cost), is_flagged),
            _ => (0, false),
        };
        let mut best: Option<Node> = None;
        active.retain(|index| {
            let node = &nodes[*index];
            let ratio = sums.ratio(items, node.next, at, width, tolerance);
            if let Some(ratio) = ratio.filter(|ratio| *ratio <= tolerance) {
                // TeX counts every badness above 10000 as that; here each counts whole, so that a paragraph no way breaks well is broken the least badly.
                let badness = 100 * ratio.abs().pow(3) / i64::from(WHOLE).pow(3);
                let line = (LINE_COST + badness + cost.max(0)).pow(2);
                let hyphens = if is_flagged && node.is_flagged { TWO_HYPHENS } else { 0 };
                let demerits = node.demerits.saturating_add(line + hyphens);
                if best.as_ref().is_none_or(|best| demerits < best.demerits) {
                    let next = after(items, at);
                    best = Some(Node { at, next, ratio, is_flagged, demerits, previous: Some(*index) });
                }
            }
            ratio.is_some() && cost > i64::from(FORCED)
        });
        if let Some(node) = best {
            nodes.push(node);
            active.push(nodes.len() - 1);
        }
        if active.is_empty() {
            return None;
        }
    }
    let mut lines = Vec::new();
    let mut node = &nodes[*active.iter().min_by_key(|index| nodes[**index].demerits)?];
    while let Some(previous) = node.previous {
        lines.push(Line { start: nodes[previous].next, end: node.at, ratio: node.ratio as i32 });
        node = &nodes[previous];
    }
    lines.reverse();
    Some(lines)
}

/// Breaks a paragraph into lines of the width, each filled as far as it goes and none stretched; the items end with a forced break.
pub fn first_fit(items: &[Item], width: i32) -> Vec<Line> {
    let sums = Sums::of(items);
    let fits = |start: usize, end: usize| sums.width[end] - sums.width[start] <= i64::from(width);
    let mut lines = Vec::new();
    let (mut start, mut last) = (0, None);
    for at in (0..items.len()).filter(|at| is_break(items, *at)) {
        let is_forced = matches!(items[at], Item::Penalty { cost, .. } if cost <= FORCED);
        if !fits(start, at)
            && let Some(end) = last.take()
        {
            lines.push(Line { start, end, ratio: 0 });
            start = after(items, end);
        }
        last = Some(at);
        if is_forced {
            // A word wider than the line has ended its own already.
            if start < at {
                lines.push(Line { start, end: at, ratio: 0 });
            }
            start = after(items, at);
            last = None;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: Item = Item::Glue { width: 10, stretch: 10, shrink: 5 };
    const END: [Item; 2] = [
        Item::Glue { width: 0, stretch: FILL, shrink: 0 },
        Item::Penalty { width: 0, cost: FORCED, is_flagged: false },
    ];

    /// A paragraph of words of these widths with spaces between them.
    fn words(widths: &[i32]) -> Vec<Item> {
        let mut items = Vec::new();
        for (index, width) in widths.iter().enumerate() {
            if index > 0 {
                items.push(SPACE);
            }
            items.push(Item::Box { width: *width });
        }
        items.extend(END);
        items
    }

    /// The widths of the boxes of each line.
    fn boxes(items: &[Item], lines: &[Line]) -> Vec<Vec<i32>> {
        let width = |item: &Item| match item {
            Item::Box { width } => Some(*width),
            _ => None,
        };
        lines.iter().map(|line| items[line.start..line.end].iter().filter_map(width).collect()).collect()
    }

    #[test]
    fn first_fit_fills_each_line() {
        let items = words(&[30, 30, 30, 50, 20, 20]);
        let lines = first_fit(&items, 100);
        assert_eq!(
            boxes(&items, &lines),
            [vec![30, 30], vec![30, 50], vec![20, 20]],
            "a word that does not fit begins the next line"
        );
        assert!(lines.iter().all(|line| line.ratio == 0), "nothing is stretched");
    }

    #[test]
    fn total_fit_evens_the_lines() {
        let items = words(&[30, 25, 25, 60, 60]);
        let greedy = first_fit(&items, 100);
        assert_eq!(
            boxes(&items, &greedy),
            [vec![30, 25, 25], vec![60], vec![60]],
            "greedy strands a word on the second line"
        );
        let lines = total_fit(&items, 100);
        assert_eq!(
            boxes(&items, &lines),
            [vec![30, 25], vec![25, 60], vec![60]],
            "a looser first line saves the second"
        );
        assert_eq!(lines[0].ratio, 35 * WHOLE / 10, "the first line's one space stretches by the 35 that are spare");
        assert_eq!(lines[1].ratio, 5 * WHOLE / 10, "the second line's by 5");
        assert_eq!(lines[2].ratio, 0, "the last line is filled by its own glue");
    }

    #[test]
    fn hyphen_taken_where_it_helps() {
        let hyphen = Item::Penalty { width: 5, cost: 50, is_flagged: true };
        let mut items = vec![Item::Box { width: 60 }, SPACE, Item::Box { width: 25 }, hyphen, Item::Box { width: 45 }];
        items.extend(END);
        let lines = total_fit(&items, 100);
        assert_eq!(boxes(&items, &lines), [vec![60, 25], vec![45]], "the word breaks at its hyphen");
        assert_eq!(lines[0].ratio, 0, "60 + 10 + 25 + 5 for the hyphen fill the line");
        assert_eq!(items[lines[0].end], hyphen, "the line ends at the penalty");
    }

    #[test]
    fn least_loose_of_very_loose_lines() {
        let items = words(&[20, 20, 20, 10, 20, 95, 95]);
        let lines = total_fit(&items, 100);
        assert_eq!(
            boxes(&items, &lines),
            [vec![20, 20], vec![20, 10, 20], vec![95], vec![95]],
            "one space stretched five times is better than one stretched six times"
        );
        assert_eq!((lines[0].ratio, lines[1].ratio), (5 * WHOLE, 3 * WHOLE / 2));
    }

    #[test]
    fn word_wider_than_the_line() {
        let items = words(&[30, 150, 30]);
        let lines = total_fit(&items, 100);
        assert_eq!(boxes(&items, &lines), [vec![30], vec![150], vec![30]], "it stands alone and overhangs");
        let items = words(&[30, 150]);
        assert_eq!(boxes(&items, &total_fit(&items, 100)), [vec![30], vec![150]], "and no line follows the last one");
        assert_eq!(first_fit(&words(&[]), 100).len(), 1, "though a paragraph without words is a line");
    }
}
