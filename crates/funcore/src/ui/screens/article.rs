use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::codec::{self, SIDE_MOST, png};
use crate::domain::library::Position;
use crate::format::markdown::{self, Block, Kind, Style};
use crate::gfx::dither::dither;
use crate::gfx::font::PIXEL;
use crate::gfx::picture::Picture;
use crate::gfx::scale::scale;
use crate::gfx::{WHITE, drawing};
use crate::text::hyphen::Patterns;
use crate::text::pages::{self, Row};
use crate::text::set::{self, Column, Drop, Metrics, Run};
use crate::ui::elements::{Canvas, Foot, Frame, Framed, PAD, Taps};
use crate::ui::look::Type;

const BULLET: &str = "\u{2022}";
/// The lines an article's first letter stands high where the look sets one large.
const CAPITAL_LINES: usize = 2;
/// A first paragraph shorter than this many bytes is not sure to have the lines its large letter stands beside.
const CAPITAL_LEAST: usize = 300;
/// A cap's height is about this many tenths of the em in the text faces.
const CAP_TENTHS: i32 = 7;

/// The files of an article's pictures, each with its name.
pub type Pictures = [(String, Vec<u8>)];

/// What stands over a text: in the header of its first page and of the others, and on the first its headline and the facts of its byline, of which an empty one is left out.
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

/// A picture within the article: the block that names the first of those beside it, its place among the files, how far it stands in from the column's left edge, and its size on the page.
struct Figure {
    block: usize,
    file: usize,
    inset: i32,
    width: i32,
    height: i32,
    /// What the page shows of it, from the first time on that it does.
    shown: Option<Picture>,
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
    /// From one baseline of the text to the next, in 64ths of a pixel, as the heights of the rows are.
    leading: i32,
    /// The lead picture as the first page shows it: at the column's width, in the panel's grays.
    lead: Option<Picture>,
    figures: Vec<Figure>,
    head: Vec<String>,
    byline: Vec<String>,
    /// What the header says on the first page, and on the others.
    bands: [String; 2],
    /// The first letter where it is set large, with the block it begins.
    capital: Option<(usize, String)>,
}

/// Where a painted page can be tapped, and whether it shows a picture.
#[derive(Default)]
pub struct Painted {
    pub taps: Taps,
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

/// The picture at a size, in the panel's grays.
fn shown(picture: &Picture, width: i32, height: i32) -> Picture {
    let mut shown = scale(picture, width as usize, height as usize);
    dither(&mut shown);
    shown
}

/// The text of a file that is a drawing.
fn drawing_of(file: &[u8]) -> Option<&str> {
    core::str::from_utf8(file).ok().filter(|text| text.starts_with("<svg"))
}

impl Figure {
    /// The picture a block names, as wide as that says but no wider than this, and no higher than this; none where its file is not there.
    fn of(block: &Block, pictures: &Pictures, em: i32, [widest, highest]: [i32; 2]) -> Option<Self> {
        let Kind::Picture(tenths) = block.kind else { return None };
        let file = pictures.iter().position(|(known, _)| *known == block.text)?;
        let bytes = &pictures[file].1;
        let (wide, high) = match drawing_of(bytes) {
            Some(text) => drawing::size(text)?,
            None => png::size(bytes).map(|(wide, high)| (wide as f32, high as f32))?,
        };
        let width = if tenths == 0 { widest } else { widest.min(i32::from(tenths) * em / 10) };
        let width = (width as f32).min(highest as f32 * wide / high) as i32;
        let height = ((high * width as f32 / wide) as i32).clamp(1, highest);
        (width > 0).then_some(Self { block: 0, file, inset: 0, width, height, shown: None })
    }

    /// The picture as the page shows it, the words of a drawing set in the text's face.
    fn made(&self, canvas: &Canvas, pictures: &Pictures) -> Option<Picture> {
        let (_, bytes) = pictures.get(self.file)?;
        let picture = match drawing_of(bytes) {
            Some(text) => drawing::paint(text, (self.width as usize, self.height as usize), &|words, ems, lines| {
                set_words(canvas, words, ems, lines)
            })?,
            None => png::decode(bytes).ok().map(|(wide, high, pixels)| Picture::of(wide, high, pixels))?,
        };
        Some(shown(&picture, self.width, self.height))
    }

