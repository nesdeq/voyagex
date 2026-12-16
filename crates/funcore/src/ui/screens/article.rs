use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use crate::domain::library::Position;
use crate::format::markdown::{self, Block, Kind, Style};
use crate::gfx::Rect;
use crate::gfx::dither::dither;
use crate::gfx::font::PIXEL;
use crate::gfx::picture::Picture;
use crate::gfx::scale::scale;
use crate::text::hyphen::Patterns;
use crate::text::pages::{self, Row};
use crate::text::set::{self, Column, Drop, Metrics, Run};
use crate::ui::elements::{Canvas, Foot, Frame, Framed};
use crate::ui::look::Type;

const PAD: i32 = 16;
const BULLET: &str = "\u{2022}";
/// The lines an article's first letter stands high where the look sets one large.
const CAPITAL_LINES: usize = 2;
/// A first paragraph shorter than this many bytes is not sure to have the lines its large letter stands beside.
const CAPITAL_LEAST: usize = 300;
/// A cap's height is about this many tenths of the em in the text faces.
const CAP_TENTHS: i32 = 7;

/// What stands over a text: in the top band of its first page and of the others, and on the first its headline and the facts of its byline, of which an empty one is left out.
pub struct Head<'a> {
    pub bands: [&'a str; 2],
    pub title: &'a str,
    pub facts: Vec<String>,
}

/// How the lines that keep their form are set: in the largest face that the widest of them fits the screen in, and from which pixel on.
struct Fixed {
    kind: Type,
    left: i32,
    columns: usize,
}

/// A line of the article, set.
struct Line {
    runs: Vec<Run>,
    /// How far it stands in from the column's left edge.
    inset: i32,
}

/// An article or a brief set in a look: its lines in pages.
pub struct Layout {
    blocks: Vec<Block>,
    fixed: Fixed,
    lines: Vec<Line>,
    rows: Vec<Row>,
    pages: Vec<Range<usize>>,
    /// The lead picture as the first page shows it: at the column's width, in the panel's grays.
    lead: Option<Picture>,
    head: Vec<String>,
    byline: Vec<String>,
    /// What the top band says on the first page, and on the others.
    bands: [String; 2],
    /// The first letter where it is set large, with the block it begins.
    capital: Option<(usize, String)>,
}

/// Where a painted page can be tapped, and whether it shows a picture.
#[derive(Default)]
pub struct Painted {
    /// Above this lies the top band.
    pub top: i32,
    pub foot: [Rect; 2],
    pub has_picture: bool,
}

struct Faces<'a, 'b>(&'a Canvas<'b>);

impl Metrics for Faces<'_, '_> {
    fn width(&self, text: &str, style: Style) -> i32 {
        self.0.measure(self.0.look.of(style), text)
    }
}

impl Fixed {
    /// For the blocks of a text between these margins, on a screen of this width; text in fixed lines is no larger than the other.
    fn of(canvas: &Canvas, blocks: &[Block], framed: &Framed) -> Self {
        let lines = blocks.iter().filter(|block| block.kind == Kind::Fixed).flat_map(|block| block.text.split('\n'));
        let widest = lines.map(|line| line.chars().count()).max().unwrap_or(0);
        let [least, ..] = canvas.look.fixed;
        let columns = |kind: Type| (framed.wide.width * PIXEL / canvas.measure(kind, "0").max(1)) as usize;
        let fits = |kind: &Type| kind.em <= canvas.look.regular.em && widest <= columns(*kind);
        let kind = canvas.look.fixed.into_iter().rev().find(fits).unwrap_or(least);
        let columns = columns(kind);
        let width = canvas.measure(kind, "0") * widest.min(columns) as i32 / PIXEL;
        // They begin at the margin, or as far left of it as the widest needs.
        Self { kind, left: framed.content.left.min(framed.wide.right() - width), columns }
    }

    /// The lines of a block, each as the bytes of its text; one that is wider than the screen goes on in the next.
    fn lines(&self, text: &str) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in text.split('\n') {
            let mut from = start;
            for (cut, _) in line.char_indices().step_by(self.columns.max(1)).skip(1) {
                lines.push(from..start + cut);
                from = start + cut;
            }
            lines.push(from..start + line.len());
            start += line.len() + 1;
        }
        lines
    }
}

