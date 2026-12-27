use alloc::string::String;

use crate::format::html::{self, Token};
use crate::format::rss::Item;
use crate::net::http::{self, Url};

/// The category of 3 Quarks Daily's feed that its own essays stand in.
const OWN_ESSAYS: &str = "Monday Magazine";
/// How the text of the link begins by which 3 Quarks Daily sends its readers to the article it quotes.
const ONWARD: &str = "here";
/// Where n+1 files what is no article: dates of readings, and news of itself.
const NOTICES: [&str; 2] = ["/online-only/events/", "/online-only/announcements/"];

/// What a source is to its reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A publication, whose articles are its own.
    Magazine,
    /// One that points to articles of others, day by day.
    Digest,
    /// One whose lists of articles are looked through, and from which nothing comes unasked.
    Archive,
}

/// Where the articles come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Quanta,
    Nautilus,
    Noema,
    Aeon,
    NPlusOne,
    ThreeQuarks,
    ArtsLetters,
    Typewriter,
    TextFiles,
    HackerNews,
}

/// Where an item of a feed has its article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    /// On a page of the source's own.
    Own(String),
    /// On a page of somebody else's.
    Pick(String),
}

impl Source {
    /// Every source, those of a kind side by side.
    pub const ALL: [Self; 10] = [
        Self::Quanta,
        Self::Nautilus,
        Self::Noema,
        Self::Aeon,
        Self::NPlusOne,
        Self::ThreeQuarks,
        Self::ArtsLetters,
        Self::HackerNews,
        Self::Typewriter,
        Self::TextFiles,
    ];

    pub fn kind(self) -> Kind {
        match self {
            Self::Quanta | Self::Nautilus | Self::Noema | Self::Aeon | Self::NPlusOne => Kind::Magazine,
            Self::ThreeQuarks | Self::ArtsLetters => Kind::Digest,
            Self::Typewriter | Self::TextFiles | Self::HackerNews => Kind::Archive,
        }
    }

    /// The short name the library's directories and the index know the source by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Quanta => "quanta",
            Self::Nautilus => "nautilus",
            Self::Noema => "noema",
            Self::Aeon => "aeon",
            Self::NPlusOne => "nplusone",
            Self::ThreeQuarks => "3quarks",
            Self::ArtsLetters => "aldaily",
            Self::Typewriter => "tetw",
            Self::TextFiles => "textfiles",
            Self::HackerNews => "hackernews",
        }
    }

    pub fn of_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.name() == name)
    }

    /// The source's name as a reader is shown it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Quanta => "Quanta Magazine",
            Self::Nautilus => "Nautilus",
            Self::Noema => "Noema",
            Self::Aeon => "Aeon",
            Self::NPlusOne => "n+1",
            Self::ThreeQuarks => "3 Quarks Daily",
            Self::ArtsLetters => "Arts & Letters Daily",
            Self::Typewriter => "The Electric Typewriter",
            Self::TextFiles => "textfiles.com",
            Self::HackerNews => "Hacker News",
        }
    }

    /// The name a source that points to others goes by for short.
    pub fn short(self) -> &'static str {
        match self {
            Self::ThreeQuarks => "3QD",
            Self::ArtsLetters => "A&L Daily",
            Self::Typewriter => "TETW",
            Self::HackerNews => "HN",
            _ => self.title(),
        }
    }

    /// What an archive holds, for a reader who does not know it; nothing for any other source.
    pub fn about(self) -> &'static str {
        match self {
            Self::Typewriter => "Great essays by subject and author",
            Self::TextFiles => "Bulletin board texts, 1980 to 1995",
            Self::HackerNews => "What programmers are reading now",
            _ => "",
        }
    }

    /// What an archive's lists hold, as a reader is told it.
    pub fn pieces(self) -> &'static str {
        match self {
            Self::HackerNews => "stories",
            Self::TextFiles => "texts",
            _ => "articles",
        }
    }

    /// The feed that names the source's articles; an archive's first list.
    pub fn feed(self) -> &'static str {
        match self {
            Self::Quanta => "https://www.quantamagazine.org/feed/",
            Self::Nautilus => "https://nautil.us/feed/",
            Self::Noema => "https://www.noemamag.com/feed/",
            Self::Aeon => "https://aeon.co/feed.rss",
            Self::NPlusOne => "https://www.nplusonemag.com/feed/",
            Self::ThreeQuarks => "https://3quarksdaily.com/feed",
            Self::ArtsLetters => "https://www.aldaily.com/feed/",
            Self::Typewriter => "https://tetw.org/menu",
            Self::TextFiles => "http://textfiles.com/directory.html",
            Self::HackerNews => "https://news.ycombinator.com/",
        }
    }

    /// The source a page belongs to, by its site.
    pub fn of_page(page: &Url) -> Option<Self> {
        let host = |source: &Self| source.feed().split('/').nth(2).unwrap_or_default();
        Self::ALL.into_iter().find(|source| http::site(host(source)) == page.site())
    }

    /// The source that the page of an address belongs to.
    pub fn of_address(address: &str) -> Option<Self> {
        Self::of_page(&Url::parse(address)?)
    }

    /// Whether the titles the source gives are the articles' own, rather than what it says of them.
    pub fn has_titles(self) -> bool {
        self != Self::ArtsLetters
    }

    /// Where an item of the source's feed has its article; none where it has none, as a poem or a film that is shown has not.
    pub fn lead(self, item: &Item) -> Option<Lead> {
        match self {
            Self::ThreeQuarks if item.categories.iter().any(|category| category == OWN_ESSAYS) => {
                Some(Lead::Own(item.link.clone()))
            }
            Self::ThreeQuarks => onward(&item.content).map(Lead::Pick),
            Self::NPlusOne if NOTICES.iter().any(|notices| item.link.contains(notices)) => None,
            _ if self.kind() == Kind::Magazine => Some(Lead::Own(item.link.clone())),
            _ => Some(Lead::Pick(item.link.clone())),
        }
    }
}

