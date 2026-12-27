use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::base::time::{self, Zone};
use crate::base::{lines, text};
use crate::codec::HELD_MOST;
use crate::domain::archive::{self, Line, Shelf};
use crate::domain::job::Job;
use crate::domain::library::{self, Article, Index};
use crate::domain::reader::{self, Extract, Figure};
use crate::domain::settings::{SIZES, Settings};
use crate::domain::sources::{self, Kind, Lead, Source};
use crate::domain::work::{Made, NO_NETWORK, NOT_KEPT, Outcome, Step, Work};
use crate::format::markdown;
use crate::format::rss::{self, Item};
use crate::gfx::face::{self, TEXT_POINTS};
use crate::net::http::{MOST, OK, Response, Url};

/// The paths in the home of what the feeds last answered with, and of what the last fetch did.
pub const FEEDS: &str = "state/feeds";
pub const LAST: &str = "state/edition";
/// How many times an address may send a request on to another: what RFC 2068 advised clients to follow.
const MOST_REDIRECTS: usize = 5;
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
/// What the name of a picture within an article's text ends with, and that of a drawing whose words are set when it is shown.
const PICTURE: &str = ".png";
const DRAWING: &str = ".svg";
/// The type servers tell a file of plain text by.
const PLAIN: &str = "text/plain";
const NO_LIST: &str = "The archive\u{2019}s page holds no list.";

/// Whether a status refuses a page for good: every client's error but a server's want of time or of patience.
fn is_refusal(status: u16) -> bool {
    (400..500).contains(&status) && ![408, 429].contains(&status)
}

/// What the last fetch that reached a network did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edition {
    /// When it began, in seconds of UTC; 0 before the first.
    pub fetched: i64,
    /// The articles it kept, the requests that failed, and the picks whose articles are closed to the Kindle.
    pub kept: usize,
    pub failed: usize,
    pub closed: usize,
}

