use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::base::time::{self, Zone};
use crate::base::{lines, text};
use crate::domain::archive::Line;
use crate::domain::library::{self, Article, Index};
use crate::domain::reader::{self, Extract};
use crate::domain::settings::Settings;
use crate::domain::sources::{self, Kind, Lead, Source};
use crate::domain::work::{NO_NETWORK, Outcome, Step, Work};
use crate::format::rss::{self, Item};
use crate::net::http::{Response, Url};

/// The paths in the home of what the feeds last answered with, and of what the last fetch did.
pub const FEEDS: &str = "state/feeds";
pub const LAST: &str = "state/edition";
/// How many times an address may send a request on to another: what RFC 2068 advised clients to follow.
const MOST_REDIRECTS: usize = 5;
const OK: u16 = 200;
const NOT_MODIFIED: u16 = 304;
const FEED: &str = "feed";
const ETAG: &str = "etag";
const MODIFIED: &str = "modified";
const FETCHED: &str = "fetched";
const GUID: &str = "guid";
const PICK: &str = "pick";
const KEPT: &str = "kept";
const FAILED: &str = "failed";
const CLOSED: &str = "closed";
/// The type servers tell a file of plain text by.
const PLAIN: &str = "text/plain";

/// Whether a status refuses a page for good: every client's error but a server's want of time or of patience.
fn is_refusal(status: u16) -> bool {
    (400..500).contains(&status) && ![408, 429].contains(&status)
}

/// What the last fetch that reached a network did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edition {
    /// When it ended, in seconds of UTC; 0 before the first.
    pub fetched: i64,
    /// The articles it kept, the requests that failed, and the picks whose articles are closed to the Kindle.
    pub kept: usize,
    pub failed: usize,
    pub closed: usize,
}

impl Edition {
    pub fn parse(file: &str) -> Self {
        let value = |key: &str| lines::pairs(file).find(|(name, _)| *name == key).map_or("", |(_, value)| value);
        Self {
            fetched: value(FETCHED).parse().unwrap_or(0),
            kept: value(KEPT).parse().unwrap_or(0),
            failed: value(FAILED).parse().unwrap_or(0),
            closed: value(CLOSED).parse().unwrap_or(0),
        }
    }

    pub fn write(&self) -> String {
        let Self { fetched, kept, failed, closed } = self;
        format!("{FETCHED} {fetched}\n{KEPT} {kept}\n{FAILED} {failed}\n{CLOSED} {closed}\n")
    }

    /// Whether the time of day of the edition has come since this one, on the clocks of a zone.
    pub fn is_due(&self, zone: &Zone, now: i64, (hour, minute): (i64, i64)) -> bool {
        self.fetched < zone.last(now, hour, minute)
    }
}

/// What a feed last answered with and when, and the items of it that are dealt with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub url: String,
    etag: String,
    modified: String,
    /// When it last answered, in seconds of UTC; 0 where it never did.
    pub fetched: i64,
    /// The items whose articles are kept or whose pages hold none.
    guids: Vec<String>,
    /// The articles it picked of others: the key of each, and that of the address it gives for it.
    picks: Vec<(String, String)>,
}

/// The feeds' file: for each feed a `feed` line, then what is kept of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Feeds(pub Vec<Kept>);

impl Feeds {
    pub fn parse(file: &str) -> Self {
        let mut feeds: Vec<Kept> = Vec::new();
        for (key, value) in lines::pairs(file) {
            match (key, feeds.last_mut()) {
                (FEED, _) => feeds.push(Kept { url: value.into(), ..Kept::default() }),
                (ETAG, Some(feed)) => feed.etag = value.into(),
                (MODIFIED, Some(feed)) => feed.modified = value.into(),
                (FETCHED, Some(feed)) => feed.fetched = value.parse().unwrap_or(0),
                (GUID, Some(feed)) => feed.guids.push(value.into()),
                (PICK, Some(feed)) => {
                    feed.picks.extend(value.split_once(' ').map(|(key, given)| (key.into(), given.into())));
                }
                _ => {}
            }
        }
        Self(feeds)
    }

    fn write(&self) -> String {
        let mut file = String::new();
        for feed in &self.0 {
            file += &format!("{FEED} {}\n", feed.url);
            for (key, value) in [(ETAG, &feed.etag), (MODIFIED, &feed.modified)] {
                if !value.is_empty() {
                    file += &format!("{key} {value}\n");
                }
            }
            if feed.fetched != 0 {
                file += &format!("{FETCHED} {}\n", feed.fetched);
            }
            file.extend(feed.guids.iter().map(|guid| format!("{GUID} {guid}\n")));
            file.extend(feed.picks.iter().map(|(key, given)| format!("{PICK} {key} {given}\n")));
        }
        file
    }

    /// The sources that picked the article of a key.
    pub fn pickers(&self, key: &str) -> Vec<Source> {
        let has_picked = |source: &Source| {
            self.0.iter().any(|feed| feed.url == source.feed() && feed.picks.iter().any(|(picked, _)| picked == key))
        };
        Source::ALL.into_iter().filter(has_picked).collect()
    }