/// The site that has papers, the folders in which it has a paper's abstract, its print and its text, and the ending its prints may have.
const PAPERS: &str = "arxiv.org";
const FOLDERS: [&str; 3] = ["/abs/", "/pdf/", "/html/"];
const TEXT_FOLDER: &str = "/html/";
const PRINT: &str = ".pdf";

/// The number of the paper an address leads to, without the version it may name.
fn paper(url: &Url) -> Option<&str> {
    let path = url.pathname();
    let number = FOLDERS.iter().find_map(|folder| path.strip_prefix(folder)).filter(|_| url.site() == PAPERS)?;
    let number = number.strip_suffix(PRINT).unwrap_or(number).trim_end_matches('/');
    let is_version = |version: &str| !version.is_empty() && version.bytes().all(|digit| digit.is_ascii_digit());
    let number =
        number.rsplit_once('v').filter(|(_, version)| is_version(version)).map_or(number, |(number, _)| number);
    (!number.is_empty()).then_some(number)
}

pub fn is_paper(url: &Url) -> bool {
    paper(url).is_some()
}

/// An address over HTTPS, but for one that names a port of its own and for textfiles.com, which answers in the clear alone.
pub fn secured(url: Url) -> Url {
    if Source::of_page(&url) == Some(Source::TextFiles) { url } else { url.secured() }
}

/// An address in the form it is asked for: secured, and a paper's as that of its text, whichever of its pages is named.
pub fn reached(url: Url) -> Url {
    let path = paper(&url).map(|number| [TEXT_FOLDER, number].concat());
    Url { path: path.unwrap_or_else(|| url.path.clone()), ..secured(url) }
}

/// The key of the page an address is asked for at; nothing where it is no address.
pub fn key(address: &str) -> String {
    Url::parse(address).map(|url| reached(url).key()).unwrap_or_default()
}

/// Who wrote what a digest quotes, and where it appeared, where the first paragraph of its item says so: `A. Writer in Time:`.
pub fn credit(item: &Item) -> Option<(String, String)> {
    let (first, _) = item.content.split_once("</p>")?;
    let told = html::text(first);
    let told = told.strip_suffix(':')?;
    let (author, publication) = [" in ", " at "].iter().filter_map(|between| told.split_once(between)).min()?;
    Some((author.into(), publication.into()))
}