impl Edition {
    pub fn parse(file: &str) -> Self {
        let count = |key: &str| lines::value(file, key).and_then(|value| value.parse().ok()).unwrap_or(0);
        Self {
            fetched: lines::value(file, FETCHED).and_then(|value| value.parse().ok()).unwrap_or(0),
            kept: count(KEPT),
            failed: count(FAILED),
            closed: count(CLOSED),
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
    guids: BTreeSet<String>,
    /// The articles it picked of others: the key of each by that of the address it gives for it.
    picks: BTreeMap<String, String>,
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
                (GUID, Some(feed)) => feed.guids.extend([value.into()]),
                (PICK, Some(feed)) => {
                    feed.picks.extend(value.split_once(' ').map(|(key, given)| (given.into(), key.into())));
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
            file.extend(feed.picks.iter().map(|(given, key)| format!("{PICK} {key} {given}\n")));
        }
        file
    }

    /// The sources that picked each article, by its key.
    pub fn pickers(&self) -> BTreeMap<&str, Vec<Source>> {
        let mut pickers: BTreeMap<&str, Vec<Source>> = BTreeMap::new();
        for source in Source::ALL {
            let feeds = self.0.iter().filter(|feed| feed.url == source.feed());
            for key in feeds.flat_map(|feed| feed.picks.values()) {
                let sources = pickers.entry(key).or_default();
                if sources.last() != Some(&source) {
                    sources.push(source);
                }
            }
        }
        pickers
    }

    /// The stories of a source's list that are not dealt with yet: whose articles are not kept, nor their pages known to hold none that can be read.
    pub fn open<'a>(&'a self, source: Source, shelf: &'a Shelf) -> impl Iterator<Item = &'a Line> {
        let feed = self.0.iter().find(|feed| feed.url == source.feed());
        let is_settled = move |line: &Line| feed.is_some_and(|feed| feed.guids.contains(&line.url));
        shelf.lines.iter().filter(move |line| line.is_story() && !is_settled(line))
    }

    /// The key of the article an address leads to, from the address's own: the one it was seen to lead to, or itself.
    pub fn article<'a>(&'a self, given: &'a str) -> &'a str {
        self.0.iter().find_map(|feed| feed.picks.get(given)).map_or(given, String::as_str)
    }

    fn of(&mut self, url: &str) -> &mut Kept {
        let at = self.0.iter().position(|feed| feed.url == url).unwrap_or_else(|| {
            self.0.push(Kept { url: url.into(), ..Kept::default() });
            self.0.len() - 1
        });
        &mut self.0[at]
    }

    /// Forgets what the feeds of what is not to come last answered with, so that they are asked for their whole lists again.
    fn forget<'a>(&mut self, lost: impl IntoIterator<Item = &'a Want>) {
        for source in lost.into_iter().filter_map(Want::owner) {
            let feed = self.of(source.feed());
            (feed.etag, feed.modified) = (String::new(), String::new());
        }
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

/// An article whose page is read, at the address it has there, with what has come of its pictures.
struct Draft {
    piece: Box<Piece>,
    url: Url,
    extract: Extract,
    /// The pictures still to come, the one that is asked for first: the lead image as that of place 0, those within the text by theirs.
    wanted: VecDeque<(usize, Url)>,
    /// The lead image: the ending of its file, the image as it came, and as it is shown.
    lead: Option<(&'static str, Vec<u8>, Vec<u8>)>,
    /// The pictures within the text by their places, each with the ending of its file, and as it is shown.
    figures: BTreeMap<usize, (&'static str, Vec<u8>)>,
}

impl Draft {
    /// The pixels that the picture at a place of the text is shown in across a panel of a width, at the largest size of the text.
    fn width_at(&self, place: usize, panel: usize) -> usize {
        let mut named = markdown::pictures(&self.extract.markdown);
        let tenths = named.find(|(_, name)| name.parse() == Ok(place)).map_or(0, |(width, _)| usize::from(width));
        let em = usize::from(face::pixels(TEXT_POINTS[SIZES - 1]));
        if tenths == 0 { panel } else { panel.min((tenths * em).div_ceil(10)) }
    }
}

/// What is asked of an address.
enum Want {
    Feed(Source),
    /// An archive's list.
    List,
    Page(Box<Piece>),
    Image(Box<Draft>),
}

impl Want {
    /// The source whose article it is a part of.
    fn owner(&self) -> Option<Source> {
        match self {
            Self::Feed(_) | Self::List => None,
            Self::Page(piece) => Some(piece.source),
            Self::Image(draft) => Some(draft.piece.source),
        }
    }
}

/// What is fetched at one time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// What is new in every feed.
    Edition,
    /// The stories of the list of an archive at this address, the list itself asked for anew or taken as it is kept.
    List { url: String, is_new: bool },
    /// A piece of an archive of this line.
    Piece(Source, Line),
}

impl Order {
    /// The address of the list it names.
    pub fn list(&self) -> Option<&str> {
        if let Self::List { url, .. } = self { Some(url) } else { None }
    }
}

/// An order being filled.
struct Run {
    order: Order,
    /// What is still to be asked for.
    waiting: VecDeque<(Want, Url)>,
    /// What it ends with as it stands: why a list or a piece that was asked for did not come.
    made: Result<Made, String>,
    tally: Edition,
}

impl Run {
    /// What does not come where the order ends as it stands.
    fn lost(&self) -> impl Iterator<Item = &Want> {
        self.waiting.iter().map(|(want, _)| want)
    }

    /// Notes why the one piece that is asked for does not come.
    fn lacks(&mut self, why: String) {
        if matches!(self.order, Order::Piece(..)) {
            self.made = Err(why);
        }
    }
}

/// A request that is out: for which order, what is wanted, the address it has reached, and how often it was sent on.
struct Getting {
    order: Order,
    want: Want,
    url: Url,
    hops: usize,
}

/// An article whose files are being written: for which order, who names it, its path, its key, and what the log tells of it.
struct Keeping {
    order: Order,
    piece: Box<Piece>,
    path: String,
    key: String,
    told: String,
}

/// Fetches into the library: a state machine that asks for one effect at a time, and fills what was ordered last first, the edition last of all.
pub struct Fetch {
    feeds: Feeds,
    zone: Zone,
    /// The width of the panel the pictures are made ready for.
    width: usize,
    /// The key of each article the library holds, by its path.
    held: BTreeMap<String, String>,
    /// What the clocks showed when they were last set, and whether they are to be set before anything else is asked for.
    now: i64,
    is_clock_due: bool,
    /// The orders, the first in turn last.
    runs: Vec<Run>,
    getting: Option<Getting>,
    keeping: Option<Keeping>,
    /// Whether the interface is to be told that something came.
    has_news: bool,
}

/// A line of an archive's list as a piece, with the address it is asked for at.
fn of_line(source: Source, line: &Line) -> Option<(Want, Url)> {
    let item = Item {
        title: line.title.clone(),
        author: line.author.clone(),
        link: line.url.clone(),
        guid: line.url.clone(),
        ..Item::default()
    };
    let piece = Piece { source, item, publication: String::new(), published: line.published.clone(), is_pick: true };
    Url::parse(&line.url).map(|url| (Want::Page(Box::new(piece)), sources::reached(url)))
}

impl Work for Fetch {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Begun => vec![Step::Log("fetch begins".into()), Step::Join],
            Outcome::Joined(true) => self.go_on(Vec::new()),
            Outcome::Joined(false) | Outcome::Scanned(_) => {
                let over = |run: Run| Step::Over(Job::Fetch(run.order), Err(NO_NETWORK.into()));
                let told = [Step::Log("fetch: no network".into())];
                told.into_iter().chain(self.runs.drain(..).map(over)).collect()
            }
            Outcome::ClockSet { is_set, now } => {
                (self.now, self.is_clock_due) = (now, false);
                self.go_on(vec![Step::Log(format!("fetch: clock {}", if is_set { "set" } else { "not set" }))])
            }
            Outcome::Got(response) => {
                // The answer to what was given up since is not read.
                let Some(Getting { order, want, url, hops }) = self.getting.take() else {
                    return self.go_on(Vec::new());
                };
                let onward = response.and_then(|response| response.redirect(&url));
                let is_followed = |to: &Url| (to.is_secure || !url.is_secure) && hops < MOST_REDIRECTS;
                if let Some(to) = onward.filter(is_followed).map(sources::secured) {
                    let step = self.get(&want, &to);
                    self.getting = Some(Getting { order, want, url: to, hops: hops + 1 });
                    return vec![step];
                }
                self.fill(&order, |fetch, run| fetch.got(run, want, &url, response))
            }
            Outcome::Kept(is_kept) => {
                let Some(kept) = self.keeping.take() else { return self.go_on(Vec::new()) };
                self.fill(&kept.order.clone(), |fetch, run| fetch.note(run, kept, is_kept))
            }
        }
    }

    fn take(&mut self, order: &Order, index: &str, list: &str) -> bool {
        // An order that is asked for again was given up, which is told before it is filled anew.
        let given_up: Vec<Run> = self.runs.extract_if(.., |run| run.order == *order).collect();
        if let Order::Piece(_, line) = order {
            // A piece that is asked for and that the index does not name was deleted.
            let key = line.key();
            let key = self.feeds.article(&key);
            self.held.retain(|_, held| held != key);
        }
        self.held.extend(Index::parse(index).entries.into_iter().map(|entry| (entry.path, entry.key)));
        let waiting = match order {
            Order::Edition => {
                // An edition is dated by the moment it is asked for.
                self.is_clock_due = true;
                let sources = Source::ALL.into_iter().filter(|source| source.kind() != Kind::Archive);
                sources.filter_map(|source| Some((Want::Feed(source), Url::parse(source.feed())?))).collect()
            }
            Order::List { url, is_new } => match Url::parse(url).map(sources::reached) {
                Some(url) if *is_new => [(Want::List, url)].into(),
                url => self.stories(url.as_ref(), &Shelf::parse(list)),
            },
            Order::Piece(source, line) => of_line(*source, line).into_iter().collect(),
        };
        let place = if *order == Order::Edition { 0 } else { self.runs.len() };
        let (made, tally) = (Ok(Made::Nothing), Edition::default());
        self.runs.insert(place, Run { order: order.clone(), waiting, made, tally });
        self.runs.extend(given_up);
        true
    }

    fn stop(&mut self, order: &Order) -> bool {
        let Some(run) = self.runs.iter_mut().find(|run| run.order == *order) else { return false };
        let getting = self.getting.take_if(|getting| getting.order == *order).map(|getting| getting.want);
        self.feeds.forget(run.lost().chain(&getting));
        run.waiting.clear();
        getting.is_some()
    }
}

impl Fetch {
    /// A fetch that nothing is ordered of yet, from the feeds' file and the settings' file, for a panel of a width.
    pub fn new(feeds: &str, settings: &str, width: usize) -> Self {
        Self {
            feeds: Feeds::parse(feeds),
            zone: Settings::parse(settings).zone(),
            width,
            held: BTreeMap::new(),
            now: 0,
            is_clock_due: true,
            runs: Vec::new(),
            getting: None,
            keeping: None,
            has_news: false,
        }
    }

    /// The stories of the list of an address that are not dealt with yet, in their order.
    fn stories(&self, url: Option<&Url>, shelf: &Shelf) -> VecDeque<(Want, Url)> {
        let Some(source) = url.and_then(Source::of_page) else { return VecDeque::new() };
        self.feeds.open(source, shelf).filter_map(|line| of_line(source, line)).collect()
    }

    /// The steps that an outcome makes the run of an order take, then those that follow.
    fn fill(&mut self, order: &Order, act: impl FnOnce(&mut Self, &mut Run) -> Vec<Step>) -> Vec<Step> {
        let Some(at) = self.runs.iter().position(|run| run.order == *order) else {
            return self.go_on(Vec::new());
        };
        let mut run = self.runs.remove(at);
        let steps = act(self, &mut run);
        self.runs.insert(at, run);
        self.go_on(steps)
    }