    /// The key of the article an address leads to, from the address's own: the one it was seen to lead to, or itself.
    pub fn article<'a>(&'a self, given: &'a str) -> &'a str {
        let picks = self.0.iter().flat_map(|feed| &feed.picks);
        picks.into_iter().find(|(_, known)| known == given).map_or(given, |(key, _)| key)
    }

    fn of(&mut self, url: &str) -> &mut Kept {
        let at = self.0.iter().position(|feed| feed.url == url).unwrap_or_else(|| {
            self.0.push(Kept { url: url.into(), ..Kept::default() });
            self.0.len() - 1
        });
        &mut self.0[at]
    }
}

/// An article that is asked for: who names it, what is said of it there, and whether it is somebody else's.
struct Piece {
    source: Source,
    item: Item,
    publication: String,
    /// When it appeared, where that is said of it there.
    published: String,
    is_pick: bool,
}

/// An article whose page is read, at the address it has there, and whose lead image is still to come.
struct Draft {
    piece: Box<Piece>,
    url: Url,
    extract: Extract,
}

/// What is asked of an address.
enum Job {
    Feed(Source),
    Page(Box<Piece>),
    Image(Box<Draft>),
}

impl Job {
    fn source(&self) -> Source {
        match self {
            Self::Feed(source) => *source,
            Self::Page(piece) => piece.source,
            Self::Image(draft) => draft.piece.source,
        }
    }
}

/// A fetch of an edition or of one piece: a state machine that asks for one effect at a time.
pub struct Fetch {
    feeds: Feeds,
    zone: Zone,
    /// The width of the panel the lead images are made ready for.
    width: usize,
    /// The keys of the articles the library holds.
    held: Vec<String>,
    now: i64,
    has_joined: bool,
    waiting: VecDeque<(Job, Url)>,
    /// What is being got, the address it has reached, and how often it was sent on.
    getting: Option<(Job, Url, usize)>,
    edition: Edition,
    /// For a fetch of one piece: the key of its article, or why there is none.
    asked: Option<Result<String, String>>,
}

impl Fetch {
    /// A fetch of every feed, from the feeds' file, the settings' file and the index, for a panel of a width.
    pub fn new(feeds: &str, settings: &str, index: &str, width: usize) -> Self {
        let sources = Source::ALL.into_iter().filter(|source| source.kind() != Kind::Archive);
        let jobs = sources.filter_map(|source| Some((Job::Feed(source), Url::parse(source.feed())?)));
        Self {
            feeds: Feeds::parse(feeds),
            zone: Settings::parse(settings).zone(),
            width,
            held: Index::parse(index).entries.into_iter().map(|entry| entry.key).collect(),
            now: 0,
            has_joined: false,
            waiting: jobs.collect(),
            getting: None,
            edition: Edition::default(),
            asked: None,
        }
    }

    /// A fetch of one piece of an archive, from the same.
    pub fn piece(source: Source, line: &Line, feeds: &str, settings: &str, index: &str, width: usize) -> Self {
        let item = Item {
            title: line.title.clone(),
            author: line.author.clone(),
            link: line.url.clone(),
            guid: line.url.clone(),
            ..Item::default()
        };
        let piece =
            Piece { source, item, publication: String::new(), published: line.published.clone(), is_pick: true };
        let waiting = Url::parse(&line.url).map(|url| (Job::Page(Box::new(piece)), sources::reached(url)));
        Self {
            waiting: waiting.into_iter().collect(),
            asked: Some(Err(NO_NETWORK.into())),
            ..Self::new(feeds, settings, index, width)
        }
    }
}

impl Work for Fetch {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Begun => vec![Step::Log("fetch begins".into()), Step::Join],
            Outcome::Joined(false) => vec![Step::Log("fetch: no network".into()), Step::Leave],
            Outcome::Joined(true) => {
                self.has_joined = true;
                vec![Step::Clock]
            }
            Outcome::ClockSet { is_set, now } => {
                self.now = now;
                let mut steps = vec![Step::Log(format!("fetch: clock {}", if is_set { "set" } else { "not set" }))];
                steps.extend(self.next());
                steps
            }
            Outcome::Got(response) => {
                let Some((job, url, hops)) = self.getting.take() else { return self.next() };
                let onward = response.and_then(|response| response.redirect(&url));
                if let Some(to) = onward.filter(|to| (to.is_secure || !url.is_secure) && hops < MOST_REDIRECTS) {
                    let step = self.get(&job, &to);
                    self.getting = Some((job, to, hops + 1));
                    return vec![step];
                }
                let mut steps = self.got(job, &url, response);
                steps.extend(self.next());
                steps
            }
            Outcome::Unsent => self.step(Outcome::Got(None)),
            Outcome::Scanned(_) => vec![Step::Leave],
            Outcome::Left { now } => {
                let mut steps = vec![Step::Write { path: FEEDS.into(), bytes: self.feeds.write().into_bytes() }];
                if self.has_joined && self.asked.is_none() {
                    let edition = Edition { fetched: now, ..self.edition };
                    steps.push(Step::Write { path: LAST.into(), bytes: edition.write().into_bytes() });
                }
                let Edition { kept, failed, closed, .. } = self.edition;
                steps.push(Step::Log(format!("fetch ends: {kept} kept, {failed} failed, {closed} closed")));
                let fetched = if self.has_joined { Ok(String::new()) } else { Err(NO_NETWORK.into()) };
                steps.push(Step::Done(self.asked.take().unwrap_or(fetched)));
                steps
            }
        }
    }
}

