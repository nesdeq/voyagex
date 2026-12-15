/// The keys and values of a file that holds one pair a line, the key up to the first space.
pub fn pairs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.split_once(' ')).map(|(key, value)| (key, value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_of_a_file() {
        let pairs: Vec<_> = pairs("zone CET-1CEST,M3.5.0,M10.5.0/3\n\nloose\nmodel gpt 6 \n").collect();
        assert_eq!(
            pairs,
            [("zone", "CET-1CEST,M3.5.0,M10.5.0/3"), ("model", "gpt 6")],
            "a line without a value is none"
        );
    }
}