    /// The steps that were taken, then those that follow, but none before an article's files are written; what came is kept and told of before anything ends.
    fn go_on(&mut self, mut steps: Vec<Step>) -> Vec<Step> {
        if self.keeping.is_some() {
            return steps;
        }
        let before = self.runs.len();
        let next = self.next();
        let has_news = core::mem::take(&mut self.has_news);
        if has_news || self.runs.len() < before {
            steps.push(self.kept());
        }
        steps.extend(has_news.then_some(Step::Tell));
        steps.extend(next);
        steps
    }

    /// The steps that end an order.
    fn finished(&self, run: Run) -> Vec<Step> {
        let Edition { kept, failed, closed, .. } = run.tally;
        let mut steps = Vec::new();
        if run.order == Order::Edition {
            let edition = Edition { fetched: self.now, ..run.tally };
            steps.push(Step::Write { path: LAST.into(), bytes: edition.write().into_bytes() });
        }
        steps.push(Step::Log(format!("fetch ends: {kept} kept, {failed} failed, {closed} closed")));
        steps.push(Step::Over(Job::Fetch(run.order), run.made));
        steps
    }

    /// The step that keeps the feeds' file; a feed with articles still to come is asked for its whole list again next time.
    fn kept(&self) -> Step {
        let mut feeds = self.feeds.clone();
        feeds.forget(self.runs.iter().flat_map(Run::lost).chain(self.getting.iter().map(|getting| &getting.want)));
        Step::Write { path: FEEDS.into(), bytes: feeds.write().into_bytes() }
    }

    /// The step that gets an address; a feed is asked only for what is newer than what it last answered with.
    fn get(&mut self, want: &Want, url: &Url) -> Step {
        let mut headers = Vec::new();
        if let Want::Feed(source) = want {
            let kept = self.feeds.of(source.feed());
            for (name, value) in [("If-None-Match", &kept.etag), ("If-Modified-Since", &kept.modified)] {
                if !value.is_empty() {
                    headers.push((name.into(), value.clone()));
                }
            }
        }
        Step::Get { url: url.clone(), headers }
    }

    /// The steps that end the orders nothing waits for, and the one that gets what waits next, past the pieces the library holds.
    fn next(&mut self) -> Vec<Step> {
        if self.is_clock_due && !self.runs.is_empty() {
            return vec![Step::Clock];
        }
        let mut steps = Vec::new();
        while let Some(mut run) = self.runs.pop() {
            let Some((want, url)) = run.waiting.pop_front() else {
                steps.extend(self.finished(run));
                continue;
            };
            if let Want::Page(piece) = &want
                && let Some(key) = self.holds(self.feeds.article(&url.key()))
            {
                steps.push(Step::Log(format!("fetch: {url} is kept")));
                self.settle(&mut run.tally, piece, Some(key));
                self.runs.push(run);
                continue;
            }
            steps.push(self.get(&want, &url));
            self.getting = Some(Getting { order: run.order.clone(), want, url, hops: 0 });
            self.runs.push(run);
            return steps;
        }
        steps
    }

    /// The key itself where the library holds its article.
    fn holds(&self, key: &str) -> Option<String> {
        self.held.values().find(|held| *held == key).cloned()
    }

    /// The path without its ending that an article of a key is written at: numbered where another article has its source, its day and its title.
    fn place(&self, stem: &str, key: &str) -> String {
        let is_free = |stem: &String| self.held.get(&library::article_path(stem)).is_none_or(|held| held == key);
        let numbered = (2..).map(|number| format!("{stem}-{number}"));
        [stem.to_string()].into_iter().chain(numbered).find(is_free).unwrap_or_default()
    }

    /// Notes that a piece is dealt with and not asked for again: its article is the one of this key, or there is none.
    fn settle(&mut self, tally: &mut Edition, piece: &Piece, key: Option<String>) {
        self.has_news = true;
        let feed = self.feeds.of(piece.source.feed());
        feed.guids.insert(piece.item.guid.clone());
        match key {
            Some(key) => feed.picks.extend(piece.is_pick.then(|| (sources::key(&piece.item.link), key))),
            None => tally.closed += usize::from(piece.is_pick),
        }
    }

    /// The piece an item of a feed leads to with the address of its page; an item that leads nowhere is settled.
    fn lead(&mut self, tally: &mut Edition, source: Source, item: Item) -> Option<(Want, Url)> {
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
            self.settle(tally, &piece, None);
        }
        Some((Want::Page(Box::new(piece)), url?))
    }