    /// As many of the pictures that follow each other as this width takes side by side, the first of them named by the block at this place; and where the next line begins.
    fn beside(
        blocks: &[Block],
        first: usize,
        pictures: &Pictures,
        (em, column): (i32, i32),
        size: [i32; 2],
    ) -> (Vec<Self>, usize) {
        let mut line: Vec<Self> = Vec::new();
        let (mut next, mut width) = (first, 0);
        while let Some(block) = blocks.get(next).filter(|block| matches!(block.kind, Kind::Picture(_))) {
            if let Some(figure) = Self::of(block, pictures, em, size) {
                if !line.is_empty() && width + PAD + figure.width > size[0] {
                    break;
                }
                let inset = if line.is_empty() { 0 } else { width + PAD };
                width = inset + figure.width;
                line.push(Self { block: first, inset, ..figure });
            }
            next += 1;
        }
        line.iter_mut().for_each(|figure| figure.inset += (column - width) / 2);
        (line, next)
    }
}

/// Lines of Markdown in the text's face, each in the middle of a picture of their own, with the pixels of their em; none where they are too many for a picture.
fn set_words(canvas: &Canvas, words: &str, ems: f32, most: usize) -> Option<(Picture, f32)> {
    if words.len() > SIDE_MOST {
        return None;
    }
    let (look, kind, metrics) = (canvas.look, canvas.look.regular, Faces(canvas));
    let em = i32::from(kind.em);
    let blocks: Vec<Block> = words.lines().flat_map(markdown::parse).collect();
    let width = ((ems * em as f32) as i32).clamp(0, SIDE_MOST as i32);
    let set_at = |wider: i32| -> Vec<(&Block, Vec<Run>)> {
        let column = Column { width: (width + wider * em) * PIXEL, indent: 0, patterns: None, drop: None };
        let set = |block| set::set(block, &column, &metrics).into_iter().map(move |runs| (block, runs));
        blocks.iter().flat_map(set).collect()
    };
    // The fewest ems wider at which the lines are few enough: doubled up to lines that are not broken at all, then halved.
    let most = most.max(blocks.len());
    let (mut narrow, mut wide, mut lines) = (-1, 0, set_at(0));
    while lines.len() > most && wide <= words.len() as i32 {
        (narrow, wide) = (wide, 2 * wide + 1);
        lines = set_at(wide);
    }
    while wide - narrow > 1 {
        let middle = i32::midpoint(narrow, wide);
        let tried = set_at(middle);
        if tried.len() > most {
            narrow = middle;
        } else {
            (wide, lines) = (middle, tried);
        }
    }
    let end = |(block, runs): &(&Block, Vec<Run>)| {
        runs.last().map_or(0, |run| run.x + metrics.width(&block.text[run.text.clone()], run.style))
    };
    let widest = lines.iter().map(end).max()? / PIXEL + 1;
    let (leading, height) = (canvas.line(kind), (lines.len() as i32 + 1) * canvas.line(kind));
    codec::pixels(widest as usize, height as usize)?;
    let mut picture = Picture::new(widest as usize, height as usize, WHITE);
    let mut page = Canvas { picture: &mut picture, fonts: canvas.fonts, look };
    for (place, line) in lines.iter().enumerate() {
        let (block, runs) = line;
        let (left, baseline) = ((widest * PIXEL - end(line)) / 2, (place as i32 + 1) * leading);
        for run in runs {
            page.run(run.style, left + run.x, baseline, &block.text[run.text.clone()], run.is_hyphenated);
        }
    }
    Some((picture, em as f32))
}

impl Layout {
    /// Sets a body of Markdown in the canvas's look under its head, hyphenated by the patterns where the look justifies, and under its lead picture where it has one, with the pictures it names.
    pub fn new(
        canvas: &mut Canvas,
        head: &Head,
        body: &str,
        patterns: Option<&Patterns>,
        lead: Option<&Picture>,
        pictures: &Pictures,
    ) -> Self {
        let look = canvas.look;
        let framed = canvas.frame(&Frame::default());
        let content = framed.content;
        let em = i32::from(look.regular.em);
        // A whole number of lines fills a page from its top to its foot: as many as the look's leading gives room for, to the nearest.
        let count = ((content.height + look.leading / 2) / look.leading).max(1);
        let leading = content.height * PIXEL / count;
        let (tall, between) = (count * leading, look.gap * leading);
        let mut blocks = markdown::parse(body);
        let fixed = Fixed::of(canvas, &blocks, &framed);
        let (mut lines, mut rows, mut capital) = (Vec::new(), Vec::new(), None);
        // The pictures, and the block up to which they are placed.
        let (mut figures, mut placed) = (Vec::new(), 0);
        // How far a quote stands in on both sides.
        let quoted = em * 3 / 2;
        for index in 0..blocks.len() {
            let kind = blocks[index].kind;
            if matches!(kind, Kind::Picture(_)) && index < placed {
                continue;
            }
            if kind == Kind::Heading {
                let spans = blocks[index].spans.iter_mut();
                let level = spans.filter(|(_, style)| !matches!(style, Style::Raised | Style::Lowered));
                level.for_each(|(_, style)| *style = Style::Strong);
            }
            let block = &blocks[index];
            let is_opening =
                index == 0 || matches!(blocks[index - 1].kind, Kind::Heading | Kind::Fixed | Kind::Picture(_));
            let is_after_text = index == 0 || matches!(blocks[index - 1].kind, Kind::Heading | Kind::Paragraph);
            let after = if is_after_text { between } else { between.max(leading / 2) };
            let (inset, indent, gap) = match kind {
                Kind::Paragraph if is_opening => (0, 0, after),
                Kind::Paragraph => (0, look.indent, after),
                Kind::Heading => (0, 0, leading),
                Kind::Quote => (quoted, 0, leading / 2),
                // An item follows the one before it closely; over the first a line is free, as over a quote.
                Kind::Item if index > 0 && blocks[index - 1].kind == Kind::Item => (em, 0, 0),
                Kind::Item => (em, 0, leading / 2),
                Kind::Fixed => (0, 0, leading / 2),
                // Further lines of the same pictures stand as close as those beside each other.
                Kind::Picture(_) => (0, 0, if index > 0 && index == placed { PAD * PIXEL } else { leading }),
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
                Kind::Fixed => {
                    (fixed.lines(&block.text).into_iter().map(whole).collect(), canvas.line(fixed.kind) * PIXEL)
                }
                Kind::Picture(_) => {
                    let after = blocks[index..].iter().position(|next| !matches!(next.kind, Kind::Picture(_)));
                    let after = after.and_then(|after| blocks.get(index + after));
                    // What is said of a picture stands under it as a quote and keeps its place on the page.
                    let caption = after.filter(|next| next.kind == Kind::Quote).map_or(0, |next| {
                        let width = (content.width - 2 * quoted) * PIXEL;
                        let column = Column { width, indent: 0, patterns: column.patterns, drop: None };
                        set::set(next, &column, &Faces(canvas)).len() as i32 * leading + leading / 2
                    });
                    let most = (if caption < tall { tall - caption } else { tall }) / PIXEL;
                    // A picture wider than the column takes what the chrome leaves beside it.
                    let size = [framed.wide.width, most];
                    let (line, next) = Figure::beside(&blocks, index, pictures, (em, content.width), size);
                    let height = line.iter().map(|figure| figure.height).max();
                    figures.extend(line);
                    placed = next;
                    (height.iter().map(|_| Vec::new()).collect(), height.unwrap_or(0) * PIXEL)
                }
                _ => (set::set(block, &column, &Faces(canvas)), leading),
            };
            for (line, runs) in set.into_iter().enumerate() {
                let beside = column.drop.as_ref().filter(|drop| line < drop.lines).map_or(0, |drop| drop.width / PIXEL);
                lines.push(Line { runs, inset: inset + beside });
                let gap = if line == 0 { gap } else { 0 };
                rows.push(Row {
                    block: index,
                    line,
                    is_kept: matches!(kind, Kind::Heading | Kind::Picture(_))
                        || column.drop.as_ref().is_some_and(|drop| line + 1 < drop.lines),
                    height,
                    gap,
                    // A line of text begins on one of the page's lines, so half a line over it leaves a whole one free.
                    grid: if matches!(kind, Kind::Fixed | Kind::Picture(_)) { 1 } else { leading },
                });
            }
        }
        let mut layout = Self {
            blocks,
            fixed,
            lines,
            rows,
            pages: Vec::new(),
            leading,
            lead: None,
            figures,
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
            shown(lead, width, height)
        });
        layout.pages = pages::paginate(&layout.rows, tall - layout.under_head(canvas), tall);
        if layout.pages.is_empty() {
            layout.pages.push(0..0);
        }
        layout
    }