/// The address of the last link of a fragment whose text sends the reader onward.
fn onward(fragment: &str) -> Option<String> {
    let (mut address, mut found) = (None, None);
    for token in html::tokens(fragment) {
        match token {
            Token::Open { name, attributes } if name.eq_ignore_ascii_case("a") => {
                address = html::attribute(attributes, "href");
            }
            Token::Text(text) if text.trim_start().starts_with(ONWARD) => found = address.take().or(found),
            Token::Close(name) if name.eq_ignore_ascii_case("a") => address = None,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feed_is_a_secure_address() {
        for source in Source::ALL {
            let url = Url::parse(source.feed()).expect("an address");
            assert_eq!(url.is_secure, source != Source::TextFiles, "{}: one site alone has no HTTPS", source.title());
            assert_eq!(reached(url.clone()), url, "and is asked as it is named");
            assert_eq!(source.about().is_empty(), source.kind() != Kind::Archive, "an archive says what it holds");
        }
        let plain = Url::parse("http://example.org/a").expect("an address");
        assert!(reached(plain).is_secure, "any other page is asked over HTTPS");
        let odd = Url::parse("http://example.org:8080/a").expect("an address");
        assert_eq!(reached(odd.clone()), odd, "but where its address names a port that has none");
    }

    #[test]
    fn papers_are_asked_for_whole() {
        let asked = |address: &str| key(address);
        for address in [
            "https://arxiv.org/abs/2612.23815",
            "http://www.arxiv.org/pdf/2612.23815v2.pdf",
            "https://arxiv.org/pdf/2612.23815?download=1",
            "https://arxiv.org/html/2612.23815v1",
        ] {
            assert_eq!(asked(address), "arxiv.org/html/2612.23815", "{address}");
        }
        assert_eq!(asked("https://arxiv.org/abs/cs/0112017"), "arxiv.org/html/cs/0112017");
        assert_eq!(asked("https://arxiv.org/list/cs.OS"), "arxiv.org/list/cs.OS", "another page of the site");
        assert_eq!(asked("https://example.org/abs/1v2"), "example.org/abs/1v2", "or of another");
    }

    #[test]
    fn sources_by_name_and_by_page() {
        for source in Source::ALL {
            assert_eq!(Source::of_name(source.name()), Some(source));
            assert_eq!(Source::of_address(source.feed()), Some(source));
        }
        let unnamed = Source::of_address("https://nplusonemag.com/issue-54/reviews/a/");
        assert_eq!(unnamed, Some(Source::NPlusOne), "without its www.");
        assert_eq!(Source::of_address("https://example.org/a"), None, "a page of nobody's here");
    }

    #[test]
    fn items_lead_to_their_articles() {
        let item = |category: &str, content: &str| Item {
            link: "https://3quarksdaily.com/a.html".into(),
            content: content.into(),
            categories: [String::from(category)].into(),
            ..Item::default()
        };
        let quoted = item(
            "Recommended Reading",
            "<p>A. Writer in <em>Time</em>:</p><p>Quoted, with <a href=\"https://example.org/aside\">a link</a>.</p><p>More <a href=\"https://time.com/a?x=1&amp;y=2\">here</a>.</p>",
        );
        assert_eq!(
            Source::ThreeQuarks.lead(&quoted),
            Some(Lead::Pick("https://time.com/a?x=1&y=2".into())),
            "the article that is quoted"
        );
        assert_eq!(credit(&quoted), Some(("A. Writer".into(), "Time".into())), "with who wrote it, and where");
        let film = item("Recommended Reading", "<iframe src=\"https://example.org/film\"></iframe>");
        assert_eq!(Source::ThreeQuarks.lead(&film), None, "a film has no article");
        let loose = item("Recommended Reading", "<p>Snow has a dozen words in the north.</p>");
        assert_eq!((credit(&film), credit(&loose)), (None, None), "another paragraph credits nobody");
        let essay = item("Monday Magazine", "<p>Look <a href=\"https://example.org/b\">here</a>.</p>");
        let own = Some(Lead::Own("https://3quarksdaily.com/a.html".into()));
        assert_eq!(Source::ThreeQuarks.lead(&essay), own, "an essay of its own");
        assert_eq!(Source::Aeon.lead(&essay), own, "as a magazine's articles are");
        let notice =
            Item { link: "https://www.nplusonemag.com/online-only/events/a-reading/".into(), ..Item::default() };
        assert_eq!(Source::NPlusOne.lead(&notice), None, "the date of a reading is no article");
        assert_eq!(
            Source::ArtsLetters.lead(&essay),
            Some(Lead::Pick("https://3quarksdaily.com/a.html".into())),
            "a digest's links lead to others"
        );
    }
}