impl Fetch {
    /// The step that gets an address for a job; a feed is asked only for what is newer than what it last answered with.
    fn get(&mut self, job: &Job, url: &Url) -> Step {
        let mut headers = Vec::new();
        if let Job::Feed(source) = job {
            let kept = self.feeds.of(source.feed());
            for (name, value) in [("If-None-Match", &kept.etag), ("If-Modified-Since", &kept.modified)] {
                if !value.is_empty() {
                    headers.push((name.into(), value.clone()));
                }
            }
        }
        Step::Get { url: url.clone(), headers }
    }

    /// The step that gets what waits next, past the pieces the library holds; once nothing waits, the network is left.
    fn next(&mut self) -> Vec<Step> {
        let mut steps = Vec::new();
        while let Some((job, url)) = self.waiting.pop_front() {
            if let Job::Page(piece) = &job
                && let Some(key) = self.holds(self.feeds.article(&url.key()))
            {
                steps.push(Step::Log(format!("fetch: {url} is kept")));
                self.settle(piece, Some(key));
                continue;
            }
            steps.push(self.get(&job, &url));
            self.getting = Some((job, url, 0));
            return steps;
        }
        steps.push(Step::Leave);
        steps
    }

    /// The key itself where the library holds its article.
    fn holds(&self, key: &str) -> Option<String> {
        self.held.iter().find(|held| *held == key).cloned()
    }

    /// Notes that a piece is dealt with and not asked for again: its article is the one of this key, or there is none.
    fn settle(&mut self, piece: &Piece, key: Option<String>) {
        let feed = self.feeds.of(piece.source.feed());
        if !feed.guids.contains(&piece.item.guid) {
            feed.guids.push(piece.item.guid.clone());
        }
        match key {
            Some(key) => {
                let given = Url::parse(&piece.item.link).map(|url| url.key()).unwrap_or_default();
                let pick = (key.clone(), given);
                if piece.is_pick && !feed.picks.contains(&pick) {
                    feed.picks.push(pick);
                }
                self.asked.iter_mut().for_each(|asked| *asked = Ok(key.clone()));
            }
            None => self.edition.closed += usize::from(piece.is_pick),
        }
    }

    /// The piece an item of a feed leads to with the address of its page; an item that leads nowhere is settled.
    fn lead(&mut self, source: Source, item: Item) -> Option<(Job, Url)> {
        let (link, is_pick) = match source.lead(&item) {
            Some(Lead::Own(link)) => (link, false),
            Some(Lead::Pick(link)) => (link, true),
            None => (String::new(), false),
        };
        let url = Url::parse(&link).map(sources::reached);
        // The author a feed names of a pick is who picked it.
        let (author, publication) = match is_pick {
            true => sources::credit(&item).unwrap_or_default(),
            false => (item.author, String::new()),
        };
        let title = if source.has_titles() { item.title } else { String::new() };
        let item = Item { title, author, link, ..item };
        let piece = Piece { source, item, publication, published: String::new(), is_pick };
        if url.is_none() {
            self.settle(&piece, None);
        }
        Some((Job::Page(Box::new(piece)), url?))
    }