    /// How far under the page's top the first page's text begins, in 64ths of a pixel: under the head, where a line of a full page begins.
    fn under_head(&self, canvas: &Canvas) -> i32 {
        (self.head_height(canvas) * PIXEL + self.leading - 1) / self.leading * self.leading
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

    /// Paints a page with the pictures it names, and the words for what can be done at the right of its foot.
    pub fn paint(&mut self, canvas: &mut Canvas, page: usize, actions: [&str; 2], pictures: &Pictures) -> Painted {
        let look = canvas.look;
        let page = page.min(self.pages.len() - 1);
        let frame = Frame { title: &self.bands[page.min(1)], foot: Foot::Back { actions }, ..Frame::default() };
        let framed = canvas.frame(&frame);
        canvas.number(&framed, page, self.pages.len());
        let content = framed.content;
        let mut y = content.top * PIXEL;
        if page == 0 {
            let mut top = content.top;
            if let Some(lead) = &self.lead {
                canvas.picture.draw(content.left + (content.width - lead.width() as i32) / 2, top, lead);
                top += lead.height() as i32 + look.leading;
            }
            canvas.head(content.left, top, &self.head, &self.byline);
            y += self.under_head(canvas);
        }
        let first = y;
        let mut has_picture = page == 0 && self.lead.is_some();
        for (place, at) in self.pages[page].clone().enumerate() {
            let (row, line) = (&self.rows[at], &self.lines[at]);
            y = first + row.top(y - first, place == 0);
            if matches!(self.blocks[row.block].kind, Kind::Picture(_)) {
                for figure in self.figures.iter_mut().filter(|figure| figure.block == row.block) {
                    if figure.shown.is_none() {
                        figure.shown = figure.made(canvas, pictures);
                    }
                    if let Some(picture) = &figure.shown {
                        canvas.picture.draw(content.left + figure.inset, y / PIXEL, picture);
                    }
                }
                has_picture = true;
                y += row.height;
                continue;
            }
            let (block, left) = (&self.blocks[row.block], content.left + line.inset);
            let kind = if block.kind == Kind::Fixed { self.fixed.kind } else { look.regular };
            let baseline = (y + (row.height + i32::from(kind.em) * CAP_TENTHS / 10 * PIXEL) / 2) / PIXEL;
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
        Painted { taps: framed.taps, has_picture }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::{SIZES, Theme};
    use crate::gfx::Rect;
    use crate::gfx::face::Fonts;
    use crate::gfx::font::samples;
    use crate::ui::look::Look;
    use crate::ui::themes;

    fn looks() -> impl Iterator<Item = Look> {
        Theme::ALL.into_iter().flat_map(|theme| (0..SIZES).map(move |size| themes::look(theme, size)))
    }

    /// A text of the sample's letters set in a look and painted at each of these pages: what the frame leaves for it, its leading, and of each page the baselines of its lines under that room's top.
    fn painted(look: &Look, body: &str, pages: Range<usize>) -> (Rect, i32, Vec<Vec<i32>>) {
        let (mut picture, mut fonts) = (Picture::new(1072, 1448, WHITE), Fonts::default());
        look.types().for_each(|kind| fonts.add(kind.face, kind.em, samples::strike()));
        let mut canvas = Canvas { picture: &mut picture, fonts: &fonts, look };
        let content = canvas.frame(&Frame::default()).content;
        let head = Head { bands: [""; 2], title: "", facts: Vec::new() };
        let mut layout = Layout::new(&mut canvas, &head, body, None, None, &[]);
        let mut baselines = Vec::new();
        for page in pages.start..pages.end.min(layout.pages()) {
            layout.paint(&mut canvas, page, [""; 2], &[]);
            let (pixels, width) = (canvas.picture.pixels(), canvas.picture.width());
            let is_inked = |y: i32| content.columns().any(|x| pixels[y as usize * width + x as usize] == look.ink);
            // What the sample's strike draws stands on its baseline: the row under its ink.
            let under = content.rows().filter(|y| is_inked(*y) && !is_inked(y + 1)).map(|y| y + 1 - content.top);
            baselines.push(under.collect());
        }
        (content, layout.leading, baselines)
    }

    #[test]
    fn lines_fill_a_page_from_its_top_to_its_foot() {
        let body = "aaa ".repeat(20_000);
        for look in looks() {
            let (content, leading, pages) = painted(&look, &body, 0..2);
            let [first, full] = &pages[..] else { panic!("two pages: {pages:?}") };
            let face = look.regular.face.name();
            // The capitals of the first line stand as far under the top as the last baseline over the foot.
            let over = full[0] - i32::from(look.regular.em) * CAP_TENTHS / 10;
            let under = content.height - full[full.len() - 1];
            assert!((0..=2).contains(&(under - over)), "{face} at {}: {over} over, {under} under", look.regular.em);
            assert_eq!(first.last(), full.last(), "{face}: the first page's lines stand where a full one's do");
            let lines = content.height * PIXEL / leading;
            let spare = (content.height - lines * look.leading).abs();
            assert!(2 * spare <= look.leading, "{face}: {lines} lines are the nearest to its leading, {spare} apart");
        }
    }

    #[test]
    fn a_drawing_is_painted_as_large_as_it_is_shown() {
        let look = themes::look(Theme::Book, 0);
        let (mut picture, fonts) = (Picture::new(1, 1, WHITE), Fonts::default());
        let canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let block = markdown::parse("![](a.svg)").remove(0);
        // One is more than twice as high as it is wide, the other has no whole number of rows; the area ends between two.
        for (plane, area, size, end) in
            [("100 400", "M0 0H100V101H0Z", [300, 1200], 303), ("300 110", "M0 0H300V55H0Z", [820, 300], 150)]
        {
            let file = format!("<svg viewBox=\"0 0 {plane}\"><path d=\"{area}\"/></svg>");
            let pictures = [(String::from("a.svg"), file.into_bytes())];
            let figure = Figure::of(&block, &pictures, 0, [size[0], 1200]).expect("a drawing");
            assert_eq!([figure.width, figure.height], size);
            let made = figure.made(&canvas, &pictures).expect("a drawing");
            let (inked, bare) = made.pixels().split_at((size[0] * end) as usize);
            let is_sharp = inked.iter().all(|pixel| *pixel == 0) && bare.iter().all(|pixel| *pixel == WHITE);
            assert!(is_sharp, "{plane}: no edge is blurred");
        }
    }

    #[test]
    fn a_drawings_words_are_no_wider_than_their_lines_ask() {
        let look = themes::look(Theme::Book, 0);
        let (mut picture, mut fonts) = (Picture::new(1, 1, WHITE), Fonts::default());
        fonts.add(look.regular.face, look.regular.em, samples::strike());
        let canvas = Canvas { picture: &mut picture, fonts: &fonts, look: &look };
        let size =
            |words: &str, most: usize| set_words(&canvas, words, 1.0, most).map(|(set, _)| (set.width(), set.height()));
        for (count, most) in [(1usize, 1), (9, 1), (9, 4), (90, 1), (90, 2), (90, 7), (90, 90)] {
            // A word is nine pixels wide and the space after it four.
            let held = |width: usize| ((width + 4) / 13).max(1);
            let em = usize::from(look.regular.em);
            let width = (1..).map(|ems| ems * em).find(|width| count.div_ceil(held(*width)) <= most).expect("a width");
            let (words, lines) = (held(width).min(count), count.div_ceil(held(width)));
            let high = (lines + 1) * canvas.line(look.regular) as usize;
            assert_eq!(size(&"aaa ".repeat(count), most), Some((words * 13 - 4 + 1, high)), "{count} in {most} lines");
        }
        let long = |letters: usize| size(&"a".repeat(letters), 1).is_some();
        assert_eq!([SIDE_MOST / 3 - 1, SIDE_MOST / 3].map(long), [true, false], "a picture's side is as long as any");
        assert_eq!(size(&"a ".repeat(SIDE_MOST), usize::MAX), None, "more words than any picture shows");
    }

    #[test]
    fn text_stands_on_the_same_lines_on_every_page() {
        // The fixed lines are of a letter without a shape: they take their room and leave no ink.
        let body = "aaa\n\naaa\n\n> aaa\n\n- aaa\n- aaa\n\naaa\n\n```\nc\nc\nc\n```\n\n".repeat(8);
        for look in looks() {
            let (content, leading, pages) = painted(&look, &body, 0..usize::MAX);
            let half = (leading + i32::from(look.regular.em) * CAP_TENTHS / 10 * PIXEL) / 2;
            let lines: Vec<i32> =
                (0..content.height * PIXEL / leading).map(|line| (line * leading + half) / PIXEL).collect();
            assert!(pages.len() > 1, "more pages than one");
            for baselines in &pages {
                let is_lined = baselines.iter().all(|baseline| lines.contains(baseline));
                assert!(is_lined, "{}: {baselines:?} stand on {lines:?}", look.regular.face.name());
            }
        }
    }
}
