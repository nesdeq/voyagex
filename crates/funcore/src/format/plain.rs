use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::format::markdown::{self, Kind};

const TAB: usize = 8;
/// The character that ends a file of CP/M and DOS.
const END: char = '\u{1A}';
const BACKSPACE: char = '\u{8}';
/// The part of a paragraph's line breaks that only the line's length made, and that of its characters that are letters, at least, in hundredths; a list, a table or a drawing has less of one or the other.
const SOFT: usize = 80;
const LETTERS: usize = 75;
/// So many spaces in a row within a line set things in columns.
const COLUMN: &str = "   ";
/// A line of capitals of so many words or fewer is a heading.
const HEADING_WORDS: usize = 10;

/// A line of the file, and how far it stands in.
struct Line {
    text: String,
    indent: usize,
    length: usize,
}

impl Line {
    /// The line as a screen showed it: tabs as the spaces they led over, an overstruck character as the last, no other control character.
    fn read(raw: &str) -> Self {
        let mut text = String::new();
        let mut length = 0;
        for character in raw.chars() {
            match character {
                '\t' => {
                    let spaces = TAB - length % TAB;
                    text.extend(core::iter::repeat_n(' ', spaces));
                    length += spaces;
                }
                BACKSPACE => length -= usize::from(text.pop().is_some()),
                character if character.is_control() => {}
                character => {
                    text.push(character);
                    length += 1;
                }
            }
        }
        let text = text.trim_end().to_string();
        let length = text.chars().count();
        Self { indent: length - text.trim_start().chars().count(), length, text }
    }

    fn has_letters(&self) -> bool {
        self.text.chars().any(char::is_alphanumeric)
    }
}

/// Plain text, as files were written for screens of fixed columns, as Markdown: its paragraphs joined from their lines, and what is no paragraph kept in its own.
pub fn markdown(text: &str) -> String {
    let text = text.split(END).next().unwrap_or_default();
    let lines: Vec<Line> = text.lines().map(Line::read).collect();
    let mut lengths: Vec<usize> = lines.iter().map(|line| line.length).filter(|length| *length > 0).collect();
    lengths.sort_unstable();
    // How long the file's lines are where they are full: nine of ten are no longer.
    let full = lengths.get(lengths.len() * 9 / 10).copied().unwrap_or(0);
    let mut blocks: Vec<(Kind, String)> = Vec::new();
    for chunk in lines.split(|line| line.length == 0).filter(|chunk| !chunk.is_empty()) {
        if chunk.len() == 1 && !chunk[0].has_letters() {
            // A rule between two parts.
            continue;
        }
        match paragraphs(chunk, full) {
            Some(paragraphs) => blocks.extend(paragraphs),
            None => {
                let kept: Vec<&str> = chunk.iter().map(|line| line.text.as_str()).collect();
                let kept = kept.join("\n");
                match blocks.last_mut() {
                    Some((Kind::Fixed, last)) => *last = [last.as_str(), "\n\n", &kept].concat(),
                    _ => blocks.push((Kind::Fixed, kept)),
                }
            }
        }
    }
    let written: Vec<String> = blocks.iter().map(|(kind, text)| markdown::write(*kind, text)).collect();
    if written.is_empty() { String::new() } else { written.join("\n\n") + "\n" }
}