    /// What an answer makes of its job.
    fn got(&mut self, job: Job, url: &Url, response: Option<&Response>) -> Vec<Step> {
        let status = response.map(|response| response.status);
        let text = || response.map(|response| text::decode(&response.body)).unwrap_or_default();
        match (job, response.filter(|response| response.status == OK)) {
            (Job::Feed(source), _) if status == Some(NOT_MODIFIED) => {
                self.feeds.of(source.feed()).fetched = self.now;
                vec![Step::Log(format!("fetch: {url} unchanged"))]
            }
            (Job::Feed(source), Some(response)) => {
                let mut items = rss::items(&text());
                let count = items.len();
                let header = |name: &str| response.header(name).unwrap_or_default().to_string();
                let kept = self.feeds.of(source.feed());
                (kept.etag, kept.modified, kept.fetched) = (header("ETag"), header("Last-Modified"), self.now);
                items.retain(|item| !kept.guids.contains(&item.guid));
                let told = format!("fetch: {url} {count} items, {} new", items.len());
                for item in items {
                    let page = self.lead(source, item);
                    self.waiting.extend(page);
                }
                vec![Step::Log(told)]
            }
            (Job::Page(piece), Some(page)) => {
                let owner = if piece.is_pick { Source::of_page(url) } else { Some(piece.source) };
                let is_plain = page.header("Content-Type").is_some_and(|kind| kind.starts_with(PLAIN));
                let extract = match owner {
                    Some(Source::TextFiles) => reader::plain(&text::decode_dos(&page.body)),
                    _ if is_plain => reader::plain(&text()),
                    owner => reader::extract(owner, &text()),
                };
                match extract {
                    Ok(extract) => {
                        // A page names itself by one address, however many lead to it; one that names its site's front is not believed.
                        let named = Url::parse(&extract.address).filter(|named| piece.is_pick && named.path != "/");
                        let url = named.map_or_else(|| url.clone(), Url::secured);
                        if let Some(key) = self.holds(&url.key()).filter(|_| piece.is_pick) {
                            self.settle(&piece, Some(key));
                            return vec![Step::Log(format!("fetch: {url} is kept"))];
                        }
                        let image = extract.image.as_deref().and_then(|image| url.join(image));
                        let draft = Draft { piece, url, extract };
                        match image.filter(|image| image.is_secure) {
                            Some(image) => {
                                self.waiting.push_front((Job::Image(Box::new(draft)), image));
                                Vec::new()
                            }
                            None => self.write(draft, None),
                        }
                    }
                    // A page without an article, as a video's or a paywall's, is not asked for again.
                    Err(lack) => {
                        self.settle(&piece, None);
                        self.lacks(format!("{} {lack}.", url.site()));
                        vec![Step::Log(format!("fetch: {url} {lack}"))]
                    }
                }
            }
            (Job::Image(draft), image) => {
                self.edition.failed += usize::from(image.is_none());
                let image = image
                    .map(|image| image.body.as_slice())
                    .and_then(|image| Some((library::image_ending(image)?, image, library::lead(image, self.width)?)));
                let mut steps = Vec::new();
                if image.is_none() {
                    steps.push(Step::Log(format!("fetch: {url} gave no picture")));
                }
                steps.extend(self.write(*draft, image));
                steps
            }
            (Job::Page(piece), None) if piece.is_pick && status.is_some_and(is_refusal) => {
                let status = status.unwrap_or_default();
                self.settle(&piece, None);
                self.lacks(format!("{} refused with {status}.", url.site()));
                vec![Step::Log(format!("fetch: {url} refused with {status}"))]
            }
            // A source that a failed request leaves an article of unkept is asked for its whole feed again next time.
            (job, None) => {
                self.edition.failed += 1;
                let kept = self.feeds.of(job.source().feed());
                (kept.etag, kept.modified) = (String::new(), String::new());
                let why = status.map_or("did not answer".to_string(), |status| format!("failed with {status}"));
                self.lacks(format!("{} {why}.", url.site()));
                vec![Step::Log(format!("fetch: {url} {why}"))]
            }
        }
    }

    /// Notes why the one piece that is asked for does not come.
    fn lacks(&mut self, why: String) {
        self.asked.iter_mut().for_each(|asked| *asked = Err(why.clone()));
    }

    /// The steps that write an article's file, with its lead image as it came and as it is shown where one came.
    fn write(&mut self, draft: Draft, image: Option<(&str, &[u8], Vec<u8>)>) -> Vec<Step> {
        let Draft { piece, url, extract } = draft;
        let item = &piece.item;
        let given = |told: &'_ [&String]| {
            told.iter().find(|told| !told.is_empty()).map_or(String::new(), |told| (*told).clone())
        };
        // An article of a magazine is filed under it, whoever picked it.
        let owner = Source::of_page(&url).filter(|owner| piece.is_pick && owner.kind() != Kind::Archive);
        let source = owner.unwrap_or(piece.source);
        let is_foreign = piece.is_pick && owner.is_none();
        let publication = match is_foreign {
            true => given(&[&extract.publication, &piece.publication, &url.site().into()]),
            false => String::new(),
        };
        let day = time::feed_date(&item.published).unwrap_or_else(|| self.zone.day(self.now));
        let published = match piece.is_pick {
            true => given(&[&extract.published, &piece.published, &day]),
            false => day.clone(),
        };
        let link = if piece.is_pick { url.to_string() } else { item.link.clone() };
        let mut article = Article {
            title: &given(&[&item.title, &extract.title, &item.description]),
            source: source.name(),
            publication: &publication,
            author: &given(&[&item.author, &extract.author]),
            published: &published,
            day: &day,
            url: &link,
            guid: &item.guid,
            image: None,
            body: &extract.markdown,
        };
        let (stem, path) = (article.stem(), article.path());
        let name = image.as_ref().map(|(ending, _, _)| [stem.rsplit('/').next().unwrap_or_default(), *ending].concat());
        article.image = name.as_deref();
        let mut steps = Vec::new();
        if let (Some((ending, fetched, shown)), Some(lead)) = (image, library::lead_path(&path)) {
            steps.push(Step::Write { path: [stem.as_str(), ending].concat(), bytes: fetched.to_vec() });
            steps.push(Step::Write { path: lead, bytes: shown });
        }
        steps.push(Step::Write { path, bytes: article.file().into_bytes() });
        steps.push(Step::Log(format!("fetch: {} {}", source.name(), article.title)));
        let key = Url::parse(&link).map(|url| url.key()).unwrap_or_default();
        self.edition.kept += 1;
        self.held.push(key.clone());
        self.settle(&piece, Some(key));
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::png;

