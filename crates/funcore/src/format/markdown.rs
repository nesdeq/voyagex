use alloc::string::String;
use alloc::vec::Vec;

const HEADING: &str = "## ";
const QUOTE: &str = "> ";
const ITEM: &str = "- ";
const MARK: char = '*';
const ESCAPE: char = '\\';

/// What a block of an article is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Heading,
    Quote,
    Item,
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

/// The blocks of an article's body: paragraphs apart by empty lines, `##` headings, `>` quotes, `-` items, `*emphasis*`, `**strong**`.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    for line in markdown.lines().map(str::trim).chain([""]) {
        let starts_item = line.starts_with(ITEM) && !lines.is_empty();
        if (line.is_empty() || starts_item) && !lines.is_empty() {
            blocks.push(block(&lines));
            lines.clear();
        }
        if !line.is_empty() {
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