    /// What an answer makes of what was wanted.
    fn got(&mut self, run: &mut Run, want: Want, url: &Url, response: Option<&Response>) -> Vec<Step> {
        let status = response.map(|response| response.status);
        // A byte of an old page may stand for three of its text.
        let decoded = |response: &Response| Some(text::decode(&response.body)).filter(|text| text.len() < MOST);
        let text = || response.and_then(decoded).unwrap_or_default();
        match (want, response.filter(|response| response.status == OK)) {
            (Want::Feed(source), _) if status == Some(NOT_MODIFIED) => {
                self.feeds.of(source.feed()).fetched = self.now;
                vec![Step::Log(format!("fetch: {url} unchanged"))]
            }
            (Want::List, Some(_)) => {
                let shelf = Shelf::of_page(url, &text(), self.now);
                let told = format!("fetch: {url} {} lines", shelf.lines.len());
                if shelf.lines.is_empty() {
                    run.made = Err(NO_LIST.into());
                    return vec![Step::Log(told)];
                }
                self.has_news = true;
                run.waiting = self.stories(Some(url), &shelf);
                let path = archive::path(run.order.list().unwrap_or_default());
                vec![Step::Log(told), Step::Write { path, bytes: shelf.write().into_bytes() }]
            }
            (Want::Feed(source), Some(response)) => {
                let mut items = rss::items(&text());
                let count = items.len();
                let header = |name: &str| lines::field(response.header(name).unwrap_or_default());
                let kept = self.feeds.of(source.feed());
                (kept.etag, kept.modified, kept.fetched) = (header("ETag"), header("Last-Modified"), self.now);
                // What a feed lists no more need not be known any longer; an answer without items is no list.
                if !items.is_empty() {
                    let listed: BTreeSet<&str> = items.iter().map(|item| item.guid.as_str()).collect();
                    kept.guids.retain(|guid| listed.contains(guid.as_str()));
                }
                items.retain(|item| !kept.guids.contains(&item.guid));
                let told = format!("fetch: {url} {count} items, {} new", items.len());
                for item in items {
                    let page = self.lead(&mut run.tally, source, item);
                    run.waiting.extend(page);
                }
                vec![Step::Log(told)]
            }
            (Want::Page(piece), Some(page)) => {
                let owner = if piece.is_pick { Source::of_page(url) } else { Some(piece.source) };
                let is_plain = page.header("Content-Type").is_some_and(|kind| kind.starts_with(PLAIN));
                // A page that is gone sends its readers on to its site's front, which is not what was asked for.
                let is_gone = url.path == "/" && Url::parse(&piece.item.link).is_some_and(|asked| asked.path != "/");
                let extract = match owner {
                    _ if is_gone => Err(reader::NO_ARTICLE),
                    Some(Source::TextFiles) => reader::plain(&text::decode_dos(&page.body)),
                    _ if is_plain => reader::plain(&text()),
                    owner => reader::extract(owner, &text()),
                };
                match extract {
                    Ok(extract) => {
                        // A page names itself by one address, however many lead to it; one that names its site's front is not believed.
                        let named = Url::parse(&extract.address).filter(|named| piece.is_pick && named.path != "/");
                        let url = named.map_or_else(|| url.clone(), sources::reached);
                        if let Some(key) = self.holds(&url.key()).filter(|_| piece.is_pick) {
                            self.settle(&mut run.tally, &piece, Some(key));
                            return vec![Step::Log(format!("fetch: {url} is kept"))];
                        }
                        let (wanted, figures) = (VecDeque::new(), BTreeMap::new());
                        let mut draft = Draft { piece, url, extract, wanted, lead: None, figures };
                        let mut want = |place: usize, address: &str| {
                            let address = draft.url.join(address).filter(|address| address.is_secure);
                            draft.wanted.extend(address.map(|address| (place, address)));
                        };
                        draft.extract.image.iter().for_each(|image| want(0, image));
                        for (place, figure) in (1..).zip(&mut draft.extract.pictures) {
                            match figure {
                                Figure::At(address) => want(place, address),
                                Figure::Drawn(file) => {
                                    draft.figures.insert(place, (DRAWING, core::mem::take(file).into_bytes()));
                                }
                            }
                        }
                        self.further(run, draft)
                    }
                    // A page without an article, as a video's or a paywall's, is not asked for again.
                    Err(lack) => {
                        self.settle(&mut run.tally, &piece, None);
                        run.lacks(format!("{} {lack}.", url.site()));
                        vec![Step::Log(format!("fetch: {url} {lack}"))]
                    }
                }
            }
            (Want::Image(mut draft), image) => {
                run.tally.failed += usize::from(image.is_none());
                let (place, _) = draft.wanted.pop_front().unwrap_or((0, url.clone()));
                let body = image.map_or(&[][..], |image| image.body.as_slice());
                let mut steps = Vec::new();
                let shown = match place {
                    0 => library::lead(body, self.width),
                    _ => library::figure(body, draft.width_at(place, self.width)),
                };
                match (place, library::image_ending(body), shown) {
                    (0, Some(ending), Some(shown)) => draft.lead = Some((ending, body.into(), shown)),
                    (1.., _, Some(shown)) => draft.figures.extend([(place, (PICTURE, shown))]),
                    _ => steps.push(Step::Log(format!("fetch: {url} gave no picture"))),
                }
                steps.extend(self.further(run, *draft));
                steps
            }
            (Want::Page(piece), None) if piece.is_pick && status.is_some_and(is_refusal) => {
                let status = status.unwrap_or_default();
                self.settle(&mut run.tally, &piece, None);
                run.lacks(format!("{} refused with {status}.", url.site()));
                vec![Step::Log(format!("fetch: {url} refused with {status}"))]
            }
            // A source that a failed request leaves an article of unkept is asked for its whole feed again next time.
            (want, None) => {
                run.tally.failed += 1;
                self.feeds.forget([&want]);
                let why = status.map_or("did not answer".to_string(), |status| format!("failed with {status}"));
                let told = format!("{} {why}.", url.site());
                match want {
                    Want::List => run.made = Err(told),
                    _ => run.lacks(told),
                }
                vec![Step::Log(format!("fetch: {url} {why}"))]
            }
        }
    }

    /// Asks for the next picture of an article, or writes the article once none is to come or those within its text are as much as a decoder may hold.
    fn further(&mut self, run: &mut Run, draft: Draft) -> Vec<Step> {
        let held: usize = draft.figures.values().map(|(_, shown)| shown.len()).sum();
        let Some((_, url)) = draft.wanted.front().filter(|_| held < HELD_MOST) else { return self.write(run, draft) };
        let url = url.clone();
        run.waiting.push_front((Want::Image(Box::new(draft)), url));
        Vec::new()
    }

    /// The step that writes an article's file with the pictures that came: its lead image as it came and as it is shown, those within the text as they are shown.
    fn write(&mut self, run: &Run, draft: Draft) -> Vec<Step> {
        let Draft { piece, url, extract, lead: image, figures, .. } = draft;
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
        // A pick goes by the address it was found at, an article of a feed's own by the one the feed gives.
        let url = if piece.is_pick { url } else { Url::parse(&item.link).unwrap_or(url) };
        let mut article = Article {
            title: &given(&[&item.title, &extract.title, &item.description]),
            source: source.name(),
            publication: &publication,
            author: &given(&[&item.author, &extract.author]),
            published: &published,
            day: &day,
            url: &url.to_string(),
            guid: &item.guid,
            image: None,
            body: &extract.markdown,
        };
        let key = url.key();
        let stem = self.place(&article.stem(), &key);
        let path = library::article_path(&stem);
        let named = stem.rsplit('/').next().unwrap_or_default();
        let name = image.as_ref().map(|(ending, _, _)| [named, *ending].concat());
        article.image = name.as_deref();
        // The text names each picture by its place: one that came by its file, one that did not no more.
        let placed = |(line, picture): (&str, Option<(u16, &str)>)| {
            let Some((width, place)) = picture else { return [line, "\n"].concat() };
            let come = place.parse().ok().and_then(|place| figures.get_key_value(&place));
            come.map_or(String::new(), |(place, (ending, _))| {
                markdown::write(markdown::Kind::Picture(width), &format!("{named}.{place}{ending}")) + "\n"
            })
        };
        let body: String = match extract.pictures.is_empty() {
            true => extract.markdown.clone(),
            false => markdown::lines(&extract.markdown).map(placed).collect(),
        };
        article.body = &body;
        let mut files = Vec::new();
        if let (Some((ending, fetched, shown)), Some(lead)) = (image, library::lead_path(&path)) {
            files.extend([([stem.as_str(), ending].concat(), fetched), (lead, shown)]);
        }
        files.extend(figures.into_iter().map(|(place, (ending, shown))| (format!("{stem}.{place}{ending}"), shown)));
        files.push((path.clone(), article.file().into_bytes()));
        let told = format!("fetch: {} {}", source.name(), lines::field(article.title));
        self.keeping = Some(Keeping { order: run.order.clone(), piece, path, key, told });
        vec![Step::Keep(files)]
    }

    /// Notes the article whose files were written; where they were not, nothing further of its order would be, and it ends.
    fn note(&mut self, run: &mut Run, kept: Keeping, is_kept: bool) -> Vec<Step> {
        let Keeping { piece, path, key, told, .. } = kept;
        if !is_kept {
            self.feeds.forget(run.lost().chain([&Want::Page(piece)]));
            run.waiting.clear();
            run.made = Err(NOT_KEPT.into());
            return vec![Step::Log([&told, " is not kept"].concat())];
        }
        run.tally.kept += 1;
        self.held.insert(path, key.clone());
        self.settle(&mut run.tally, &piece, Some(key));
        vec![Step::Log(told)]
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
        assert_eq!(fetch.step(Outcome::Begun).last(), Some(&Step::Join));
        assert_eq!(fetch.step(Outcome::Joined(true)), [Step::Clock]);
        let steps = fetch.step(Outcome::ClockSet { is_set: true, now: NOW });
        (fetch, steps)
    }