    /// 2026-12-15 16:41:01 UTC.
    const NOW: i64 = 1_797_352_861;
    const AEON: &str = "https://aeon.co/feed.rss";

    fn response(head: &str, body: &[u8]) -> Response {
        Response::parse(&[format!("HTTP/1.1 {head}\r\n\r\n").as_bytes(), body].concat()).expect("a response")
    }

    fn feed(items: &[(&str, &str)]) -> String {
        let item = |(title, link): &(&str, &str)| {
            format!(
                "<item><title>{title}</title><link>{link}</link><pubDate>Mon, 14 Dec 2026 15:18:38 +0000</pubDate></item>"
            )
        };
        format!("<rss><channel>{}</channel></rss>", items.iter().map(item).collect::<String>())
    }

    /// A fetch begun and joined, with the first step that gets something.
    fn joined(mut fetch: Fetch) -> (Fetch, Vec<Step>) {
        fetch.step(Outcome::Begun);
        fetch.step(Outcome::Joined(true));
        let steps = fetch.step(Outcome::ClockSet { is_set: true, now: NOW });
        (fetch, steps)
    }

    /// A fetch of Aeon's feed alone, begun and joined, with the step that gets the feed.
    fn begun(feeds: &str) -> (Fetch, Vec<Step>) {
        of_sources(&[Source::Aeon], feeds, "")
    }

    /// The same of the feeds of these sources, for a library with this index.
    fn of_sources(sources: &[Source], feeds: &str, index: &str) -> (Fetch, Vec<Step>) {
        let mut fetch = Fetch::new(feeds, "", index, 8);
        fetch.waiting.retain(|(job, _)| matches!(job, Job::Feed(source) if sources.contains(source)));
        joined(fetch)
    }

    /// A page of a publication that is no source here, with an article of 120 words.
    fn foreign(head: &str) -> String {
        format!("<html><head>{head}</head><body><div><p>{}</p></div></body></html>", "word ".repeat(120))
    }

    /// The index of a library that holds Aeon's first piece.
    fn index() -> String {
        let entry = library::Entry {
            path: "library/aeon/2026-12-10-first.md".into(),
            source: "aeon".into(),
            key: "aeon.co/essays/first".into(),
            ..library::Entry::default()
        };
        Index { entries: vec![entry] }.write()
    }

    fn got(fetch: &mut Fetch, head: &str, body: &str) -> Vec<Step> {
        fetch.step(Outcome::Got(Some(&response(head, body.as_bytes()))))
    }

    fn gets(steps: &[Step]) -> Vec<String> {
        steps
            .iter()
            .filter_map(|step| if let Step::Get { url, .. } = step { Some(url.to_string()) } else { None })
            .collect()
    }

    fn writes(steps: &[Step]) -> Vec<&str> {
        steps
            .iter()
            .filter_map(|step| if let Step::Write { path, .. } = step { Some(path.as_str()) } else { None })
            .collect()
    }

    fn written(step: &Step) -> String {
        let Step::Write { bytes, .. } = step else { panic!("a file is written: {step:?}") };
        String::from_utf8_lossy(bytes).into_owned()
    }

    #[test]
    fn files_round_trip() {
        let file = "feed https://example.org/a\netag \"v1\"\nmodified Mon, 14 Dec 2026 15:18:38 GMT\nfetched 1797352861\nguid one\nguid two\nfeed https://www.aldaily.com/feed/\npick nymag.com/a theverge.com/b\n";
        let feeds = Feeds::parse(file);
        assert_eq!((feeds.0[0].guids.as_slice(), feeds.0[0].fetched), (&["one".into(), "two".into()][..], NOW));
        assert_eq!(feeds.write(), file, "the feeds' file reads back as what wrote it");
        assert_eq!(feeds.pickers("nymag.com/a"), [Source::ArtsLetters]);
        assert_eq!(feeds.article("theverge.com/b"), "nymag.com/a", "an address that was seen to lead to another");
        assert_eq!(feeds.article("example.org/c"), "example.org/c", "any other is its article's own");
        let edition = Edition { fetched: NOW, kept: 12, failed: 1, closed: 4 };
        assert_eq!(Edition::parse(&edition.write()), edition, "and the edition's");
        assert_eq!(Edition::parse(""), Edition::default(), "no file, no edition yet");
    }

    #[test]
    fn edition_is_due_once_its_time_has_come() {
        let (zone, morning) = (Zone::UTC, NOW - NOW % 86_400 + 6 * 3600 + 30 * 60);
        let is_due = |fetched: i64, now: i64| Edition { fetched, ..Edition::default() }.is_due(&zone, now, (6, 30));
        assert!(is_due(0, NOW), "there was none yet");
        assert!(is_due(morning - 1, NOW), "the last one came before this morning's time");
        assert!(!is_due(morning, NOW), "this morning's is in");
        assert!(!is_due(morning - 60, morning - 30), "before the time of day, yesterday's still stands");
    }

