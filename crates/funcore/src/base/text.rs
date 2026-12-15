use alloc::string::String;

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

/// How many words a text has.
pub fn words(text: &str) -> usize {
    text.split_whitespace().filter(|word| word.chars().any(char::is_alphanumeric)).count()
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
    fn words_of_a_text() {
        assert_eq!(words("One, two \u{2014} three.\n\n## Four"), 4, "marks alone are no words");
    }
}
