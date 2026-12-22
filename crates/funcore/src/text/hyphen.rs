use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The fewest letters a hyphen leaves before and after it, as the patterns' own file sets them for typesetting.
const LEAST_BEFORE: usize = 2;
const LEAST_AFTER: usize = 3;
const EDGE: &str = ".";

/// Frank Liang's hyphenation patterns, as a tree of their letters.
#[derive(Default)]
pub struct Patterns {
    root: Node,
    /// Words whose breaks are given outright.
    exceptions: BTreeMap<String, Vec<usize>>,
}

/// The letters that patterns begin with up to here: those that may follow, and where they are a whole pattern the weights of the places between them.
#[derive(Default)]
struct Node {
    next: BTreeMap<char, Node>,
    weights: Vec<u8>,
}

impl Patterns {
    /// Reads patterns like `.ach4` and exceptions like `as-so-ciate`, each one a line.
    pub fn parse(patterns: &str, exceptions: &str) -> Self {
        let mut read = Self::default();
        for pattern in patterns.split_ascii_whitespace() {
            let (mut node, mut weights) = (&mut read.root, vec![0]);
            for character in pattern.chars() {
                match (character.to_digit(10), weights.last_mut()) {
                    (Some(weight), Some(last)) => *last = weight as u8,
                    _ => {
                        node = node.next.entry(character).or_default();
                        weights.push(0);
                    }
                }
            }
            node.weights = weights;
        }
        for word in exceptions.split_ascii_whitespace() {
            let breaks =
                word.split('-').scan(0, |at, part| Some(core::mem::replace(at, *at + part.len()) + part.len()));
            let mut breaks: Vec<usize> = breaks.collect();
            breaks.pop();
            read.exceptions.insert(word.replace('-', ""), breaks);
        }
        read
    }

    /// The byte offsets in a word at which it may be broken with a hyphen; the marks before and after its letters are no part of it.
    pub fn breaks(&self, word: &str) -> Vec<usize> {
        let is_mark = |character: char| !character.is_alphabetic();
        let letters = word.trim_start_matches(is_mark);
        let before = word.len() - letters.len();
        self.within(letters.trim_end_matches(is_mark)).into_iter().map(|at| before + at).collect()
    }

    /// The same for a word that begins and ends with a letter.
    fn within(&self, word: &str) -> Vec<usize> {
        let lower = word.to_lowercase();
        let count = lower.chars().count();
        if count < LEAST_BEFORE + LEAST_AFTER || !word.chars().all(char::is_alphabetic) || lower.len() != word.len() {
            return Vec::new();
        }
        if let Some(breaks) = self.exceptions.get(&lower) {
            return breaks.clone();
        }
        let edged = [EDGE, &lower, EDGE].concat();
        let mut weights = vec![0u8; count + 3];
        for (start, (from, _)) in edged.char_indices().enumerate() {
            let mut node = &self.root;
            for letter in edged[from..].chars() {
                let Some(next) = node.next.get(&letter) else { break };
                node = next;
                weights[start..].iter_mut().zip(&node.weights).for_each(|(weight, own)| *weight = (*weight).max(*own));
            }
        }
        let places = LEAST_BEFORE..=count - LEAST_AFTER;
        let offsets = word.char_indices().map(|(offset, _)| offset).enumerate();
        offsets
            .filter(|(after, _)| places.contains(after) && weights[after + 1] % 2 == 1)
            .map(|(_, offset)| offset)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The patterns The TeXbook's appendix H breaks its example word with.
    const PATTERNS: &str = "hy3ph he2n hena4 hen5at 1na n2at 1tio 2io o2n";

    fn hyphenated(patterns: &Patterns, word: &str) -> String {
        let mut text = String::from(word);
        for at in patterns.breaks(word).into_iter().rev() {
            text.insert(at, '-');
        }
        text
    }

    #[test]
    fn liang_example() {
        let patterns = Patterns::parse(PATTERNS, "");
        assert_eq!(hyphenated(&patterns, "hyphenation"), "hy-phen-ation", "odd weights break, the larger weight wins");
        assert_eq!(hyphenated(&patterns, "Hyphenation"), "Hy-phen-ation", "a capital changes nothing");
    }

    #[test]
    fn edges_and_exceptions() {
        let patterns = Patterns::parse("1a 1b 1c 1d 1e 1f", "ta-ble");
        assert_eq!(hyphenated(&patterns, "abcdef"), "ab-c-def", "two letters stay before a hyphen and three after");
        assert_eq!(hyphenated(&patterns, "abcd"), "abcd", "a word too short for both is not broken");
        assert_eq!(hyphenated(&patterns, "table"), "ta-ble", "an exception's own breaks");
        assert_eq!(hyphenated(&patterns, "ab3def"), "ab3def", "a word with a digit is left whole");
        assert_eq!(hyphenated(&patterns, "\u{201C}Table,\u{201D}"), "\u{201C}Ta-ble,\u{201D}", "marks are no letters");
        assert_eq!(hyphenated(&patterns, "(abcd)"), "(abcd)", "nor do they count as such");
    }
}