impl Layout {
    /// Sets a body of Markdown in the canvas's look under its head, hyphenated by the patterns where the look justifies, and under its lead picture where it has one.
    pub fn new(
        canvas: &mut Canvas,
        head: &Head,
        body: &str,
        patterns: Option<&Patterns>,
        lead: Option<&Picture>,
    ) -> Self {
        let look = canvas.look;
        let framed = canvas.frame(&Frame::default());
        let content = framed.content;
        let em = i32::from(look.regular.em);
        let mut blocks = markdown::parse(body);
        let fixed = Fixed::of(canvas, &blocks, &framed);
        let (mut lines, mut rows, mut capital) = (Vec::new(), Vec::new(), None);
        for index in 0..blocks.len() {
            let kind = blocks[index].kind;
            if kind == Kind::Heading {
                blocks[index].spans = vec![(blocks[index].text.len(), Style::Strong)];
            }
            let block = &blocks[index];
            let is_opening = index == 0 || matches!(blocks[index - 1].kind, Kind::Heading | Kind::Fixed);
            let is_after_text = index == 0 || matches!(blocks[index - 1].kind, Kind::Heading | Kind::Paragraph);
            let after = if is_after_text { look.gap } else { look.gap.max(look.leading / 2) };
            let (inset, indent, gap) = match kind {
                Kind::Paragraph if is_opening => (0, 0, after),
                Kind::Paragraph => (0, look.indent, after),
                Kind::Heading => (0, 0, look.leading),
                Kind::Quote => (em * 3 / 2, 0, look.leading / 2),
                Kind::Item => (em, 0, look.leading / 4),
                Kind::Fixed => (0, 0, look.leading / 2),
            };
            let first = block
                .text
                .chars()
                .next()
                .filter(|_| index == 0 && kind == Kind::Paragraph && block.text.len() >= CAPITAL_LEAST);
            let drop = look.capital.zip(first).map(|(kind, letter)| {
                let letter = String::from(letter);
                let width = (canvas.width(kind, &letter) + PAD / 2) * PIXEL;
                capital = Some((index, letter.clone()));
                Drop { lines: CAPITAL_LINES, width, skip: letter.len() }
            });
            let column = Column {
                width: (content.width - if kind == Kind::Quote { 2 * inset } else { inset }) * PIXEL,
                indent: indent * PIXEL,
                patterns: patterns.filter(|_| look.is_justified && kind != Kind::Heading),
                drop,
            };
            let whole = |text| Vec::from([Run { x: 0, text, style: Style::Regular, is_hyphenated: false }]);
            let (set, height): (Vec<Vec<Run>>, i32) = match kind {
                Kind::Fixed => (fixed.lines(&block.text).into_iter().map(whole).collect(), canvas.line(fixed.kind)),
                _ => (set::set(block, &column, &Faces(canvas)), look.leading),
            };
            let count = set.len();
            for (line, runs) in set.into_iter().enumerate() {
                let beside = column.drop.as_ref().filter(|drop| line < drop.lines).map_or(0, |drop| drop.width / PIXEL);
                lines.push(Line { runs, inset: inset + beside });
                let gap = if line == 0 { gap } else { 0 };
                rows.push(Row {
                    block: index,
                    line,
                    lines: count,
                    is_kept: kind == Kind::Heading || column.drop.as_ref().is_some_and(|drop| line + 1 < drop.lines),
                    height,
                    gap,
                });
            }
        }
        let mut layout = Self {
            blocks,
            fixed,
            lines,
            rows,
            pages: Vec::new(),
            lead: None,
            head: canvas.wrapped(look.headline, head.title, content.width, usize::MAX),
            byline: canvas.facts(&head.facts, content.width),
            bands: head.bands.map(String::from),
            capital,
        };
        // The picture takes the column's width, or as much of it as leaves the headline its place on the page.
        let room = content.height - layout.head_height(canvas) - look.leading;
        layout.lead = lead.filter(|lead| lead.width() > 0 && lead.height() > 0 && room > 0).map(|lead| {
            let (wide, high) = (lead.width() as i32, lead.height() as i32);
            let (width, height) = match high * content.width / wide {
                height if height > room => ((wide * room / high).max(1), room),
                height => (content.width, height.max(1)),
            };
            let mut shown = scale(lead, width as usize, height as usize);
            dither(&mut shown);
            shown
        });
        let first = content.height - layout.head_height(canvas);
        layout.pages = pages::paginate(&layout.rows, first, content.height);
        if layout.pages.is_empty() {
            layout.pages.push(0..0);
        }
        layout
    }

