mod hackernews;
mod textfiles;
mod typewriter;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::base::text;
use crate::domain::edition::Feeds;
use crate::domain::sources::{self, Source};
use crate::net::http::Url;

/// The directory in the home that keeps the shelves that were looked at.
pub const DIRECTORY: &str = "state/archive";
/// The endings of files that are no page and no text: documents, pictures, sounds, programs, packed files, and the pages around the lists of textfiles.com.
const UNREADABLE: [&str; 17] = [
    ".pdf", ".html", ".gif", ".jpg", ".jpeg", ".png", ".mp3", ".mp4", ".wav", ".exe", ".com", ".zip", ".gz", ".tar",
    ".arc", ".lzh", ".iso",
];
const PAGE: &str = ".html";
/// What a line's file says of one that leads to a further shelf.
const SHELF: &str = "shelf";
const FIELD: char = '\t';

/// A line of a shelf: a piece, or a further shelf.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The name of the group it is the first line of.
    pub group: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub is_shelf: bool,
    /// When it appeared, as `yyyy-mm-dd` or as much of that as its list tells.
    pub published: String,
    /// How long it is, or how much it is talked of, as a reader is told it.
    pub length: String,
    /// What its list says of it.
    pub said: String,
}

impl Line {
    /// The key of the address its piece is asked for at.
    pub fn key(&self) -> String {
        Url::parse(&self.url).map(|url| sources::reached(url).key()).unwrap_or_default()
    }

    /// Whether it is a piece of somebody else's, of which only its page tells whether it can be read; a text and a thread of the archive's own can.
    pub fn is_story(&self) -> bool {
        let owner = Url::parse(&self.url).and_then(|url| Source::of_page(&url));
        !self.is_shelf && !matches!(owner, Some(Source::TextFiles | Source::HackerNews))
    }

    /// What is told of its piece over its title and beneath it, before it is here.
    pub fn facts(&self) -> ([String; 2], [String; 2]) {
        ([self.place(), self.published.clone()], [self.author.clone(), self.length.clone()])
    }

    /// Where its piece appeared, as a reader is told it: the source whose page it is, or else the site.
    pub fn place(&self) -> String {
        let Some(url) = Url::parse(&self.url) else { return String::new() };
        Source::of_page(&url).map_or_else(|| url.site().into(), |source| source.title().into())
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split(FIELD).map(String::from);
        let (group, title, author, url) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
        let mut further = || fields.next().unwrap_or_default();
        let is_shelf = further() == SHELF;
        Some(Self { group, title, author, url, is_shelf, published: further(), length: further(), said: further() })
    }

    fn write(&self) -> String {
        let Self { group, title, author, url, is_shelf, published, length, said } = self;
        let kind = if *is_shelf { SHELF } else { "" };
        let fields = [group, title, author, url, kind, published, length, said].map(|field| field.replace(FIELD, " "));
        fields.join("\t") + "\n"
    }
}

/// Whether an address leads to a page or a text rather than to another file; the address of a whole site ends in no file's name, and the print of a paper stands for its text.
fn is_readable(url: &str) -> bool {
    if Url::parse(url).is_some_and(|url| sources::is_paper(&url)) {
        return true;
    }
    let path = url.split_once("://").map_or(url, |(_, rest)| rest.split_once('/').map_or("", |(_, path)| path));
    let is_whole = url.contains("://");
    let path = path.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    !UNREADABLE.iter().any(|ending| path.ends_with(ending) && !(is_whole && *ending == PAGE))
}

/// A list of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    /// When the archive was asked for it, in seconds of UTC; 0 where that is not known.
    pub fetched: i64,
    pub lines: Vec<Line>,
}

impl Shelf {
    /// The list of an archive's page, from its address and the moment it came.
    pub fn of_page(url: &Url, page: &str, fetched: i64) -> Self {
        let lines = match Source::of_page(url) {
            Some(Source::TextFiles) => textfiles::lines(url, page),
            Some(Source::HackerNews) => hackernews::lines(url, page),
            _ => typewriter::lines(page),
        };
        Self { fetched, lines }
    }

    /// The list of an address that no page holds but the archive's own order gives; none where its page does.
    pub fn known(url: &str) -> Option<Self> {
        (url == Source::HackerNews.feed()).then(|| Self { fetched: 0, lines: hackernews::lists() })
    }

    /// The stories that are not dealt with yet, for the source whose list it is.
    pub fn open<'a>(&'a self, source: Source, feeds: &'a Feeds) -> impl Iterator<Item = &'a Line> {
        self.lines.iter().filter(move |line| line.is_story() && !feeds.is_settled(source, line))
    }