    #[test]
    fn new_items_become_articles() {
        let (mut fetch, steps) = begun("");
        assert_eq!(gets(&steps), [AEON], "the feed first, with nothing to compare it to");
        let items =
            feed(&[("First Piece", "https://aeon.co/essays/first"), ("Second Piece", "https://aeon.co/essays/second")]);
        let steps = got(&mut fetch, "200 OK\r\nETag: \"v1\"", &items);
        assert_eq!(steps[0], Step::Log(format!("fetch: {AEON} 2 items, 2 new")));
        assert_eq!(gets(&steps), ["https://aeon.co/essays/first"], "then the first new item's page");

        let page = "<meta property=\"og:image\" content=\"https://images.example.org/lead?w=9\"><div class=\"has-dropcap\"><p>The text of it.</p></div>";
        let steps = got(&mut fetch, "200 OK", page);
        assert_eq!(gets(&steps), ["https://images.example.org/lead?w=9"], "then its lead image");
        let image = png::encode(16, 2, &[40; 32]);
        let steps = fetch.step(Outcome::Got(Some(&response("200 OK", &image))));
        let stem = "library/aeon/2026-12-14-first-piece";
        assert_eq!(
            writes(&steps),
            [format!("{stem}.png"), format!("{stem}.lead.png"), format!("{stem}.md")],
            "the image as it came, the image as it is shown, and the article"
        );
        let Step::Write { bytes, .. } = &steps[1] else { panic!("the picture's file") };
        assert_eq!(png::decode(bytes), Ok((8, 1, vec![40; 8])), "made no wider than the panel");
        let file = written(&steps[2]);
        assert!(
            file.contains("image: 2026-12-14-first-piece.png\n") && file.ends_with("---\n\nThe text of it.\n"),
            "{file}"
        );
        assert_eq!(gets(&steps), ["https://aeon.co/essays/second"], "then the next page");

        let steps = got(&mut fetch, "200 OK", "<div class=\"has-dropcap\"><p>More text.</p></div>");
        assert_eq!(writes(&steps), ["library/aeon/2026-12-14-second-piece.md"], "an article without an image");
        assert_eq!(steps.last(), Some(&Step::Leave), "after the last article the network is left");
        let steps = fetch.step(Outcome::Left { now: NOW + 9 });
        let kept = format!(
            "feed {AEON}\netag \"v1\"\nfetched {NOW}\nguid https://aeon.co/essays/first\nguid https://aeon.co/essays/second\n"
        );
        assert_eq!((writes(&steps), written(&steps[0])), (vec![FEEDS, LAST], kept), "what the next fetch starts from");
        assert_eq!(
            written(&steps[1]),
            format!("fetched {}\nkept 2\nfailed 0\nclosed 0\n", NOW + 9),
            "and what this one did"
        );
        let ended = [Step::Log("fetch ends: 2 kept, 0 failed, 0 closed".into()), Step::Done(Ok(String::new()))];
        assert_eq!(steps[2..], ended);
    }

    #[test]
    fn picks_are_kept_as_what_they_are() {
        let (mut fetch, _) = of_sources(&[Source::ArtsLetters], "", "");
        got(&mut fetch, "200 OK", &feed(&[("What it says of it", "http://example.org/walk?utm_source=x")]));
        let head = "<meta property=\"og:title\" content=\"A Long Walk\"><meta property=\"og:site_name\" content=\"The Review\"><meta name=\"author\" content=\"A. Writer\"><meta property=\"article:published_time\" content=\"1996-12-01T17:00:00Z\"><link rel=\"canonical\" href=\"https://www.example.org/walk\">";
        let steps = got(&mut fetch, "200 OK", &foreign(head));
        assert_eq!(writes(&steps), ["library/aldaily/2026-12-14-a-long-walk.md"], "filed by the day it was picked");
        let file = written(&steps[0]);
        let told = "title: A Long Walk\nsource: aldaily\nauthor: A. Writer\npublished: 1996-12-01\nurl: https://www.example.org/walk\n";
        assert!(file.contains(told) && file.contains("publication: The Review\n"), "by its page's own word: {file}");
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert!(
            written(&steps[0]).contains("pick example.org/walk example.org/walk\n"),
            "and noted as the digest's pick"
        );
    }

