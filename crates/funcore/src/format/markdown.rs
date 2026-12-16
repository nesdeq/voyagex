use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const HEADING: &str = "## ";
const QUOTE: &str = "> ";
const ITEM: &str = "- ";
const MARK: char = '*';
const ESCAPE: char = '\\';
/// The line before and after text that is kept in its own lines.
const FENCE: &str = "```";

/// What a block of an article is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading,
    Quote,
    Item,
    /// Text whose lines and spaces are its form, as a table's, a poem's or a program's.
    Fixed,
}

/// How a stretch of text is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Regular,
    Emphasis,
    Strong,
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
        self.spans.iter().find(|(end, _)| at < *end).map_or(Style::Regular, |(_, style)| *style)
    }
}

/// Text with a backslash before each character that would be read as a mark.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, MARK | ESCAPE) {
            escaped.push(ESCAPE);
        }
        escaped.push(character);
    }
    escaped
}

/// A block as it is written, from its text with its marks; that of a fixed one is taken as it is.
pub fn write(kind: Kind, text: &str) -> String {
    match kind {
        Kind::Paragraph if [HEADING, QUOTE, ITEM, FENCE].iter().any(|mark| text.starts_with(mark)) => {
            format!("{ESCAPE}{text}")
        }
        Kind::Paragraph => text.into(),
        Kind::Heading => format!("{HEADING}{text}"),
        Kind::Quote => format!("{QUOTE}{text}"),
        Kind::Item => format!("{ITEM}{text}"),
        Kind::Fixed => format!("{FENCE}\n{}\n{FENCE}", text.replace(FENCE, "'''")),
    }
}

/// The blocks of an article's body: paragraphs apart by empty lines, `##` headings, `>` quotes, `-` items, lines kept as they are between fences, `*emphasis*`, `**strong**`.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut fixed: Option<Vec<&str>> = None;
    for line in markdown.lines().chain([""]) {
        if let Some(kept) = &mut fixed {
            if line.trim_end() != FENCE {
                kept.push(line);
                continue;
            }
            let text = kept.join("\n");
            blocks.push(Block { kind: Kind::Fixed, spans: vec![(text.len(), Style::Regular)], text });
            fixed = None;
            continue;
        }
        let line = line.trim();
        let is_fence = line == FENCE;
        let starts_item = line.starts_with(ITEM) && !lines.is_empty();
        if (line.is_empty() || starts_item || is_fence) && !lines.is_empty() {
            blocks.push(block(&lines));
            lines.clear();
        }
        if is_fence {
            fixed = Some(Vec::new());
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
    let (mut is_emphasis, mut is_strong) = (false, false);
    let style = |is_emphasis, is_strong| match (is_strong, is_emphasis) {
        (true, _) => Style::Strong,
        (false, true) => Style::Emphasis,
        (false, false) => Style::Regular,
    };
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            block.text.push(' ');
        }
        let mut characters = line.strip_prefix(prefix).unwrap_or(line).chars().peekable();
        while let Some(character) = characters.next() {
            match character {
                ESCAPE => block.text.extend(characters.next()),
                MARK => {
                    block.spans.push((block.text.len(), style(is_emphasis, is_strong)));
                    match characters.next_if_eq(&MARK) {
                        Some(_) => is_strong = !is_strong,
                        None => is_emphasis = !is_emphasis,
                    }
                }
                character => block.text.push(character),
            }
        }
    }
    block.spans.push((block.text.len(), style(is_emphasis, is_strong)));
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
            write(Kind::Item, "one"),
        ];
        let blocks = parse(&written.join("\n\n"));
        let read: Vec<(Kind, &str)> = blocks.iter().map(|block| (block.kind, block.text.as_str())).collect();
        let expected =
            [(Kind::Paragraph, "- 2 * 3 \\ 4"), (Kind::Fixed, table), (Kind::Quote, "Said."), (Kind::Item, "one")];
        assert_eq!(read, expected, "what is fixed keeps its spaces, its empty lines and its marks");
        assert_eq!(parse("One.\n```\nx\n```\nTwo.").len(), 3, "a fence ends the paragraph before it");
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
}
