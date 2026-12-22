use alloc::string::String;

/// The keys and values of a file that holds one pair a line, the key up to the first space.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.split_once(' ')).map(|(key, value)| (key, value.trim()))
}

/// What such a file says first of a key.
pub fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    pairs(text).find(|(known, _)| *known == key).map(|(_, value)| value)
}

/// What parts the fields of a line of a file that holds a record a line.
pub const FIELD: char = '\t';
/// The most bytes of a field: as long as the addresses every program is to take at least (RFC 9110, 4.1).
pub const FIELD_MOST: usize = 8000;

/// A text as one of these fields, which it neither parts nor ends, cut where it is longer than one may be.
pub fn field(text: &str) -> String {
    text[..text.floor_char_boundary(FIELD_MOST)].replace([FIELD, '\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_of_a_file() {
        let file = "zone CET-1CEST,M3.5.0,M10.5.0/3\n\nloose\nmodel gpt 6 \n";
        assert_eq!(
            pairs(file).collect::<Vec<_>>(),
            [("zone", "CET-1CEST,M3.5.0,M10.5.0/3"), ("model", "gpt 6")],
            "a line without a value is none"
        );
        assert_eq!((value(file, "model"), value(file, "loose")), (Some("gpt 6"), None));
    }

    #[test]
    fn field_of_a_record() {
        assert_eq!(field("One\tof\r\nmany"), "One of  many", "neither a further field nor a further line");
        assert_eq!(field(&["a", &"\u{E9}".repeat(FIELD_MOST)].concat()).len(), FIELD_MOST - 1, "cut between letters");
    }
}