    /// A fetch that has an order, for a library with this index, with the first step that gets something.
    fn ordered(order: &Order, index: &str) -> (Fetch, Vec<Step>) {
        let mut fetch = Fetch::new("", "", 8);
        fetch.take(order, index, "");
        joined(fetch)
    }

    /// What an order is over with.
    fn over(order: &Order, made: Result<(), &str>) -> Option<Step> {
        Some(Step::Over(Job::Fetch(order.clone()), made.map(|()| Made::Nothing).map_err(String::from)))
    }

    /// The text that is written last to the file at a path.
    fn file(steps: &[Step], path: &str) -> String {
        let is_it = |step: &&Step| matches!(step, Step::Write { path: other, .. } if other == path);
        steps.iter().rev().find(is_it).map(written).unwrap_or_default()
    }

    /// A fetch of Aeon's feed alone, begun and joined, with the step that gets the feed.
    fn begun(feeds: &str) -> (Fetch, Vec<Step>) {
        of_sources(&[Source::Aeon], feeds, "")
    }

    /// The same of the feeds of these sources, for a library with this index.
    fn of_sources(sources: &[Source], feeds: &str, index: &str) -> (Fetch, Vec<Step>) {
        let mut fetch = Fetch::new(feeds, "", 8);
        fetch.take(&Order::Edition, index, "");
        fetch.runs[0].waiting.retain(|(want, _)| matches!(want, Want::Feed(source) if sources.contains(source)));
        joined(fetch)
    }

    /// A page of a publication that is no source here, with an article of 120 words.
    fn foreign(head: &str) -> String {
        format!("<html><head>{head}</head><body><div><p>{}</p></div></body></html>", "word ".repeat(120))
    }

