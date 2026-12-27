use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::base::text;

const HEADING: &str = "## ";
const QUOTE: &str = "> ";
const ITEM: &str = "- ";
const MARK: char = '*';
const ESCAPE: char = '\\';
/// The line before and after text that is kept in its own lines.
const FENCE: &str = "```";
/// What stands before a picture's width, between that and the name of its file, and after it.
const PICTURE: [&str; 3] = ["![", "](", ")"];
/// The tags around raised and lowered text, which Markdown has no marks for.
pub const RAISED: (&str, &str) = ("<sup>", "</sup>");
pub const LOWERED: (&str, &str) = ("<sub>", "</sub>");

/// What a block of an article is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading,
    Quote,
    Item,
    /// Text whose lines and spaces are its form, as a table's, a poem's or a program's.
    Fixed,
    /// A picture, by the name of its file beside the article's, as wide as so many tenths of the text's em; 0 where that is not told.
    Picture(u16),
}

/// How a stretch of text is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Regular,
    Emphasis,
    Strong,
    /// Small and over the line, as an exponent or the mark of a note, or under it, as an index.
    Raised,
    Lowered,
}

/// A block of an article: its text without the marks, and where each style ends in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
    /// Each stretch's end in the text's bytes with its style, in order; together they cover the text.
    pub spans: Vec<(usize, Style)>,
}

impl Block {
    /// The style of the byte at this place of the text.
    pub fn style_at(&self, at: usize) -> Style {
        self.spans_from(at).first().map_or(Style::Regular, |(_, style)| *style)
    }

    /// The stretches from the one that holds the byte at this place on.
    pub fn spans_from(&self, at: usize) -> &[(usize, Style)] {
        &self.spans[self.spans.partition_point(|(end, _)| *end <= at)..]
    }
}

/// The tag a text begins with, and the style it sets or ends.
fn tag(text: &str) -> Option<(&'static str, Option<Style>)> {
    let tags =
        [(RAISED.0, Some(Style::Raised)), (LOWERED.0, Some(Style::Lowered)), (RAISED.1, None), (LOWERED.1, None)];
    tags.into_iter().find(|(tag, _)| text.starts_with(tag))
}

/// Text with a backslash before each character that would be read as a mark.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (at, character) in text.char_indices() {
        if matches!(character, MARK | ESCAPE) || tag(&text[at..]).is_some() {
            escaped.push(ESCAPE);
        }
        escaped.push(character);
    }
    escaped
}

/// A block as it is written, from its text with its marks; that of a fixed one is taken as it is.
pub fn write(kind: Kind, text: &str) -> String {
    match kind {
        Kind::Paragraph if [HEADING, QUOTE, ITEM, FENCE, PICTURE[0]].iter().any(|mark| text.starts_with(mark)) => {
            format!("{ESCAPE}{text}")
        }
        Kind::Paragraph => text.into(),
        Kind::Heading => format!("{HEADING}{text}"),
        Kind::Quote => format!("{QUOTE}{text}"),
        Kind::Item => format!("{ITEM}{text}"),
        Kind::Fixed => format!("{FENCE}\n{}\n{FENCE}", text.replace(FENCE, "'''")),
        Kind::Picture(width) => {
            let width = if width == 0 { String::new() } else { format!("{width}") };
            [PICTURE[0], &width, PICTURE[1], text, PICTURE[2]].concat()
        }
    }
}

/// The width of the picture that a line is, as its kind has it, and the name of its file.
fn picture(line: &str) -> Option<(u16, &str)> {
    let (width, name) = line.strip_prefix(PICTURE[0])?.strip_suffix(PICTURE[2])?.split_once(PICTURE[1])?;
    Some((if width.is_empty() { 0 } else { width.parse().ok()? }, name))
}

/// The lines of an article's body, each with the width and the file's name of the picture that it is; one between fences is none.
pub fn lines(markdown: &str) -> impl Iterator<Item = (&str, Option<(u16, &str)>)> {
    let mut is_fixed = false;
    markdown.lines().map(move |line| {
        is_fixed ^= line.trim_end() == FENCE;
        (line, picture(line).filter(|_| !is_fixed))
    })
}

