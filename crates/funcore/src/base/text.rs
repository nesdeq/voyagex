use alloc::string::String;
use alloc::vec::Vec;

/// The most characters a slug has.
const SLUG_MOST: usize = 80;

/// A title as a file name's part: its ASCII letters in lower case and its digits, each run of anything else one hyphen.
pub fn slug(title: &str) -> String {
    let mut slug = String::new();
    for character in title.chars() {
        match character.is_ascii_alphanumeric() {
            true => slug.push(character.to_ascii_lowercase()),
            false if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            false => {}
        }
        if slug.len() == SLUG_MOST {
            break;
        }
    }
    slug.truncate(slug.trim_end_matches('-').len());
    slug
}

/// What Windows-1252 has at the bytes 0x80 to 0x9F; every other byte of it is the character of that number.
const WINDOWS: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}',
    '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}',
    '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}',
    '\u{17E}', '\u{178}',
];

/// The character of a byte of Windows-1252.
pub fn windows(byte: u8) -> char {
    match byte {
        0x80..=0x9F => WINDOWS[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// The text of a page's bytes: UTF-8, and Windows-1252 where they are none, as old pages are written.
pub fn decode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().copied().map(windows));
    }
    text
}

/// What the IBM PC's code page 437 has at the bytes 0x80 to 0xFF.
const DOS: &str = "\u{C7}\u{FC}\u{E9}\u{E2}\u{E4}\u{E0}\u{E5}\u{E7}\u{EA}\u{EB}\u{E8}\u{EF}\u{EE}\u{EC}\u{C4}\u{C5}\u{C9}\u{E6}\u{C6}\u{F4}\u{F6}\u{F2}\u{FB}\u{F9}\u{FF}\u{D6}\u{DC}\u{A2}\u{A3}\u{A5}\u{20A7}\u{192}\u{E1}\u{ED}\u{F3}\u{FA}\u{F1}\u{D1}\u{AA}\u{BA}\u{BF}\u{2310}\u{AC}\u{BD}\u{BC}\u{A1}\u{AB}\u{BB}\u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{2561}\u{2562}\u{2556}\u{2555}\u{2563}\u{2551}\u{2557}\u{255D}\u{255C}\u{255B}\u{2510}\u{2514}\u{2534}\u{252C}\u{251C}\u{2500}\u{253C}\u{255E}\u{255F}\u{255A}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256C}\u{2567}\u{2568}\u{2564}\u{2565}\u{2559}\u{2558}\u{2552}\u{2553}\u{256B}\u{256A}\u{2518}\u{250C}\u{2588}\u{2584}\u{258C}\u{2590}\u{2580}\u{3B1}\u{DF}\u{393}\u{3C0}\u{3A3}\u{3C3}\u{B5}\u{3C4}\u{3A6}\u{398}\u{3A9}\u{3B4}\u{221E}\u{3C6}\u{3B5}\u{2229}\u{2261}\u{B1}\u{2265}\u{2264}\u{2320}\u{2321}\u{F7}\u{2248}\u{B0}\u{2219}\u{B7}\u{221A}\u{207F}\u{B2}\u{25A0}\u{A0}";

/// The text of a file written on a PC before Windows: code page 437, unless it is UTF-8 throughout.
pub fn decode_dos(bytes: &[u8]) -> String {
    let dos: Vec<char> = DOS.chars().collect();
    let character = |byte: &u8| byte.checked_sub(0x80).map_or(char::from(*byte), |high| dos[usize::from(high)]);
    core::str::from_utf8(bytes).map_or_else(|_| bytes.iter().map(character).collect(), String::from)
}

/// The date a text begins with, where that is written `yyyy-mm-dd`.
pub fn day(text: &str) -> Option<&str> {
    let is_date = |date: &&str| {
        date.bytes().enumerate().all(|(at, byte)| if at == 4 || at == 7 { byte == b'-' } else { byte.is_ascii_digit() })
    };
    text.get(..10).filter(is_date)
}

/// How many words a text has.
pub fn words(text: &str) -> usize {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count()
}

/// A text on one line, each run of white space one space, with none at its ends.
pub fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_of_titles() {
        assert_eq!(slug("The Patience of Rivers"), "the-patience-of-rivers");
        assert_eq!(
            slug("  2027: Our \u{201C}Last\u{201D} Chance?  "),
            "2027-our-last-chance",
            "anything else is one hyphen, none at the ends"
        );
        assert_eq!(slug(&"word ".repeat(40)).len(), 79, "cut at 80 characters, the hyphen at the cut taken off");
        assert_eq!(slug("\u{2014}"), "", "a title of no letters has no slug");
    }

    #[test]
    fn bytes_of_old_and_new_pages() {
        assert_eq!(decode("caf\u{E9} \u{2014} ok".as_bytes()), "caf\u{E9} \u{2014} ok", "UTF-8 as it is");
        assert_eq!(
            decode(b"caf\xE9 \x97 \x93ok\x94"),
            "caf\u{E9} \u{2014} \u{201C}ok\u{201D}",
            "Windows-1252 read as that"
        );
        assert_eq!(DOS.chars().count(), 128, "a character for each of the upper bytes");
        assert_eq!(decode_dos(b"\xC9\xCD\xBB caf\x82 \xF1\xFE"), "\u{2554}\u{2550}\u{2557} caf\u{E9} \u{B1}\u{25A0}");
        assert_eq!(decode_dos("caf\u{E9}".as_bytes()), "caf\u{E9}", "a file of today is read as what it is");
    }

    #[test]
    fn days_that_begin_a_text() {
        assert_eq!(day("2026-12-14T15:18:38Z"), Some("2026-12-14"));
        assert_eq!(day("2026-12-14-a-title.md"), Some("2026-12-14"));
        assert_eq!((day("14 Dec 2026, noon"), day("2026-12"), day("a.md")), (None, None, None), "another form is none");
    }

    #[test]
    fn words_of_a_text() {
        assert_eq!(words("One, two \u{2014} three.\n\n## Four"), 4, "marks alone are no words");
        assert_eq!((line(" One,\r\n\ttwo\u{A0} "), line("\n")), ("One, two".into(), String::new()));
    }
}