    /// Reads a shelf's file; a line that is not one of it is left out.
    pub fn parse(file: &str) -> Self {
        let fetched = file.lines().next().and_then(|line| line.parse().ok()).unwrap_or(0);
        Self { fetched, lines: file.lines().filter_map(Line::parse).collect() }
    }

    /// The shelf's file: the moment it came, then a line each, the fields between tabs.
    pub fn write(&self) -> String {
        [format!("{}\n", self.fetched)].into_iter().chain(self.lines.iter().map(Line::write)).collect()
    }
}

fn source(url: &str) -> Option<Source> {
    Url::parse(url).and_then(|url| Source::of_page(&url))
}

/// Whether the list of an address is another every hour, so that the one that is kept only stands in for it.
pub fn is_live(url: &str) -> bool {
    source(url) == Some(Source::HackerNews)
}

/// The path from the home at which the shelf of an address is kept.
pub fn path(url: &str) -> String {
    format!("{DIRECTORY}/{}", text::slug(&Url::parse(url).map_or(String::new(), |url| url.key())))
}

/// The name of the shelf a line leads to: the line's, but as its path writes it where the line only says that there is more.
pub fn title(line: &Line) -> String {
    if source(&line.url) != Some(Source::Typewriter) {
        return line.title.clone();
    }
    let path = Url::parse(&line.url).map_or(String::new(), |url| url.path);
    path.split(['/', '_']).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_round_trip() {
        let line = Line {
            group: "Time".into(),
            title: "The Long Second".into(),
            author: "A. Writer".into(),
            url: "https://www.example.org/a".into(),
            published: "1984-01-15".into(),
            length: "about 3500 words".into(),
            said: "One\tof many.".into(),
            ..Line::default()
        };
        let further =
            Line { title: "More".into(), url: "https://tetw.org/More".into(), is_shelf: true, ..Line::default() };
        let shelf = Shelf { fetched: 1_797_352_861, lines: vec![line.clone(), further] };
        let read = Shelf::parse(&shelf.write());
        assert_eq!(read.fetched, shelf.fetched);
        assert_eq!(read.lines[0], Line { said: "One of many.".into(), ..line.clone() }, "a tab would part fields");
        assert_eq!(read.lines[1], shelf.lines[1]);
        assert_eq!(Shelf::parse("not a line\n"), Shelf::default(), "another line is none");
        assert_eq!(Shelf::parse("\tA\t\thttps://example.org/a").lines.len(), 1, "what a line ends before is empty");
        assert_eq!((line.place().as_str(), line.key().as_str()), ("example.org", "example.org/a"));
    }

    #[test]
    fn shelves_are_named_and_kept_apart() {
        let shelf = |name: &str, url: &str| {
            (title(&Line { title: name.into(), url: url.into(), ..Line::default() }), path(url))
        };
        assert_eq!(
            shelf("20 more articles", "https://tetw.org/Climate_Change_"),
            ("Climate Change".into(), "state/archive/tetw-org-climate-change".into())
        );
        assert_eq!(
            shelf("The Solar Realms", "http://textfiles.com/stories/SRE/"),
            ("The Solar Realms".into(), "state/archive/textfiles-com-stories-sre".into())
        );
        assert!(is_live("https://news.ycombinator.com/best") && !is_live("https://tetw.org/menu"));
        let lists = Shelf::known(Source::HackerNews.feed()).expect("the lists there are");
        assert!(lists.lines.iter().all(|line| line.is_shelf));
        assert_eq!(Shelf::known(Source::TextFiles.feed()), None, "which the page of any other holds");
    }

    #[test]
    fn files_that_are_read() {
        let texts = ["https://example.org", "https://example.com", "https://a.org/b.html", "story.txt", "wrt", "a.hum"];
        for url in texts.into_iter().chain(["https://arxiv.org/pdf/2612.23815v2.pdf"]) {
            assert!(is_readable(url), "{url}");
        }
        for url in ["https://a.org/b.PDF?x=1", "disclaimer.html", "list.zip", "a.gif"] {
            assert!(!is_readable(url), "{url}");
        }
    }

    #[test]
    fn stories_are_what_their_pages_tell_of() {
        let line = |url: &str| Line { url: url.into(), is_shelf: url.contains("tetw.org"), ..Line::default() };
        assert!(line("https://example.org/a").is_story());
        for url in ["http://textfiles.com/a.txt", "https://news.ycombinator.com/item?id=1", "https://tetw.org/Life"] {
            assert!(!line(url).is_story(), "{url} is known to open");
        }
    }
}