    /// The height of the picture, the headline and the byline over the first page's text.
    fn head_height(&self, canvas: &Canvas) -> i32 {
        let look = canvas.look;
        let lead = self.lead.as_ref().map_or(0, |lead| lead.height() as i32 + look.leading);
        let byline = self.byline.len().max(1) as i32 * canvas.line(look.label);
        lead + self.head.len() as i32 * canvas.line(look.headline) + PAD + byline + look.leading
    }

    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    /// How far the text is read once a page is, in hundredths.
    pub fn far(&self, page: usize) -> u8 {
        ((page + 1) * 100 / self.pages.len()).min(100) as u8
    }

    /// The page that holds a position; the first of two that begin alike, as a first page without text and the one after it do.
    pub fn page_of(&self, position: Position) -> usize {
        let starts: Vec<Position> = self.pages.iter().map(|page| self.position_at(page.start)).collect();
        let last = starts.iter().take_while(|start| **start <= position).count().saturating_sub(1);
        starts.iter().position(|start| *start == starts[last]).unwrap_or(last)
    }

    /// Where a page begins.
    pub fn position_of(&self, page: usize) -> Position {
        self.position_at(self.pages[page.min(self.pages.len() - 1)].start)
    }

    fn position_at(&self, row: usize) -> Position {
        match (self.rows.get(row), self.lines.get(row)) {
            (Some(row), Some(line)) => {
                Position { block: row.block, byte: line.runs.first().map_or(0, |run| run.text.start) }
            }
            _ => Position::default(),
        }
    }

    /// Paints a page, with the word for what can be done at the right of its foot.
    pub fn paint(&self, canvas: &mut Canvas, page: usize, action: &str) -> Painted {
        let look = canvas.look;
        let page = page.min(self.pages.len() - 1);
        let turn = format!("{} / {}", page + 1, self.pages.len());
        let framed = canvas.frame(&Frame {
            title: &self.bands[page.min(1)],
            note: "",
            foot: Foot::Back { turn: &turn, action },
            progress: Some(self.far(page)),
        });
        let content = framed.content;
        let mut y = content.top;
        if page == 0 {
            if let Some(lead) = &self.lead {
                canvas.picture.draw(content.left + (content.width - lead.width() as i32) / 2, y, lead);
                y += lead.height() as i32 + look.leading;
            }
            for line in &self.head {
                canvas.text(look.headline, content.left, y + canvas.ascent(look.headline), line);
                y += canvas.line(look.headline);
            }
            y += PAD;
            for line in &self.byline {
                canvas.text(look.label, content.left, y + canvas.ascent(look.label), line);
                y += canvas.line(look.label);
            }
            y = content.top + self.head_height(canvas);
        }
        for (place, at) in self.pages[page].clone().enumerate() {
            let (row, line) = (&self.rows[at], &self.lines[at]);
            if place > 0 {
                y += row.gap;
            }
            let (block, left) = (&self.blocks[row.block], content.left + line.inset);
            let kind = if block.kind == Kind::Fixed { self.fixed.kind } else { look.regular };
            let baseline = y + (row.height + i32::from(kind.em) * CAP_TENTHS / 10) / 2;
            for run in line.runs.iter().filter(|_| block.kind == Kind::Fixed) {
                canvas.text(kind, self.fixed.left, baseline, &block.text[run.text.clone()]);
            }
            for run in line.runs.iter().filter(|_| block.kind != Kind::Fixed) {
                canvas.run(run.style, left * PIXEL + run.x, baseline, &block.text[run.text.clone()], run.is_hyphenated);
            }
            if block.kind == Kind::Item && row.line == 0 {
                canvas.text(look.regular, content.left, baseline, BULLET);
            }
            if let (Some(kind), Some((_, letter))) =
                (look.capital, self.capital.as_ref().filter(|(at, _)| *at == row.block))
                && row.line + 1 == CAPITAL_LINES
            {
                canvas.text(kind, content.left, baseline, letter);
            }
            y += row.height;
        }
        Painted { top: content.top, foot: framed.foot, has_picture: page == 0 && self.lead.is_some() }
    }
}