/// An article's body on one line, as text that stands within a block: without its pictures, and without the marks of its blocks but those of items.
pub fn one_line(markdown: &str) -> String {
    let mut is_fixed = false;
    let texts = lines(markdown).filter(|(_, picture)| picture.is_none()).map(|(line, _)| {
        let is_fence = line.trim_end() == FENCE;
        is_fixed ^= is_fence;
        match [HEADING, QUOTE].iter().find_map(|mark| line.strip_prefix(mark)) {
            _ if is_fence => String::new(),
            _ if is_fixed => write(Kind::Paragraph, &escape(&text::line(line))),
            Some(text) => write(Kind::Paragraph, text),
            None => line.into(),
        }
    });
    texts.filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The widths of an article's pictures with the names of their files.
pub fn pictures(markdown: &str) -> impl Iterator<Item = (u16, &str)> {
    lines(markdown).filter_map(|(_, picture)| picture)
}

/// The blocks of an article's body: paragraphs apart by empty lines, `##` headings, `>` quotes, `-` items, lines kept as they are between fences, pictures by their files, `*emphasis*`, `**strong**`, `<sup>raised</sup>`, `<sub>lowered</sub>`.
pub fn parse(markdown: &str) -> Vec<Block> {
    let whole = |kind: Kind, text: String| Block { kind, spans: vec![(text.len(), Style::Regular)], text };
    let mut blocks = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut fixed: Option<Vec<&str>> = None;
    // The last fence ends the last paragraph, or the lines after one that nothing closed.
    for line in markdown.lines().chain([FENCE]) {
        if let Some(kept) = &mut fixed {
            if line.trim_end() != FENCE {
                kept.push(line);
                continue;
            }
            blocks.push(whole(Kind::Fixed, kept.join("\n")));
            fixed = None;
            continue;
        }
        let line = line.trim();
        let (is_fence, picture) = (line == FENCE, picture(line));
        let starts_item = line.starts_with(ITEM) && !lines.is_empty();
        if (line.is_empty() || starts_item || is_fence || picture.is_some()) && !lines.is_empty() {
            blocks.push(block(&lines));
            lines.clear();
        }
        if is_fence {
            fixed = Some(Vec::new());
        } else if let Some((width, name)) = picture {
            blocks.push(whole(Kind::Picture(width), name.into()));
        } else if !line.is_empty() {
            lines.push(line);
        }
    }
    blocks
}

fn block(lines: &[&str]) -> Block {
    let kinds = [(HEADING, Kind::Heading), (QUOTE, Kind::Quote), (ITEM, Kind::Item)];
    let (prefix, kind) =
        kinds.into_iter().find(|(prefix, _)| lines[0].starts_with(prefix)).unwrap_or(("", Kind::Paragraph));
    let mut block = Block { kind, text: String::new(), spans: Vec::new() };
    let (mut is_emphasis, mut is_strong, mut moved) = (false, false, None);
    let style = |is_emphasis, is_strong, moved: Option<Style>| match (moved, is_strong, is_emphasis) {
        (Some(moved), _, _) => moved,
        (None, true, _) => Style::Strong,
        (None, false, true) => Style::Emphasis,
        (None, false, false) => Style::Regular,
    };
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            block.text.push(' ');
        }
        let mut rest = line.strip_prefix(prefix).unwrap_or(line);
        while let Some(character) = rest.chars().next() {
            let tag = tag(rest);
            let read = match (character, tag) {
                (_, Some((tag, _))) => tag.len(),
                (MARK, _) if rest[1..].starts_with(MARK) => 2,
                (character, _) => character.len_utf8(),
            };
            if tag.is_some() || character == MARK {
                block.spans.push((block.text.len(), style(is_emphasis, is_strong, moved)));
            }
            rest = &rest[read..];
            match (character, tag) {
                (_, Some((_, style))) => moved = style,
                (MARK, _) if read > 1 => is_strong = !is_strong,
                (MARK, _) => is_emphasis = !is_emphasis,
                (ESCAPE, _) => {
                    let escaped = rest.chars().next();
                    block.text.extend(escaped);
                    rest = &rest[escaped.map_or(0, char::len_utf8)..];
                }
                (character, _) => block.text.push(character),
            }
        }
    }
    block.spans.push((block.text.len(), style(is_emphasis, is_strong, moved)));
    block.spans.dedup_by_key(|(end, _)| *end);
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_of_each_kind() {
        let blocks = parse("First line\nand its second.\n\n## A heading\n\n> Said once.\n\n- one\n- two\n");
        let kinds: Vec<Kind> = blocks.iter().map(|block| block.kind).collect();
        assert_eq!(
            kinds,
            [Kind::Paragraph, Kind::Heading, Kind::Quote, Kind::Item, Kind::Item],
            "each block by its mark"
        );
        let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
        assert_eq!(texts, ["First line and its second.", "A heading", "Said once.", "one", "two"], "without the marks");
    }

    #[test]
    fn written_blocks_read_back() {
        let table = "a  *b*\n\n  ## c   \\d";
        let written = [
            write(Kind::Paragraph, &escape("- 2 * 3 \\ 4")),
            write(Kind::Fixed, table),
            write(Kind::Quote, "Said."),
            write(Kind::Picture(0), "a.1.png"),
            write(Kind::Picture(105), "a.2.svg"),
            write(Kind::Paragraph, "![](b.png)"),
            write(Kind::Item, "one"),
        ];
        let blocks = parse(&written.join("\n\n"));
        let read: Vec<(Kind, &str)> = blocks.iter().map(|block| (block.kind, block.text.as_str())).collect();
        let expected = [
            (Kind::Paragraph, "- 2 * 3 \\ 4"),
            (Kind::Fixed, table),
            (Kind::Quote, "Said."),
            (Kind::Picture(0), "a.1.png"),
            (Kind::Picture(105), "a.2.svg"),
            (Kind::Paragraph, "![](b.png)"),
            (Kind::Item, "one"),
        ];
        assert_eq!(read, expected, "what is fixed keeps its spaces, its empty lines and its marks");
        assert_eq!(parse("One.\n```\nx\n```\nTwo.").len(), 3, "a fence ends the paragraph before it");
        assert_eq!(parse("One.\n![](a.png)\nTwo.").len(), 3, "as does a picture");
        let open = parse("One.\n\n```\nx\n\ny");
        assert_eq!((open.len(), open[1].text.as_str()), (2, "x\n\ny"), "one that nothing closes loses no text");
        let program = write(Kind::Fixed, "![](b.png)");
        assert_eq!(
            pictures(&[&written.join("\n\n"), "\n\n", &program].concat()).collect::<Vec<_>>(),
            [(0, "a.1.png"), (105, "a.2.svg")],
            "and text that looks like one is none"
        );
    }

    #[test]
    fn blocks_on_one_line() {
        let blocks = [
            write(Kind::Paragraph, &escape("> 2 * 3")),
            write(Kind::Heading, "*One*"),
            write(Kind::Quote, "- said"),
            write(Kind::Picture(0), "a.png"),
            write(Kind::Fixed, "> a *=  2\n \n![](b.png)"),
            write(Kind::Item, "two"),
        ];
        let line = one_line(&blocks.join("\n\n"));
        assert_eq!(line, "\\> 2 \\* 3 *One* \\- said \\> a \\*= 2 \\![](b.png) - two");
        assert_eq!(parse(&line)[0].text, "> 2 * 3 One - said > a *= 2 ![](b.png) - two");
    }

    #[test]
    fn styles_within_a_block() {
        let blocks = parse("Plain, *slanted*, **heavy** and 2 \\* 3.");
        let block = &blocks[0];
        assert_eq!(block.text, "Plain, slanted, heavy and 2 * 3.", "the marks are gone, the escaped star stays");
        let spans = [
            (7, Style::Regular),
            (14, Style::Emphasis),
            (16, Style::Regular),
            (21, Style::Strong),
            (32, Style::Regular),
        ];
        assert_eq!(block.spans, spans, "each stretch ends where its mark stood");
        assert_eq!(block.style_at(8), Style::Emphasis, "a byte inside the slanted word");
        assert_eq!(block.style_at(31), Style::Regular, "the last byte");
    }

    #[test]
    fn text_over_and_under_the_line() {
        let block = &parse("*x*<sub>i</sub><sup>2</sup> < 3")[0];
        assert_eq!(block.text, "xi2 < 3");
        let styles = [Style::Emphasis, Style::Lowered, Style::Raised, Style::Regular];
        assert_eq!([0, 1, 2, 3].map(|at| block.style_at(at)), styles);
        let told = "a <sup> tag </sup>";
        assert_eq!(parse(&escape(told))[0].text, told, "a tag that is told of is none");
    }
}
