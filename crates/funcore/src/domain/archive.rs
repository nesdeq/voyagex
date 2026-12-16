mod hackernews;
mod textfiles;
mod typewriter;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::base::text;
use crate::domain::sources::Source;
use crate::domain::work::{NO_NETWORK, Outcome, Step, Work};
use crate::net::http::{Response, Url};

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
const OK: u16 = 200;
const NO_LIST: &str = "The archive\u{2019}s page holds no list.";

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
    /// The key of its address.
    pub fn key(&self) -> String {
        Url::parse(&self.url).map(|url| url.key()).unwrap_or_default()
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

/// Whether an address leads to a page or a text rather than to another file; the address of a whole site ends in no file's name.
fn is_readable(url: &str) -> bool {
    let path = url.split_once("://").map_or(url, |(_, rest)| rest.split_once('/').map_or("", |(_, path)| path));
    let is_whole = url.contains("://");
    let path = path.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    !UNREADABLE.iter().any(|ending| path.ends_with(ending) && !(is_whole && *ending == PAGE))
}

/// A list of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    pub lines: Vec<Line>,
}

impl Shelf {
    /// The list of an archive's page, from its address.
    fn of_page(url: &Url, page: &str) -> Self {
        let lines = match Source::of_page(url) {
            Some(Source::TextFiles) => textfiles::lines(url, page),
            Some(Source::HackerNews) => hackernews::lines(url, page),
            _ => typewriter::lines(page),
        };
        Self { lines }
    }

    /// The list of an address that no page holds but the archive's own order gives; none where its page does.
    pub fn known(url: &str) -> Option<Self> {
        (url == Source::HackerNews.feed()).then(|| Self { lines: hackernews::lists() })
    }

    /// Reads a shelf's file; a line that is not one of it is left out.
    pub fn parse(file: &str) -> Self {
        Self { lines: file.lines().filter_map(Line::parse).collect() }
    }

    /// The shelf's file: a line each, the fields between tabs.
    pub fn write(&self) -> String {
        self.lines.iter().map(Line::write).collect()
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

/// A shelf being asked for: a state machine that asks for one effect at a time.
pub struct Look {
    url: String,
    /// The shelf's file, or why there is none.
    found: Result<String, String>,
}

impl Look {
    pub fn new(url: &str) -> Self {
        Self { url: url.into(), found: Err(NO_NETWORK.into()) }
    }

    fn read(&self, response: Option<&Response>) -> Result<String, String> {
        let url = Url::parse(&self.url);
        let archive = url.as_ref().and_then(Source::of_page).map_or("The archive", Source::title);
        match (response, url) {
            (Some(response), Some(url)) if response.status == OK => {
                let shelf = Shelf::of_page(&url, &text::decode(&response.body));
                if shelf.lines.is_empty() { Err(NO_LIST.into()) } else { Ok(shelf.write()) }
            }
            (Some(response), _) => Err(format!("{archive} answered {}.", response.status)),
            (None, _) => Err(format!("{archive} did not answer.")),
        }
    }
}

impl Work for Look {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match (outcome, Url::parse(&self.url)) {
            (Outcome::Begun, _) => vec![Step::Log(format!("archive: {}", self.url)), Step::Join],
            (Outcome::Joined(true), Some(url)) => vec![Step::Get { url, headers: Vec::new() }],
            (Outcome::Got(response), _) => {
                self.found = self.read(response);
                let kept =
                    self.found.iter().map(|file| Step::Write { path: path(&self.url), bytes: file.clone().into() });
                kept.chain([Step::Leave]).collect()
            }
            (Outcome::Unsent, _) => self.step(Outcome::Got(None)),
            (Outcome::Left { .. }, _) => {
                let found = core::mem::replace(&mut self.found, Err(NO_NETWORK.into()));
                let told =
                    found.as_ref().map_or_else(|cause| cause.clone(), |file| format!("{} lines", file.lines().count()));
                vec![Step::Log(format!("archive: {told}")), Step::Done(found)]
            }
            _ => vec![Step::Leave],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<div id=\"containerone\"><h4><a href=\"https://aeon.co/essays/a\">The Long Second<br>by A. Writer</a></h4><h3><a href=\"https://tetw.org/Life\">Life</a></h3></div>";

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
        let shelf = Shelf { lines: vec![line.clone(), further] };
        let read = Shelf::parse(&shelf.write());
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
        for url in ["https://example.org", "https://example.com", "https://a.org/b.html", "story.txt", "wrt", "a.hum"] {
            assert!(is_readable(url), "{url}");
        }
        for url in ["https://a.org/b.PDF?x=1", "disclaimer.html", "list.zip", "a.gif"] {
            assert!(!is_readable(url), "{url}");
        }
    }

    #[test]
    fn shelf_is_asked_for_and_kept() {
        let mut look = Look::new("https://tetw.org/Clocks");
        assert_eq!(look.step(Outcome::Begun).last(), Some(&Step::Join));
        let asked = look.step(Outcome::Joined(true));
        assert!(matches!(asked.as_slice(), [Step::Get { url, .. }] if url.path == "/Clocks"), "{asked:?}");
        let answered = Response { status: 200, headers: Vec::new(), body: PAGE.into() };
        let steps = look.step(Outcome::Got(Some(&answered)));
        let file = Shelf { lines: typewriter::lines(PAGE) }.write();
        assert_eq!(file.lines().count(), 2);
        let kept = Step::Write { path: "state/archive/tetw-org-clocks".into(), bytes: file.clone().into_bytes() };
        assert_eq!(steps, [kept, Step::Leave]);
        assert_eq!(look.step(Outcome::Left { now: 0 }).last(), Some(&Step::Done(Ok(file))), "the list itself");
    }

    #[test]
    fn why_there_is_no_shelf() {
        let ended = |outcomes: &[Outcome]| {
            let mut look = Look::new("http://textfiles.com/humor/");
            outcomes.iter().for_each(|outcome| drop(look.step(*outcome)));
            look.step(Outcome::Left { now: 0 }).pop()
        };
        let why = |cause: &str| Some(Step::Done(Err(cause.into())));
        let answer = |status: u16| Response { status, headers: Vec::new(), body: b"<p>Nothing.</p>".to_vec() };
        assert_eq!(ended(&[Outcome::Joined(false)]), why(NO_NETWORK));
        assert_eq!(ended(&[Outcome::Got(Some(&answer(200)))]), why(NO_LIST), "a page of another form");
        assert_eq!(ended(&[Outcome::Got(Some(&answer(404)))]), why("textfiles.com answered 404."));
        assert_eq!(ended(&[Outcome::Unsent]), why("textfiles.com did not answer."));
    }
}
