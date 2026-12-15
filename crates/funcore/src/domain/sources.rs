/// A publication the edition draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Nyt,
    Quanta,
    Nautilus,
    Noema,
    Aeon,
    NPlusOne,
}

impl Source {
    pub const ALL: [Self; 6] = [Self::Nyt, Self::Quanta, Self::Nautilus, Self::Noema, Self::Aeon, Self::NPlusOne];

    /// The short name the library's directories and the index know the source by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nyt => "nyt",
            Self::Quanta => "quanta",
            Self::Nautilus => "nautilus",
            Self::Noema => "noema",
            Self::Aeon => "aeon",
            Self::NPlusOne => "nplusone",
        }
    }

    /// The feeds whose items the source's articles are.
    pub fn feeds(self) -> &'static [&'static str] {
        match self {
            Self::Nyt => &[
                "https://rss.nytimes.com/services/xml/rss/nyt/Magazine.xml",
                "https://rss.nytimes.com/services/xml/rss/nyt/Science.xml",
                "https://rss.nytimes.com/services/xml/rss/nyt/Technology.xml",
            ],
            Self::Quanta => &["https://www.quantamagazine.org/feed/"],
            Self::Nautilus => &["https://nautil.us/feed/"],
            Self::Noema => &["https://www.noemamag.com/feed/"],
            Self::Aeon => &["https://aeon.co/feed.rss"],
            Self::NPlusOne => &["https://www.nplusonemag.com/feed/"],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::http::Url;

    #[test]
    fn every_feed_is_a_secure_address() {
        let feeds: Vec<&str> = Source::ALL.into_iter().flat_map(|source| source.feeds().iter().copied()).collect();
        assert_eq!(feeds.len(), 8, "three of the Times and one of each other source");
        assert!(feeds.iter().all(|feed| Url::parse(feed).is_some_and(|url| url.is_secure)), "each over HTTPS");
    }
}
