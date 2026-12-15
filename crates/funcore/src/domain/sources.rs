/// A publication the edition draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Quanta,
    Nautilus,
    Noema,
    Aeon,
    NPlusOne,
}

impl Source {
    pub const ALL: [Self; 5] = [Self::Quanta, Self::Nautilus, Self::Noema, Self::Aeon, Self::NPlusOne];

    /// The short name the library's directories and the index know the source by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Quanta => "quanta",
            Self::Nautilus => "nautilus",
            Self::Noema => "noema",
            Self::Aeon => "aeon",
            Self::NPlusOne => "nplusone",
        }
    }

    /// The feed whose items the source's articles are.
    pub fn feed(self) -> &'static str {
        match self {
            Self::Quanta => "https://www.quantamagazine.org/feed/",
            Self::Nautilus => "https://nautil.us/feed/",
            Self::Noema => "https://www.noemamag.com/feed/",
            Self::Aeon => "https://aeon.co/feed.rss",
            Self::NPlusOne => "https://www.nplusonemag.com/feed/",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::http::Url;

    #[test]
    fn every_feed_is_a_secure_address() {
        let is_secure = |source: Source| Url::parse(source.feed()).is_some_and(|url| url.is_secure);
        assert!(Source::ALL.into_iter().all(is_secure), "each over HTTPS");
    }
}