    #[test]
    fn article_is_fetched_once_whoever_names_it() {
        let sources = [Source::Aeon, Source::ArtsLetters];
        let (mut fetch, steps) = of_sources(&sources, "", &index());
        assert_eq!(gets(&steps), [AEON]);
        got(&mut fetch, "200 OK", &feed(&[("Second", "https://aeon.co/essays/second?utm_source=rss")]));
        let picks = [
            ("Teaser one", "https://aeon.co/essays/first"),
            ("Teaser two", "http://www.aeon.co/essays/second/"),
            ("Teaser three", "https://mirror.example/b"),
        ];
        let steps = got(&mut fetch, "200 OK", &feed(&picks));
        assert_eq!(gets(&steps), ["https://aeon.co/essays/second?utm_source=rss"], "the magazine's own comes first");
        let steps = got(&mut fetch, "200 OK", "<div class=\"has-dropcap\"><p>The text.</p></div>");
        assert_eq!(writes(&steps), ["library/aeon/2026-12-14-second.md"]);
        assert_eq!(
            gets(&steps),
            ["https://mirror.example/b"],
            "neither a kept article nor the new one is asked for again"
        );
        let steps =
            got(&mut fetch, "200 OK", &foreign("<link rel=\"canonical\" href=\"https://aeon.co/essays/first\">"));
        assert_eq!(writes(&steps), [] as [&str; 0], "a page that names a kept article as itself is that article");
        let steps = fetch.step(Outcome::Left { now: NOW });
        let feeds = Feeds::parse(&written(&steps[0]));
        assert_eq!(feeds.pickers("aeon.co/essays/first"), [Source::ArtsLetters]);
        assert_eq!(feeds.pickers("aeon.co/essays/second"), [Source::ArtsLetters], "each is marked as picked");
        assert_eq!(
            feeds.article("mirror.example/b"),
            "aeon.co/essays/first",
            "and the other address is known from then on"
        );
    }

    #[test]
    fn closed_picks_are_not_asked_for_again() {
        let (mut fetch, _) = of_sources(&[Source::ArtsLetters], "", "");
        let links = ["https://a.example/1", "https://b.example/2", "https://c.example/3"];
        got(&mut fetch, "200 OK\r\nETag: \"v1\"", &feed(&links.map(|link| ("Teaser", link))));
        let steps = got(&mut fetch, "403 Forbidden", "");
        assert_eq!(steps[0], Step::Log("fetch: https://a.example/1 refused with 403".into()));
        let cut = foreign("<script>{\"wordCount\": 2400}</script>");
        assert_eq!(
            got(&mut fetch, "200 OK", &cut)[0],
            Step::Log("fetch: https://b.example/2 holds only the beginning of its article".into())
        );
        got(&mut fetch, "503 Busy", "");
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert!(written(&steps[1]).ends_with("kept 0\nfailed 1\nclosed 2\n"), "a server that is busy is no refusal");
        let file = written(&steps[0]);
        assert!(file.contains("guid https://a.example/1\nguid https://b.example/2\n") && !file.contains("c.example"));
        assert!(!file.contains("etag"), "what failed is asked for next time");
    }

    #[test]
    fn piece_of_the_archive_comes_alone() {
        let line = |url: &str| Line {
            title: "A Piece".into(),
            author: "B. Writer".into(),
            url: url.into(),
            ..Line::default()
        };
        let piece = |line: &Line, index: &str| Fetch::piece(Source::Typewriter, line, "", "", index, 8);
        let (mut fetch, steps) = joined(piece(&line("http://example.org/piece"), &index()));
        assert_eq!(gets(&steps), ["https://example.org/piece"], "its page, over HTTPS, and no feed");
        let steps = got(&mut fetch, "200 OK", &foreign(""));
        assert_eq!(writes(&steps), ["library/tetw/2026-12-15-a-piece.md"], "filed by the day it was asked for");
        assert!(
            written(&steps[0]).contains("author: B. Writer\n")
                && written(&steps[0]).contains("publication: example.org\n")
        );
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(writes(&steps), [FEEDS], "it is no edition");
        assert_eq!(steps.last(), Some(&Step::Done(Ok("example.org/piece".into()))), "the key of its article");

        let (mut fetch, steps) = joined(piece(&line("https://aeon.co/essays/first"), &index()));
        assert_eq!(steps.last(), Some(&Step::Leave), "one that is kept is not asked for");
        let ended = fetch.step(Outcome::Left { now: NOW }).pop();
        assert_eq!(ended, Some(Step::Done(Ok("aeon.co/essays/first".into()))));

        let why = |head: &str, body: &str| {
            let (mut fetch, _) = joined(piece(&line("https://example.org/piece"), ""));
            got(&mut fetch, head, body);
            fetch.step(Outcome::Left { now: NOW }).pop()
        };
        let lacks = |why: &str| Some(Step::Done(Err(why.into())));
        assert_eq!(why("403 Forbidden", ""), lacks("example.org refused with 403."));
        assert_eq!(why("200 OK", "<p>Log in.</p>"), lacks("example.org holds no article."));
        assert_eq!(why("500 Oops", ""), lacks("example.org failed with 500."));
        let mut lost = piece(&line("https://example.org/piece"), "");
        lost.step(Outcome::Joined(false));
        assert_eq!(lost.step(Outcome::Left { now: NOW }).pop(), lacks(NO_NETWORK));
    }