    /// A page of Aeon's, whose article of as many words ends with these.
    fn own(text: &str) -> String {
        format!("<div class=\"has-dropcap\"><p>{}</p><p>{text}</p></div>", "word ".repeat(120))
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

    /// What follows an answer, with the files of an article that it makes written like any other.
    fn got(fetch: &mut Fetch, head: &str, body: &(impl AsRef<[u8]> + ?Sized)) -> Vec<Step> {
        let mut steps = fetch.step(Outcome::Got(Some(&response(head, body.as_ref()))));
        if let Some(Step::Keep(files)) = steps.pop_if(|step| matches!(step, Step::Keep(_))) {
            steps.extend(files.into_iter().map(|(path, bytes)| Step::Write { path, bytes }));
            steps.extend(fetch.step(Outcome::Kept(true)));
        }
        steps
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
        assert_eq!((&feeds.0[0].guids, feeds.0[0].fetched), (&["one", "two"].map(String::from).into(), NOW));
        assert_eq!(feeds.write(), file, "the feeds' file reads back as what wrote it");
        assert_eq!(feeds.pickers(), [("nymag.com/a", vec![Source::ArtsLetters])].into());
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

        let image = "<meta property=\"og:image\" content=\"https://images.example.org/lead?w=9\">";
        let steps = got(&mut fetch, "200 OK", &[image, &own("The text of it.")].concat());
        assert_eq!(gets(&steps), ["https://images.example.org/lead?w=9"], "then its lead image");
        let steps = got(&mut fetch, "200 OK", &png::encode(16, 2, &[40; 32]));
        let stem = "library/aeon/2026-12-14-first-piece";
        assert_eq!(
            writes(&steps),
            [format!("{stem}.png"), format!("{stem}.lead.png"), format!("{stem}.md"), FEEDS.into()],
            "the image as it came, the image as it is shown, the article, and that it is dealt with"
        );
        let kept = format!("feed {AEON}\nfetched {NOW}\nguid https://aeon.co/essays/first\n");
        assert_eq!(file(&steps, FEEDS), kept, "the feed's mark is kept once its last article is in");
        assert_eq!(steps[steps.len() - 2], Step::Tell, "the interface is told of each");
        let Step::Write { bytes, .. } = &steps[1] else { panic!("the picture's file") };
        assert_eq!(png::decode(bytes), Ok((8, 1, vec![40; 8])), "made no wider than the panel");
        let article = written(&steps[2]);
        let image = "image: 2026-12-14-first-piece.png\n";
        assert!(article.contains(image) && article.ends_with("\n\nThe text of it.\n"), "{article}");
        assert_eq!(gets(&steps), ["https://aeon.co/essays/second"], "then the next page");

        let steps = got(&mut fetch, "200 OK", &own("More text."));
        assert_eq!(writes(&steps)[0], "library/aeon/2026-12-14-second-piece.md", "an article without an image");
        let kept = format!(
            "feed {AEON}\netag \"v1\"\nfetched {NOW}\nguid https://aeon.co/essays/first\nguid https://aeon.co/essays/second\n"
        );
        assert_eq!(file(&steps, FEEDS), kept, "what the next fetch starts from");
        let told = format!("fetched {NOW}\nkept 2\nfailed 0\nclosed 0\n");
        assert_eq!(file(&steps, LAST), told, "and what this one did");
        assert_eq!(steps[steps.len() - 2], Step::Log("fetch ends: 2 kept, 0 failed, 0 closed".into()));
        assert_eq!(steps.last().cloned(), over(&Order::Edition, Ok(())), "after the last article nothing is asked for");
    }

    /// The fetch of a paper with two pictures, a drawing and a program, with the step that gets the first.
    fn paper() -> (Fetch, Vec<Step>) {
        let paper = Order::Piece(
            Source::HackerNews,
            Line { title: "A Paper".into(), url: "https://arxiv.org/abs/2612.23815".into(), ..Line::default() },
        );
        let (mut fetch, steps) = ordered(&paper, "");
        assert_eq!(gets(&steps), ["https://arxiv.org/html/2612.23815"], "the whole paper");
        let words = "word ".repeat(120);
        let page = format!(
            "<article class=\"ltx_document\"><h1 class=\"ltx_title ltx_title_document\">A Paper</h1><div class=\"ltx_para\"><p class=\"ltx_p\">{words}</p></div><figure class=\"ltx_figure\"><img class=\"ltx_graphics\" src=\"2612.23815v1/x1.png\"></figure><figure class=\"ltx_figure\"><img class=\"ltx_graphics\" src=\"2612.23815v1/x2.png\"></figure><figure><svg width=\"9\"></svg></figure><div class=\"ltx_listing\"><div class=\"ltx_listingline\">![](1)</div></div></article>"
        );
        let steps = got(&mut fetch, "200 OK", &page);
        assert_eq!(gets(&steps), ["https://arxiv.org/html/2612.23815v1/x1.png"]);
        (fetch, steps)
    }

    #[test]
    fn pictures_of_a_text_come_until_they_are_too_many() {
        let (mut fetch, _) = paper();
        let Some(Getting { want: Want::Image(draft), .. }) = &mut fetch.getting else { panic!("a picture is out") };
        draft.figures.insert(3, (PICTURE, vec![0; HELD_MOST]));
        let steps = got(&mut fetch, "200 OK", &png::encode(16, 2, &[40; 32]));
        let written = [".1.png", ".3.png", ".md"].map(|name| format!("library/hackernews/2026-12-15-a-paper{name}"));
        assert_eq!((gets(&steps).len(), &writes(&steps)[..3]), (0, &written.each_ref().map(String::as_str)[..]));
    }

    #[test]
    fn pictures_of_a_text_come_with_it() {
        let (mut fetch, _) = paper();
        let steps = got(&mut fetch, "200 OK", &png::encode(16, 2, &[40; 32]));
        assert_eq!(gets(&steps), ["https://arxiv.org/html/2612.23815v1/x2.png"]);
        let steps = got(&mut fetch, "404 Not Found", "");
        let stem = "library/hackernews/2026-12-15-a-paper";
        assert_eq!(writes(&steps)[..3], [".1.png", ".3.svg", ".md"].map(|name| format!("{stem}{name}")));
        assert_eq!(file(&steps, &format!("{stem}.3.svg")), "<svg width=\"9\"></svg>");
        let text = file(&steps, &format!("{stem}.md"));
        assert_eq!(text.matches("![").count(), 3, "one that does not come is not named: {text}");
        assert!(text.contains("![](2026-12-15-a-paper.1.png)\n"), "{text}");
        assert!(text.ends_with("```\n![](1)\n```\n"), "a program's line is none: {text}");
    }

    #[test]
    fn picks_are_kept_as_what_they_are() {
        let (mut fetch, _) = of_sources(&[Source::ArtsLetters], "", "");
        got(&mut fetch, "200 OK", &feed(&[("What it says of it", "http://example.org/walk?utm_source=x")]));
        let head = "<meta property=\"og:title\" content=\"A Long Walk\"><meta property=\"og:site_name\" content=\"The Review\"><meta name=\"author\" content=\"A. Writer\"><meta property=\"article:published_time\" content=\"1996-12-01T17:00:00Z\"><link rel=\"canonical\" href=\"https://www.example.org/walk\">";
        let steps = got(&mut fetch, "200 OK", &foreign(head));
        assert_eq!(writes(&steps)[0], "library/aldaily/2026-12-14-a-long-walk.md", "filed by the day it was picked");
        let article = written(&steps[0]);
        let told = "title: A Long Walk\nsource: aldaily\nauthor: A. Writer\npublished: 1996-12-01\nurl: https://www.example.org/walk\n";
        assert!(
            article.contains(told) && article.contains("publication: The Review\n"),
            "by its page's own: {article}"
        );
        let picked = "pick example.org/walk example.org/walk\n";
        assert!(file(&steps, FEEDS).contains(picked), "and noted as the digest's pick");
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
        let steps = got(&mut fetch, "200 OK", &own("The text."));
        assert_eq!(writes(&steps), ["library/aeon/2026-12-14-second.md", FEEDS]);
        assert_eq!(
            gets(&steps),
            ["https://mirror.example/b"],
            "neither a kept article nor the new one is asked for again"
        );
        let steps =
            got(&mut fetch, "200 OK", &foreign("<link rel=\"canonical\" href=\"https://aeon.co/essays/first\">"));
        let is_article = |path: &&str| path.starts_with(library::LIBRARY);
        assert!(!writes(&steps).iter().any(is_article), "a page that names a kept article as itself is that article");
        let feeds = Feeds::parse(&file(&steps, FEEDS));
        let picked = ["aeon.co/essays/first", "aeon.co/essays/second"].map(|key| (key, vec![Source::ArtsLetters]));
        assert_eq!(feeds.pickers(), picked.into(), "each is marked as picked");
        assert_eq!(
            feeds.article("mirror.example/b"),
            "aeon.co/essays/first",
            "and the other address is known from then on"
        );
    }

    #[test]
    fn articles_of_one_title_have_a_file_each() {
        let items = ["first", "second", "third"].map(|name| ("Darkness", format!("https://aeon.co/essays/{name}")));
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&items.each_ref().map(|(title, link)| (*title, link.as_str()))));
        let page = own("The text.");
        let written: Vec<String> =
            items.iter().map(|_| writes(&got(&mut fetch, "200 OK", &page))[0].to_string()).collect();
        let expected = ["", "-2", "-3"].map(|number| format!("library/aeon/2026-12-14-darkness{number}.md"));
        assert_eq!(written, expected, "none is written over another");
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
        let steps = got(&mut fetch, "503 Busy", "");
        assert!(file(&steps, LAST).ends_with("kept 0\nfailed 1\nclosed 2\n"), "a server that is busy is no refusal");
        let kept = file(&steps, FEEDS);
        assert!(kept.contains("guid https://a.example/1\nguid https://b.example/2\n") && !kept.contains("c.example"));
        assert!(!kept.contains("etag"), "what failed is asked for next time");
    }

    #[test]
    fn piece_of_the_archive_comes_alone() {
        let piece = |url: &str| {
            let (title, author) = ("A Piece".into(), "B. Writer".into());
            Order::Piece(Source::Typewriter, Line { title, author, url: url.into(), ..Line::default() })
        };
        let asked = piece("http://example.org/piece");
        let (mut fetch, steps) = ordered(&asked, &index());
        assert_eq!(gets(&steps), ["https://example.org/piece"], "its page, over HTTPS, and no feed");
        let steps = got(&mut fetch, "200 OK", &foreign(""));
        let path = "library/tetw/2026-12-15-a-piece.md";
        assert_eq!(writes(&steps), [path, FEEDS], "filed by the day it was asked for, and no edition");
        assert!(
            written(&steps[0]).contains("author: B. Writer\n")
                && written(&steps[0]).contains("publication: example.org\n")
        );
        assert_eq!(steps.last().cloned(), over(&asked, Ok(())));

        let kept = piece("https://aeon.co/essays/first");
        let (_, steps) = ordered(&kept, &index());
        assert_eq!(steps.last().cloned(), over(&kept, Ok(())), "one that is kept is not asked for");

        let asked = piece("https://example.org/piece");
        let why = |head: &str, body: &str| got(&mut ordered(&asked, "").0, head, body).pop();
        let lacks = |why: &str| over(&asked, Err(why));
        assert_eq!(why("403 Forbidden", ""), lacks("example.org refused with 403."));
        assert_eq!(why("200 OK", "<p>Log in.</p>"), lacks("example.org holds no article."));
        assert_eq!(why("500 Oops", ""), lacks("example.org failed with 500."));

        let (mut fetch, _) = ordered(&asked, "");
        let steps = got(&mut fetch, "301 Moved\r\nLocation: https://www.example.org/", "");
        assert_eq!(gets(&steps), ["https://www.example.org/"]);
        let gone = got(&mut fetch, "200 OK", &foreign("")).pop();
        assert_eq!(gone, lacks("example.org holds no article."), "a page that is gone leads on to its site's front");
        let front = piece("https://example.org/");
        let steps = got(&mut ordered(&front, "").0, "200 OK", &foreign(""));
        assert_eq!(writes(&steps)[0], path, "which is kept where it is what was asked for");
    }

    #[test]
    fn list_brings_its_stories() {
        let list = Order::List { url: "https://news.ycombinator.com/news".into(), is_new: true };
        let story = |link: &str, title: &str| {
            format!(
                "<span class=\"titleline\"><a href=\"{link}\">{title}</a></span><span class=\"score\">9 points</span>"
            )
        };
        let page =
            [story("https://a.example/1", "One"), story("item?id=2", "Two"), story("https://c.example/3", "Three")];
        let (mut fetch, steps) = ordered(&list, "");
        assert_eq!(gets(&steps), ["https://news.ycombinator.com/news"]);
        let steps = got(&mut fetch, "200 OK", &page.concat());
        let path = "state/archive/news-ycombinator-com-news";
        let shelf = Shelf::parse(&file(&steps, path));
        assert_eq!((shelf.fetched, shelf.lines.len()), (NOW, 3), "the list is kept with its moment");
        assert!(steps.contains(&Step::Tell), "and told of before its stories");
        assert_eq!(gets(&steps), ["https://a.example/1"]);
        let steps = got(&mut fetch, "402 Payment Required", "");
        assert_eq!(gets(&steps), ["https://c.example/3"], "a thread of its own comes when it is tapped");
        let steps = got(&mut fetch, "200 OK", &foreign(""));
        assert_eq!(steps.last().cloned(), over(&list, Ok(())), "a story that does not open is no failure of the list");
        let feeds = Feeds::parse(&file(&steps, FEEDS));
        assert_eq!(feeds.open(Source::HackerNews, &shelf).count(), 0, "each is dealt with");

        let why = |head: &str, body: &str| got(&mut ordered(&list, "").0, head, body).pop();
        assert_eq!(why("200 OK", "<p>Nothing.</p>"), over(&list, Err(NO_LIST)), "a page of another form");
        assert_eq!(why("503 Busy", ""), over(&list, Err("news.ycombinator.com failed with 503.")));

        let further = Order::List { url: "http://tetw.org/Life".into(), is_new: true };
        assert_eq!(gets(&ordered(&further, "").1), ["https://tetw.org/Life"], "a list too is asked for over HTTPS");
    }

    #[test]
    fn fetch_that_is_stopped_leaves_the_rest_for_the_next() {
        let (mut fetch, _) = begun("");
        let items =
            [("First Piece", "https://aeon.co/essays/first"), ("Second Piece", "https://aeon.co/essays/second")];
        got(&mut fetch, "200 OK\r\nETag: \"v1\"", &feed(&items));
        fetch.stop(&Order::Edition);
        let steps = got(&mut fetch, "200 OK", &own("The text of it."));
        assert_eq!(writes(&steps), [FEEDS, LAST], "the answer that was still out is not read");
        assert_eq!(file(&steps, FEEDS), format!("feed {AEON}\nfetched {NOW}\n"), "the feed is asked for whole again");
        assert_eq!(steps.last().cloned(), over(&Order::Edition, Ok(())));
    }

    #[test]
    fn order_that_was_stopped_is_filled_when_it_is_asked_for_again() {
        let list = |name: &str| Order::List { url: format!("https://news.ycombinator.com/{name}"), is_new: true };
        let (mut fetch, _) = ordered(&list("news"), "");
        fetch.stop(&list("news"));
        for name in ["best", "news"] {
            fetch.take(&list(name), "", "");
        }
        let is_over = |steps: &[Step], order: &Order| steps.contains(&over(order, Ok(())).expect("its end"));
        let steps = got(&mut fetch, "200 OK", "");
        assert!(is_over(&steps, &list("news")), "what was given up is told to be over: {steps:?}");
        assert_eq!(gets(&steps), ["https://news.ycombinator.com/news"], "before what was asked for earlier");
        let steps = got(&mut fetch, "503 Busy", "");
        assert!(steps.contains(&over(&list("news"), Err("news.ycombinator.com failed with 503.")).expect("its end")));
        assert_eq!(gets(&steps), ["https://news.ycombinator.com/best"]);

        let (mut fetch, _) = begun("");
        fetch.stop(&Order::Edition);
        fetch.take(&Order::Edition, "", "");
        assert_eq!(got(&mut fetch, "200 OK", ""), [Step::Clock], "an edition is dated anew");
        let steps = fetch.step(Outcome::ClockSet { is_set: true, now: NOW });
        assert!(is_over(&steps, &Order::Edition) && gets(&steps) == [Source::Quanta.feed()], "and asks every feed");
    }

    #[test]
    fn what_is_out_keeps_its_day_when_an_edition_is_asked_for() {
        let url = String::from("http://textfiles.com/a.txt");
        let text = Order::Piece(Source::TextFiles, Line { title: "A".into(), url, ..Line::default() });
        let (mut fetch, _) = ordered(&text, "");
        fetch.take(&Order::Edition, "", "");
        let steps = got(&mut fetch, "200 OK", "It was late.");
        assert_eq!(writes(&steps)[0], "library/textfiles/2026-12-15-a.md");
        assert_eq!(steps.last(), Some(&Step::Clock), "which is set before the first feed is asked for");
    }

    #[test]
    fn piece_that_was_deleted_meanwhile_comes_again() {
        let url = String::from("https://aeon.co/essays/first");
        let piece = Order::Piece(Source::Typewriter, Line { title: "First".into(), url, ..Line::default() });
        for (before, now, is_asked) in [(index(), "", true), (String::new(), &*index(), false)] {
            let (mut fetch, _) = of_sources(&[Source::Aeon], "", &before);
            fetch.take(&piece, now, "");
            let steps = got(&mut fetch, "304 Not Modified", "");
            assert_eq!(gets(&steps).len(), usize::from(is_asked), "what the index says last holds: {steps:?}");
        }
        let (mut fetch, _) = begun("");
        let second = feed(&[("Second", "https://aeon.co/essays/second")]);
        for (head, body) in [("200 OK", second.as_str()), ("503 Busy", "")] {
            fetch.take(&piece, "", "");
            let steps = got(&mut fetch, head, body);
            assert_eq!(gets(&steps), ["https://aeon.co/essays/first"], "also one that the same fetch brought");
            assert_eq!(writes(&got(&mut fetch, "200 OK", &own("The text.")))[0], "library/aeon/2026-12-15-first.md");
        }
    }

    #[test]
    fn article_that_is_not_written_ends_its_order_and_comes_with_the_next() {
        let (mut fetch, _) = begun("");
        let items =
            [("First Piece", "https://aeon.co/essays/first"), ("Second Piece", "https://aeon.co/essays/second")];
        got(&mut fetch, "200 OK\r\nETag: \"v1\"", &feed(&items));
        let steps = fetch.step(Outcome::Got(Some(&response("200 OK", own("The text of it.").as_bytes()))));
        assert!(matches!(steps.as_slice(), [Step::Keep(_)]), "nothing goes on before its files are written: {steps:?}");
        let steps = fetch.step(Outcome::Kept(false));
        assert_eq!(steps[0], Step::Log("fetch: aeon First Piece is not kept".into()));
        assert_eq!(file(&steps, FEEDS), format!("feed {AEON}\nfetched {NOW}\n"), "neither is dealt with");
        assert!(file(&steps, LAST).ends_with("kept 0\nfailed 0\nclosed 0\n"));
        assert_eq!(steps.last().cloned(), over(&Order::Edition, Err(NOT_KEPT)), "and the reader is told why");
    }

    #[test]
    fn what_a_feed_says_stays_on_its_line() {
        let feed = "<item><guid>a\nb</guid><link>https://aeon.co/essays/\nfirst</link></item>";
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK\r\nETag: \"v\n1\"", feed);
        let steps = got(&mut fetch, "200 OK", &own("The text of it."));
        assert!(written(&steps[0]).contains("\nurl: https://aeon.co/essays/first\n"), "an address without its break");
        let kept = file(&steps, FEEDS);
        assert_eq!(kept, format!("feed {AEON}\netag \"v 1\"\nfetched {NOW}\nguid a b\n"));
        let steps = got(&mut begun(&kept).0, "200 OK", feed);
        assert_eq!(steps[0], Step::Log(format!("fetch: {AEON} 1 items, 0 new")), "and is known by it");

        let title = "a".repeat(lines::FIELD_MOST);
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &super::tests::feed(&[(&[&title, "b"].concat(), "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "200 OK", &own("The text of it."));
        assert!(written(&steps[0]).contains(&format!("title: {title}\n")), "a title is as long as a field");
        assert!(steps.contains(&Step::Log(format!("fetch: aeon {title}"))), "also in the log");
    }

    #[test]
    fn page_is_no_longer_than_an_answer_whatever_its_bytes_stand_for() {
        let read = |unread: usize| {
            let (mut fetch, _) = begun("");
            got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
            let page = [b"<!--".to_vec(), vec![0x80; unread], b"-->".to_vec(), own("The text of it.").into_bytes()];
            got(&mut fetch, "200 OK", &page.concat())[0].clone()
        };
        assert!(matches!(read(9), Step::Write { .. }));
        assert_eq!(read(MOST / 3), Step::Log("fetch: https://aeon.co/essays/first holds no article".into()));
    }

    #[test]
    fn old_text_comes_in_the_clear_as_what_it_is() {
        let line = Line {
            title: "Caf\u{E9} Tales".into(),
            url: "http://textfiles.com/stories/cafe.txt".into(),
            published: "1990".into(),
            ..Line::default()
        };
        let (mut fetch, steps) = ordered(&Order::Piece(Source::TextFiles, line.clone()), "");
        assert_eq!(gets(&steps), ["http://textfiles.com/stories/cafe.txt"], "the site answers over nothing else");
        let steps = got(&mut fetch, "200 OK", b"It was late in the caf\x82.\r\n\x1A");
        assert_eq!(writes(&steps)[0], "library/textfiles/2026-12-15-caf-tales.md");
        let file = written(&steps[0]);
        assert!(file.contains("published: 1990\n") && file.contains("publication: textfiles.com\n"), "{file}");
        assert!(file.ends_with("---\n\nIt was late in the caf\u{E9}.\n"), "{file}");

        let line = Line { url: "https://example.org/notes".into(), ..line };
        let (mut fetch, _) = ordered(&Order::Piece(Source::HackerNews, line), "");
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
        assert_eq!(steps[0], Step::Log(format!("fetch: {AEON} unchanged")));
        assert_eq!((gets(&steps).len(), writes(&steps)), (0, vec![FEEDS, LAST]));

        let (mut fetch, _) = begun(&kept);
        let steps = got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        assert_eq!(steps[0], Step::Log(format!("fetch: {AEON} 1 items, 0 new")));
        assert_eq!(gets(&steps).len(), 0, "a kept item is no new article");

        let kept = format!("{kept}guid https://aeon.co/essays/before\n");
        let guids = |items: &[(&str, &str)]| {
            let steps = got(&mut begun(&kept).0, "200 OK", &feed(items));
            file(&steps, FEEDS).matches("guid ").count()
        };
        assert_eq!(guids(&[("First Piece", "https://aeon.co/essays/first")]), 1, "what is listed no more is forgotten");
        assert_eq!(guids(&[]), 2, "but not by an answer that lists nothing");
    }

    #[test]
    fn what_fails_is_left_for_the_next_edition() {
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK\r\nETag: \"v1\"", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "500 Oops", "");
        assert_eq!(steps[0], Step::Log("fetch: https://aeon.co/essays/first failed with 500".into()));
        assert_eq!(
            file(&steps, FEEDS),
            format!("feed {AEON}\nfetched {NOW}\n"),
            "neither the item nor the feed's mark is kept, so the next fetch sees the item again"
        );
        assert!(file(&steps, LAST).ends_with("kept 0\nfailed 1\nclosed 0\n"));

        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "200 OK", "<p>Watch the film.</p>");
        assert_eq!(steps[0], Step::Log("fetch: https://aeon.co/essays/first holds no article".into()));
        let kept = format!("feed {AEON}\nfetched {NOW}\nguid https://aeon.co/essays/first\n");
        assert_eq!(file(&steps, FEEDS), kept, "a page that answered without an article is not asked for again");
        assert!(file(&steps, LAST).ends_with("kept 0\nfailed 0\nclosed 0\n"), "and is no failure");
        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let image = "<meta property=\"og:image\" content=\"https://images.example.org/lead\">";
        got(&mut fetch, "200 OK", &[image, &own("Text.")].concat());
        let steps = got(&mut fetch, "200 OK", "no picture");
        assert_eq!(steps[0], Step::Log("fetch: https://images.example.org/lead gave no picture".into()));
        assert_eq!(writes(&steps)[0], "library/aeon/2026-12-14-first-piece.md", "the article is kept without it");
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
        assert_eq!(gets(&steps).len(), 0, "nothing is followed out of HTTPS");
        let text = Line { title: "A".into(), url: "http://textfiles.com/a.txt".into(), ..Line::default() };
        let (mut fetch, _) = ordered(&Order::Piece(Source::TextFiles, text), "");
        for (to, asked) in [
            ("http://www.textfiles.com/b.txt", "http://www.textfiles.com/b.txt"),
            ("http://example.org/c", "https://example.org/c"),
        ] {
            let steps = got(&mut fetch, &format!("301 Moved\r\nLocation: {to}"), "");
            assert_eq!(gets(&steps), [asked], "and from the clear into it, where the site has it");
        }
    }

    #[test]
    fn no_network_is_no_edition() {
        let mut fetch = Fetch::new("", "", 8);
        fetch.take(&Order::Edition, "", "");
        fetch.step(Outcome::Begun);
        let steps = fetch.step(Outcome::Joined(false));
        assert!(writes(&steps).is_empty(), "the edition's file stays as it was, so that the fetch is still due");
        assert_eq!(steps.last().cloned(), over(&Order::Edition, Err(NO_NETWORK)), "and it says why");
    }
}
