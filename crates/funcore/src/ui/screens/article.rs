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
use crate::ui::elements::{Canvas, Frame, TARGET};
use crate::ui::look::Chrome;

const NAME: &str = "Voyagex";
const PAD: i32 = 16;
const DOT: char = '\u{B7}';
const BULLET: &str = "\u{2022}";
/// The lines an article's first letter stands high where the look sets one large.
const CAPITAL_LINES: usize = 2;
/// A first paragraph shorter than this many bytes is not sure to have the lines its large letter stands beside.
const CAPITAL_LEAST: usize = 300;
/// A cap's height is about this many tenths of the em in the text faces.
const CAP_TENTHS: i32 = 7;
const BUTTON_WIDTH: i32 = 3 * TARGET;

/// What a tap on the bar over a page asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Back,
    Brief,
    Size,
}

/// What stands over a text's first page: its headline, and the facts of its byline, of which an empty one is left out.
pub struct Head<'a> {
    pub title: &'a str,
    pub source: &'a str,
    pub facts: [&'a str; 3],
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
    lines: Vec<Line>,
    rows: Vec<Row>,
    pages: Vec<Range<usize>>,
    /// The lead picture as the first page shows it: at the column's width, in the panel's grays.
    lead: Option<Picture>,
    head: Vec<String>,
    byline: String,
    title: String,
    source: String,
    /// The first letter where it is set large, with the block it begins.
    capital: Option<(usize, String)>,
}

/// Where a painted page can be tapped, and whether it shows a picture.
#[derive(Default)]
pub struct Painted {
    /// Above this the tap asks for the bar.
    pub top: i32,
    pub close: Option<Rect>,
    pub buttons: Vec<(Rect, Button)>,
    pub has_picture: bool,
}

struct Faces<'a, 'b>(&'a Canvas<'b>);

impl Metrics for Faces<'_, '_> {
    fn width(&self, text: &str, style: Style) -> i32 {
        self.0.measure(self.0.look.of(style), text)
    }
}

fn frame<'a>(canvas: &Canvas, layout_title: &'a str, source: &'a str, foot: &'a str) -> Frame<'a> {
    let title = if canvas.look.chrome == Chrome::Windows { layout_title } else { NAME };
    Frame { title, note: source, foot: ["", foot, ""], is_closable: true }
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
        let content = canvas.frame(&frame(canvas, head.title, head.source, "")).content;
        let em = i32::from(look.regular.em);
        let mut blocks = markdown::parse(body);
        let (mut lines, mut rows, mut capital) = (Vec::new(), Vec::new(), None);
        for index in 0..blocks.len() {
            let kind = blocks[index].kind;
            if kind == Kind::Heading {
                blocks[index].spans = vec![(blocks[index].text.len(), Style::Strong)];
            }
            let block = &blocks[index];
            let is_opening = index == 0 || blocks[index - 1].kind == Kind::Heading;
            let (inset, indent, gap) = match kind {
                Kind::Paragraph if is_opening => (0, 0, look.gap),
                Kind::Paragraph => (0, look.indent, look.gap),
                Kind::Heading => (0, 0, look.leading),
                Kind::Quote => (em * 3 / 2, 0, look.leading / 2),
                Kind::Item => (em, 0, look.leading / 4),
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
            let set = set::set(block, &column, &Faces(canvas));
            let count = set.len();
            for (line, runs) in set.into_iter().enumerate() {
                let beside = column.drop.as_ref().filter(|drop| line < drop.lines).map_or(0, |drop| drop.width / PIXEL);
                lines.push(Line { runs, inset: inset + beside });
                let gap = if line == 0 { gap } else { 0 };
                rows.push(Row {
                    block: index,
                    line,
                    lines: count,
                    is_heading: kind == Kind::Heading,
                    height: look.leading,
                    gap,
                });
            }
        }
        let facts: Vec<&str> = head.facts.into_iter().filter(|fact| !fact.is_empty()).collect();
        let mut layout = Self {
            blocks,
            lines,
            rows,
            pages: Vec::new(),
            lead: None,
            head: canvas.wrapped(look.headline, head.title, content.width, usize::MAX),
            byline: canvas.label(&facts.join(&format!(" {DOT} "))),
            title: head.title.into(),
            source: head.source.into(),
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
        lead + self.head.len() as i32 * canvas.line(look.headline) + canvas.line(look.label) + look.leading
    }

    pub fn pages(&self) -> usize {
        self.pages.len()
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

    /// Paints a page, with a bar of these buttons over its top where there are any.
    pub fn paint(&self, canvas: &mut Canvas, page: usize, bar: &[(Button, &str)]) -> Painted {
        let look = canvas.look;
        let page = page.min(self.pages.len() - 1);
        let turn = format!("{} / {}", page + 1, self.pages.len());
        let framed = canvas.frame(&frame(canvas, &self.title, &self.source, &turn));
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
            canvas.text(look.label, content.left, y + canvas.ascent(look.label), &self.byline);
            y = content.top + self.head_height(canvas);
        }
        let em = i32::from(look.regular.em);
        for (place, at) in self.pages[page].clone().enumerate() {
            let (row, line) = (&self.rows[at], &self.lines[at]);
            if place > 0 {
                y += row.gap;
            }
            let baseline = y + (look.leading + em * CAP_TENTHS / 10) / 2;
            let (block, left) = (&self.blocks[row.block], content.left + line.inset);
            for run in &line.runs {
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
        let mut buttons = Vec::new();
        if !bar.is_empty() {
            let width = canvas.area().width;
            canvas.fill(&Rect { left: 0, top: 0, width, height: content.top }, look.ground);
            let count = bar.len() as i32;
            let each = ((width - 2 * look.margin - (count - 1) * PAD) / count).min(BUTTON_WIDTH);
            for (place, (button, word)) in bar.iter().enumerate() {
                let area = Rect {
                    left: look.margin + place as i32 * (each + PAD),
                    top: (content.top - TARGET) / 2,
                    width: each,
                    height: TARGET,
                };
                canvas.button(&area, word);
                buttons.push((area, *button));
            }
        }
        Painted { top: content.top, close: framed.close, buttons, has_picture: page == 0 && self.lead.is_some() }
    }
}