/// The paragraphs of lines that stand together, in a file whose full lines are so long; none where their form is more than the length of a line.
fn paragraphs(chunk: &[Line], full: usize) -> Option<Vec<(Kind, String)>> {
    let widest = chunk.iter().map(|line| line.length).max()?;
    let edge = chunk.iter().map(|line| line.indent).min()?;
    let limit = (widest * 9 / 10).max(full * 3 / 4);
    // A break is soft where the next line's first word would not have fit; where the next line stands in, a paragraph begins.
    let is_soft = |pair: &[Line]| {
        pair[0].length + 1 + pair[1].text.split_whitespace().next().map_or(0, |word| word.chars().count()) > limit
    };
    let is_begin = |line: &Line| line.indent > edge;
    let breaks: Vec<bool> = chunk.windows(2).filter(|pair| !is_begin(&pair[1])).map(is_soft).collect();
    let soft = breaks.iter().filter(|is_soft| **is_soft).count();
    let written: Vec<char> = chunk.iter().flat_map(|line| line.text.chars()).filter(|c| !c.is_whitespace()).collect();
    // A line by itself is a title or a sentence whatever figures it has.
    let is_letter = |c: &&char| c.is_alphabetic() || (chunk.len() == 1 && c.is_numeric());
    let letters = written.iter().filter(is_letter).count();
    let columns = chunk.iter().filter(|line| line.text.trim_start().contains(COLUMN)).count();
    // Lines that all stand in but one are centred or set by hand, not paragraphs of a line each.
    let begins = chunk.iter().filter(|line| is_begin(line)).count();
    let is_text = letters * 100 >= written.len() * LETTERS
        && soft * 100 >= breaks.len() * SOFT
        && columns * 5 <= chunk.len()
        && (chunk.len() == 1 || begins * 2 <= chunk.len());
    if !is_text {
        return None;
    }
    if let [line] = chunk {
        let words = line.text.split_whitespace().count();
        let has = |kind: fn(char) -> bool| line.text.chars().any(kind);
        let is_heading = words <= HEADING_WORDS && has(char::is_uppercase) && !has(char::is_lowercase);
        let kind = if is_heading { Kind::Heading } else { Kind::Paragraph };
        return Some(Vec::from([(kind, markdown::escape(&joined([line].into_iter())))]));
    }
    let mut paragraphs: Vec<Vec<&Line>> = Vec::new();
    for (at, line) in chunk.iter().enumerate() {
        let is_new = at == 0 || is_begin(line) || !is_soft(&chunk[at - 1..=at]);
        match paragraphs.last_mut().filter(|_| !is_new) {
            Some(paragraph) => paragraph.push(line),
            None => paragraphs.push(Vec::from([line])),
        }
    }
    paragraphs.retain(|lines| lines.iter().any(|line| line.has_letters()));
    let write = |lines: Vec<&Line>| (Kind::Paragraph, markdown::escape(&joined(lines.into_iter())));
    Some(paragraphs.into_iter().map(write).collect())
}

/// The words of lines in one line; a word that broke at its hyphen is whole again.
fn joined<'a>(lines: impl Iterator<Item = &'a Line>) -> String {
    let mut joined = String::new();
    for word in lines.flat_map(|line| line.text.split_whitespace().enumerate()) {
        let (place, word) = word;
        let is_whole = place == 0
            && word.starts_with(char::is_lowercase)
            && joined.strip_suffix('-').is_some_and(|before| before.ends_with(char::is_alphabetic));
        if !joined.is_empty() && !is_whole {
            joined.push(' ');
        }
        joined.push_str(word);
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORY: &str = "                  THE THREE CLOCKS\r\n\r\n   Once upon a time there were three clocks, who left the shop and went\r\nout to see the world. All summer long they told the hours to whoever\r\nasked, and none of them was ever wrong by more than a quarter of a well-\r\nknown second.\r\n   \"It is late,\" said the first.\r\n   The others agreed, as clocks must, and they all walked home together\r\nin the dark.\r\n-----------------------------\r\n\x1A\x1A\x1A";

    #[test]
    fn paragraphs_are_joined_from_their_lines() {
        let story = markdown(STORY);
        let blocks = markdown::parse(&story);
        assert_eq!((blocks[0].kind, blocks[0].text.as_str()), (Kind::Heading, "THE THREE CLOCKS"));
        let begins: Vec<&str> = blocks[1..].iter().map(|block| &block.text[..8]).collect();
        assert_eq!(begins, ["Once upo", "\"It is l", "The othe"], "each that stands in begins one, a rule is none");
        assert!(blocks[1].text.ends_with("a quarter of a well-known second."), "{}", blocks[1].text);
    }

    #[test]
    fn what_is_no_paragraph_keeps_its_lines() {
        let poem = "The air finds flight\nin forms of lofty wind\nas one\nwith nature's children taking part";
        assert_eq!(markdown(poem), format!("```\n{poem}\n```\n"), "lines that end before they are full");
        let table = "Name           Board       Rate\n------------------------------\nHopewell       General     1200\n\nOther          General      300";
        assert_eq!(markdown(table), format!("```\n{table}\n```\n"), "columns, with the empty line between two parts");
        assert_eq!(markdown("\tx\n\t\ty 1 2 3"), "```\n        x\n                y 1 2 3\n```\n", "tabs as spaces");
    }

    #[test]
    fn nothing_is_nothing() {
        assert_eq!(markdown("\r\n \r\n\x1A"), "");
        assert_eq!(markdown("Rock * roll"), "Rock \\* roll\n", "a mark is the text's own");
        assert_eq!(markdown("          100 WEST BY 53 NORTH"), "## 100 WEST BY 53 NORTH\n");
        assert_eq!(markdown("67  7"), "67 7\n", "figures alone are no heading");
    }
}
