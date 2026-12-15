use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::base::lines;
use crate::base::time::{self, Zone};
use crate::domain::library::{self, Article};
use crate::domain::reader;
use crate::domain::settings::Settings;
use crate::domain::sources::Source;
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
const KEPT: &str = "kept";
const FAILED: &str = "failed";

/// What the last fetch that reached a network did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edition {
    /// When it ended, in seconds of UTC; 0 before the first.
    pub fetched: i64,
    /// The articles it kept, and the requests that failed.
    pub kept: usize,
    pub failed: usize,
}

impl Edition {
    pub fn parse(file: &str) -> Self {
        let value = |key: &str| lines::pairs(file).find(|(name, _)| *name == key).map_or("", |(_, value)| value);
        Self {
            fetched: value(FETCHED).parse().unwrap_or(0),
            kept: value(KEPT).parse().unwrap_or(0),
            failed: value(FAILED).parse().unwrap_or(0),
        }
    }

    pub fn write(&self) -> String {
        format!("{FETCHED} {}\n{KEPT} {}\n{FAILED} {}\n", self.fetched, self.kept, self.failed)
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
        }
        file
    }

    fn of(&mut self, url: &str) -> &mut Kept {
        let at = self.0.iter().position(|feed| feed.url == url).unwrap_or_else(|| {
            self.0.push(Kept { url: url.into(), ..Kept::default() });
            self.0.len() - 1
        });
        &mut self.0[at]
    }
}

/// What a fetch has the shell do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Print a line to the log.
    Log(String),
    /// Bring Wi-Fi up and join a known network; the outcome is `Joined`.
    Join,
    /// Set the clocks by the time servers; the outcome is `ClockSet`.
    Clock,
    /// Get an address with these headers; the outcome is `Got`.
    Get { url: Url, headers: Vec<(String, String)> },
    /// Write a file at this path from the home.
    Write { path: String, bytes: Vec<u8> },
    /// Take Wi-Fi down; the outcome is `Left`.
    Leave,
    /// The fetch is over.
    Done,
}

/// How the step before went.
#[derive(Clone, Copy, Debug)]
pub enum Outcome<'a> {
    /// Nothing was done yet.
    Begun,
    Joined(bool),
    /// Whether the clocks were set, and what they show: seconds of UTC.
    ClockSet {
        is_set: bool,
        now: i64,
    },
    /// The answer, or none where the request failed.
    Got(Option<&'a Response>),
    /// Wi-Fi is down, at this second of UTC.
    Left {
        now: i64,
    },
}

/// An article whose page is read and whose lead image is still to come.
struct Draft {
    source: Source,
    item: Item,
    body: String,
}

/// What is asked of an address.
enum Job {
    Feed(Source),
    Page(Source, Item),
    Image(Draft),
}

/// An edition's fetch: a state machine that asks for one effect at a time.
pub struct Fetch {
    feeds: Feeds,
    zone: Zone,
    /// The width of the panel the lead images are made ready for.
    width: usize,
    now: i64,
    has_joined: bool,
    waiting: VecDeque<(Job, Url)>,
    /// What is being got, the address it has reached, and how often it was sent on.
    getting: Option<(Job, Url, usize)>,
    kept: usize,
    failed: usize,
}

impl Fetch {
    /// A fetch of every source's feed, from the feeds' file and the settings' file, for a panel of a width.
    pub fn new(feeds: &str, settings: &str, width: usize) -> Self {
        let jobs = Source::ALL.into_iter().filter_map(|source| Some((Job::Feed(source), Url::parse(source.feed())?)));
        Self {
            feeds: Feeds::parse(feeds),
            zone: Settings::parse(settings).zone(),
            width,
            now: 0,
            has_joined: false,
            waiting: jobs.collect(),
            getting: None,
            kept: 0,
            failed: 0,
        }
    }

