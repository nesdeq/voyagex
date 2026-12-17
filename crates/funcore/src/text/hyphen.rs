use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

/// The fewest letters a hyphen leaves before and after it, as the patterns' own file sets them for typesetting.
const LEAST_BEFORE: usize = 2;
const LEAST_AFTER: usize = 3;
const EDGE: char = '.';

/// Frank Liang's hyphenation patterns: for each run of letters, in their order, the weights of the places between them.
#[derive(Default)]
pub struct Patterns {
    weights: Vec<(String, Vec<u8>)>,
    /// Words whose breaks are given outright.
    exceptions: BTreeMap<String, Vec<usize>>,
}

impl Patterns {
    /// Reads patterns like `.ach4` and exceptions like `as-so-ciate`, each one a line.
    pub fn parse(patterns: &str, exceptions: &str) -> Self {
        let (mut read, mut sorted) = (Self::default(), BTreeMap::new());
        for pattern in patterns.split_ascii_whitespace() {
            let letters: String = pattern.chars().filter(|character| !character.is_ascii_digit()).collect();
            let mut weights = vec![0u8; letters.chars().count() + 1];
            let mut place = 0;
            for character in pattern.chars() {
                match character.to_digit(10) {
                    Some(weight) => weights[place] = weight as u8,
                    None => place += 1,
                }
            }
            sorted.insert(letters, weights);
        }
        read.weights = sorted.into_iter().collect();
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
        let edged = format!("{EDGE}{lower}{EDGE}");
        let mut weights = vec![0u8; count + 3];
        for (start, (from, _)) in edged.char_indices().enumerate() {
            // The patterns that begin as the word goes on from here, fewer with each byte.
            let mut near = self.weights.as_slice();
            for (at, byte) in edged.bytes().skip(from).enumerate() {
                let next = |(pattern, _): &(String, Vec<u8>)| pattern.as_bytes().get(at).copied();
                near = &near[near.partition_point(|pattern| next(pattern) < Some(byte))..];
                near = &near[..near.partition_point(|pattern| next(pattern) == Some(byte))];
                let Some((pattern, own)) = near.first() else { break };
                if pattern.len() == at + 1 {
                    weights[start..].iter_mut().zip(own).for_each(|(weight, own)| *weight = (*weight).max(*own));
                }
            }
        }
        let offsets: Vec<usize> = word.char_indices().map(|(offset, _)| offset).collect();
        (LEAST_BEFORE..=count - LEAST_AFTER)
            .filter(|after| weights[after + 1] % 2 == 1)
            .map(|after| offsets[after])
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