    #[test]
    fn old_text_comes_in_the_clear_as_what_it_is() {
        let line = Line {
            title: "Caf\u{E9} Tales".into(),
            url: "http://textfiles.com/stories/cafe.txt".into(),
            published: "1990".into(),
            ..Line::default()
        };
        let (mut fetch, steps) = joined(Fetch::piece(Source::TextFiles, &line, "", "", "", 8));
        assert_eq!(gets(&steps), ["http://textfiles.com/stories/cafe.txt"], "the site answers over nothing else");
        let steps = fetch.step(Outcome::Got(Some(&response("200 OK", b"It was late in the caf\x82.\r\n\x1A"))));
        assert_eq!(writes(&steps), ["library/textfiles/2026-12-15-caf-tales.md"]);
        let file = written(&steps[0]);
        assert!(file.contains("published: 1990\n") && file.contains("publication: textfiles.com\n"), "{file}");
        assert!(file.ends_with("---\n\nIt was late in the caf\u{E9}.\n"), "{file}");

        let line = Line { url: "https://example.org/notes".into(), ..line };
        let (mut fetch, _) = joined(Fetch::piece(Source::HackerNews, &line, "", "", "", 8));
        let steps = got(&mut fetch, "200 OK\r\nContent-Type: text/plain; charset=utf-8", "Some notes.\n");
        assert!(written(&steps[0]).ends_with("\n\nSome notes.\n"), "as is any page that says it is plain text");
    }

    #[test]
    fn known_items_and_unchanged_feeds_ask_nothing() {
        let kept = format!("feed {AEON}\netag \"v1\"\nmodified yesterday\nguid https://aeon.co/essays/first\n");
        let (mut fetch, steps) = begun(&kept);
        let headers =
            vec![("If-None-Match".to_string(), "\"v1\"".to_string()), ("If-Modified-Since".into(), "yesterday".into())];
        assert_eq!(
            steps.last(),
            Some(&Step::Get { url: Url::parse(AEON).expect("an address"), headers }),
            "the feed is asked for what is newer"
        );
        let steps = got(&mut fetch, "304 Not Modified", "");
        assert_eq!(steps, [Step::Log(format!("fetch: {AEON} unchanged")), Step::Leave]);

        let (mut fetch, _) = begun(&kept);
        let steps = got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        assert_eq!(
            steps,
            [Step::Log(format!("fetch: {AEON} 1 items, 0 new")), Step::Leave],
            "a kept item is no new article"
        );
    }

    #[test]
    fn what_fails_is_left_for_the_next_edition() {
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK\r\nETag: \"v1\"", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "500 Oops", "");
        assert_eq!(steps[0], Step::Log("fetch: https://aeon.co/essays/first failed with 500".into()));
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(
            written(&steps[0]),
            format!("feed {AEON}\nfetched {NOW}\n"),
            "neither the item nor the feed's mark is kept, so the next fetch sees the item again"
        );
        assert_eq!(steps[2], Step::Log("fetch ends: 0 kept, 1 failed, 0 closed".into()));

        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "200 OK", "<p>Watch the film.</p>");
        assert_eq!(steps[0], Step::Log("fetch: https://aeon.co/essays/first holds no article".into()));
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(
            (written(&steps[0]), &steps[2]),
            (
                format!("feed {AEON}\nfetched {NOW}\nguid https://aeon.co/essays/first\n"),
                &Step::Log("fetch ends: 0 kept, 0 failed, 0 closed".into())
            ),
            "a page that answered without an article is no failure, and is not asked for again"
        );
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let page = "<meta property=\"og:image\" content=\"https://images.example.org/lead\"><div class=\"has-dropcap\"><p>Text.</p></div>";
        got(&mut fetch, "200 OK", page);
        let steps = got(&mut fetch, "200 OK", "no picture");
        assert_eq!(steps[0], Step::Log("fetch: https://images.example.org/lead gave no picture".into()));
        assert_eq!(writes(&steps), ["library/aeon/2026-12-14-first-piece.md"], "the article is kept without it");
        assert!(!written(&steps[1]).contains("image:"), "and names none");
    }

    #[test]
    fn redirects_are_followed_within_https_and_end() {
        let (mut fetch, _) = begun("");
        let steps = got(&mut fetch, "301 Moved\r\nLocation: /feed2.rss", "");
        assert_eq!(gets(&steps), ["https://aeon.co/feed2.rss"], "a feed that moved is followed");
        let hops =
            (1..10).take_while(|_| !gets(&got(&mut fetch, "302 Found\r\nLocation: /again", "")).is_empty()).count();
        assert_eq!(hops + 1, MOST_REDIRECTS, "an address that sends on forever is given up");
        let (mut fetch, _) = begun("");
        let steps = got(&mut fetch, "301 Moved\r\nLocation: http://aeon.co/feed.rss", "");
        assert_eq!(steps.last(), Some(&Step::Leave), "nothing is followed out of HTTPS");
    }

    #[test]
    fn no_network_is_no_edition() {
        let mut fetch = Fetch::new("", "", "", 8);
        fetch.step(Outcome::Begun);
        assert_eq!(fetch.step(Outcome::Joined(false)), [Step::Log("fetch: no network".into()), Step::Leave]);
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(writes(&steps), [FEEDS], "the edition's file stays as it was, so that the fetch is still due");
        assert_eq!(steps.last(), Some(&Step::Done(Err(NO_NETWORK.into()))), "and it says why");
    }
}