    /// Takes how the last step went and gives the steps that follow, the last of them the one whose outcome comes next.
    pub fn step(&mut self, outcome: Outcome) -> Vec<Step> {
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
                if let Some(to) = onward.filter(|to| to.is_secure && hops < MOST_REDIRECTS) {
                    let step = self.get(&job, &to);
                    self.getting = Some((job, to, hops + 1));
                    return vec![step];
                }
                let mut steps = self.got(job, &url, response);
                steps.extend(self.next());
                steps
            }
            Outcome::Left { now } => {
                let mut steps = vec![Step::Write { path: FEEDS.into(), bytes: self.feeds.write().into_bytes() }];
                if self.has_joined {
                    let edition = Edition { fetched: now, kept: self.kept, failed: self.failed };
                    steps.push(Step::Write { path: LAST.into(), bytes: edition.write().into_bytes() });
                }
                steps.push(Step::Log(format!("fetch ends: {} kept, {} failed", self.kept, self.failed)));
                steps.push(Step::Done);
                steps
            }
        }
    }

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

    /// The step that gets what waits next; once nothing waits, the network is left.
    fn next(&mut self) -> Vec<Step> {
        match self.waiting.pop_front() {
            Some((job, url)) => {
                let step = self.get(&job, &url);
                self.getting = Some((job, url, 0));
                vec![step]
            }
            None => vec![Step::Leave],
        }
    }

    /// What an answer makes of its job.
    fn got(&mut self, job: Job, url: &Url, response: Option<&Response>) -> Vec<Step> {
        let status = response.map(|response| response.status);
        let text = || response.map(|response| String::from_utf8_lossy(&response.body).into_owned()).unwrap_or_default();
        let failed = |status: Option<u16>| match status {
            Some(status) => format!("fetch: {url} failed with {status}"),
            None => format!("fetch: {url} failed"),
        };
        match (job, response.filter(|response| response.status == OK)) {
            (Job::Feed(source), _) if status == Some(NOT_MODIFIED) => {
                self.feeds.of(source.feed()).fetched = self.now;
                vec![Step::Log(format!("fetch: {url} unchanged"))]
            }
            (Job::Feed(source), Some(response)) => {
                let items = rss::items(&text());
                let header = |name: &str| response.header(name).unwrap_or_default().to_string();
                let kept = self.feeds.of(source.feed());
                (kept.etag, kept.modified, kept.fetched) = (header("ETag"), header("Last-Modified"), self.now);
                let fresh: Vec<&Item> = items.iter().filter(|item| !kept.guids.contains(&item.guid)).collect();
                let told = format!("fetch: {url} {} items, {} new", items.len(), fresh.len());
                let pages = fresh
                    .into_iter()
                    .filter_map(|item| Some((Job::Page(source, item.clone()), Url::parse(&item.link)?)));
                self.waiting.extend(pages);
                vec![Step::Log(told)]
            }
            (Job::Page(source, item), Some(_)) => match reader::extract(source, &text()) {
                Some(extract) => {
                    let draft = Draft { source, item, body: extract.markdown };
                    match extract.image.as_deref().and_then(Url::parse).filter(|image| image.is_secure) {
                        Some(image) => {
                            self.waiting.push_front((Job::Image(draft), image));
                            Vec::new()
                        }
                        None => self.write(draft, None),
                    }
                }
                // A page without an article, as a video's or a paywall's, is not asked for again.
                None => {
                    self.feeds.of(source.feed()).guids.push(item.guid);
                    vec![Step::Log(format!("fetch: {url} holds no article"))]
                }
            },
            (Job::Image(draft), image) => {
                let image = image
                    .map(|image| image.body.as_slice())
                    .and_then(|image| Some((library::image_ending(image)?, image, library::lead(image, self.width)?)));
                let mut steps = Vec::new();
                if image.is_none() {
                    self.failed += 1;
                    steps.push(Step::Log(format!("fetch: {url} gave no picture")));
                }
                steps.extend(self.write(draft, image));
                steps
            }
            // A source that a failed request leaves an article of unkept is asked for its whole feed again next time.
            (Job::Feed(source) | Job::Page(source, _), None) => {
                self.failed += 1;
                let kept = self.feeds.of(source.feed());
                (kept.etag, kept.modified) = (String::new(), String::new());
                vec![Step::Log(failed(status))]
            }
        }
    }

    /// The steps that write an article's file, with its lead image as it came and as it is shown where one came.
    fn write(&mut self, draft: Draft, image: Option<(&str, &[u8], Vec<u8>)>) -> Vec<Step> {
        let Draft { source, item, body } = draft;
        let published = time::feed_date(&item.published).unwrap_or_else(|| self.zone.day(self.now));
        let mut article = Article {
            title: &item.title,
            source: source.name(),
            author: &item.author,
            published: &published,
            url: &item.link,
            guid: &item.guid,
            image: None,
            body: &body,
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
        steps.push(Step::Log(format!("fetch: {} {}", source.name(), item.title)));
        self.kept += 1;
        self.feeds.of(source.feed()).guids.push(item.guid);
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

    /// A fetch of Aeon's feed alone, begun and joined, with the step that gets the feed.
    fn begun(feeds: &str) -> (Fetch, Vec<Step>) {
        let mut fetch = Fetch::new(feeds, "", 8);
        fetch.waiting.retain(|(job, _)| matches!(job, Job::Feed(Source::Aeon)));
        fetch.step(Outcome::Begun);
        fetch.step(Outcome::Joined(true));
        let steps = fetch.step(Outcome::ClockSet { is_set: true, now: NOW });
        (fetch, steps)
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
        let file = "feed https://example.org/a\netag \"v1\"\nmodified Mon, 14 Dec 2026 15:18:38 GMT\nfetched 1797352861\nguid one\nguid two\nfeed https://example.org/b\n";
        let feeds = Feeds::parse(file);
        assert_eq!((feeds.0[0].guids.as_slice(), feeds.0[0].fetched), (&["one".into(), "two".into()][..], NOW));
        assert_eq!(feeds.write(), file, "the feeds' file reads back as what wrote it");
        let edition = Edition { fetched: NOW, kept: 12, failed: 1 };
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
        assert_eq!(written(&steps[1]), format!("fetched {}\nkept 2\nfailed 0\n", NOW + 9), "and what this one did");
        assert_eq!(steps[2..], [Step::Log("fetch ends: 2 kept, 0 failed".into()), Step::Done]);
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
        assert_eq!(steps[2], Step::Log("fetch ends: 0 kept, 1 failed".into()));

        let (mut fetch, _) = begun("");
        got(&mut fetch, "200 OK", &feed(&[("First Piece", "https://aeon.co/essays/first")]));
        let steps = got(&mut fetch, "200 OK", "<p>Watch the film.</p>");
        assert_eq!(steps[0], Step::Log("fetch: https://aeon.co/essays/first holds no article".into()));
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(
            (written(&steps[0]), &steps[2]),
            (
                format!("feed {AEON}\nfetched {NOW}\nguid https://aeon.co/essays/first\n"),
                &Step::Log("fetch ends: 0 kept, 0 failed".into())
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
        let mut fetch = Fetch::new("", "", 8);
        fetch.step(Outcome::Begun);
        assert_eq!(fetch.step(Outcome::Joined(false)), [Step::Log("fetch: no network".into()), Step::Leave]);
        let steps = fetch.step(Outcome::Left { now: NOW });
        assert_eq!(writes(&steps), [FEEDS], "the edition's file stays as it was, so that the fetch is still due");
    }
}
