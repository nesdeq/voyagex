use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use crate::base::time::Zone;
use crate::domain::archive::{self, Line, Shelf};
use crate::domain::edition::{Edition, Feeds};
use crate::domain::library::{Index, Section};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{EFFORTS, Language, Settings, Theme};
use crate::domain::sources::{Kind, Source};
use crate::net::http::Url;
use crate::net::wpa::{Network, Seen};
use crate::session::{self, Ending};
use crate::ui::job::Job;
use crate::ui::screens::listing;
use crate::ui::screens::menu::Row;

const NEVER: &str = "none yet";
const GIGABYTE: u64 = 1_000_000_000;
/// The names of the front page's groups: the article to go on with, the others by their date, and what was opened from the archives.
const BEGUN: &str = "Continue reading";
const LATEST: &str = "Latest";
const OPENED: &str = "Opened from here, latest first";
/// The word that leads from the first list of Hacker News to the others.
const LISTS: &str = "Lists";
const FETCHING: &str = "New articles are being fetched.";

/// A page of rows: the front page, a shelf of an archive, or one of the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The section that is open.
    Front,
    /// The last of these shelves, each by its name and its address, opened from the one before it; the first is its archive's.
    Shelf(Vec<(String, String)>),
    Root,
    Theme,
    Sources,
    /// The articles of one source.
    Source(Source),
    Briefs,
    Model,
    Effort,
    Language,
    Wifi,
    /// A network the Kindle knows, by its name.
    Known(String),
    /// The networks the last scan saw.
    Seen,
    Device,
    /// The way back to Amazon's interface.
    Stock,
}

/// What a tap on a row asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Open(Page),
    /// Open a section of the front page.
    Section(Section),
    /// Open the article at this place in the index.
    Read(usize),
    Theme(Theme),
    Model(String),
    Effort(&'static str),
    Language(Language),
    Run(Job),
    /// Have the passphrase of this network typed, and join it.
    Type(String),
    Forget(String),
    End(Ending),
}

/// What the pages tell of.
pub struct Facts<'a> {
    pub settings: &'a Settings,
    pub index: &'a Index,
    pub edition: &'a Edition,
    pub feeds: &'a Feeds,
    pub networks: &'a [Network],
    pub seen: &'a [Seen],
    pub models: &'a [String],
    /// The shelf that is open.
    pub shelf: &'a Shelf,
    /// The addresses of the pieces that did not come when they were asked for, each with why.
    pub lacking: &'a [(String, String)],
    pub supply: Option<Supply>,
    /// The bytes the userstore has free, and how many it holds.
    pub storage: (u64, u64),
    /// What runs on the network.
    pub running: Option<&'a Job>,
    /// Seconds of UTC.
    pub now: i64,
}

/// A moment on the zone's clocks, as `2026-12-15 17:41`.
fn moment(zone: &Zone, utc: i64) -> String {
    if utc == 0 { NEVER.into() } else { format!("{} {}", zone.day(utc), zone.time(utc)) }
}

fn gigabytes(bytes: u64) -> String {
    let tenths = bytes * 10 / GIGABYTE;
    format!("{}.{} GB", tenths / 10, tenths % 10)
}

/// The battery's charge, and whether a cable is plugged in.
pub fn battery(supply: Option<Supply>) -> String {
    match supply {
        Some(supply) if supply.is_cabled => format!("{} %, on the cable", supply.percent),
        Some(supply) => format!("{} %", supply.percent),
        None => "not read".into(),
    }
}

/// Rows that stand one under the other in a group of this name.
fn grouped(group: &str, rows: impl Iterator<Item = (Row, Act)>) -> impl Iterator<Item = (Row, Act)> {
    rows.enumerate().map(move |(place, (row, act))| (row.under_group(if place == 0 { group } else { "" }), act))
}

impl Facts<'_> {
    /// The article at a place in the index as a row.
    fn article(&self, at: usize) -> (Row, Act) {
        (listing::article(&self.index.entries[at]), Act::Read(at))
    }

    /// The rows of the section that is open: what comes by itself, by its date, under the article to go on with; or the archives over what was opened from them.
    fn front(&self) -> Vec<(Row, Act)> {
        let (entries, section) = (&self.index.entries, self.settings.section);
        let mut held: Vec<usize> = (0..entries.len()).filter(|at| entries[*at].section() == section).collect();
        match section {
            Section::Magazines => {
                let begun = self.index.begun(section);
                held.retain(|at| Some(*at) != begun);
                let begun = grouped(BEGUN, begun.into_iter().map(|at| self.article(at)));
                begun.chain(grouped(LATEST, held.into_iter().map(|at| self.article(at)))).collect()
            }
            Section::Archives => {
                held.sort_by_key(|at| Reverse(entries[*at].opened));
                let archives = Source::ALL.into_iter().filter(|source| source.kind() == Kind::Archive).map(|source| {
                    let row = Row { said: source.about().into(), ..Row::new(source.title(), "") };
                    (row, Act::Open(Page::archive(source)))
                });
                archives.chain(grouped(OPENED, held.into_iter().map(|at| self.article(at)))).collect()
            }
        }
    }

    /// A piece of an archive as a row: an article the library holds is shown and read as everywhere, any other is fetched.
    fn piece(&self, source: Source, line: &Line) -> (Row, Act) {
        let key = line.key();
        let key = self.feeds.article(&key);
        if let Some(at) = self.index.entries.iter().position(|entry| entry.key == key) {
            return self.article(at);
        }
        let lack = self.lacking.iter().find(|(url, _)| *url == line.url).map(|(_, why)| why);
        let is_coming = matches!(self.running, Some(Job::Piece(_, coming)) if coming.url == line.url);
        // Who wrote a piece that its list does not say it of may stand on its page.
        let facts = vec![line.author.clone(), line.length.clone()];
        let (detail, under) = match (is_coming, lack) {
            (true, _) => ("Loading", facts),
            (false, Some(why)) => ("Not readable", vec![why.clone()]),
            (false, None) => ("Online", facts),
        };
        let over = vec![line.place(), line.published.clone()];
        let row = Row { over, said: line.said.clone(), under, ..Row::new(&line.title, detail) };
        (row, Act::Run(Job::Piece(source, line.clone())))
    }

    /// A source as a row: how many articles there are of it, and since when it is silent where it did not answer the last fetch.
    fn source(&self, source: Source) -> (Row, Act) {
        let zone = self.settings.zone();
        let answered = self.feeds.0.iter().find(|feed| feed.url == source.feed()).map_or(0, |feed| feed.fetched);
        let is_silent = answered != 0 && zone.day(answered) < zone.day(self.edition.fetched);
        let said = if is_silent { format!("Last answered {}", zone.day(answered)) } else { String::new() };
        let row = Row { said, ..Row::new(source.title(), &listing::count(self.index, source)) };
        (row, Act::Open(Page::Source(source)))
    }
}

impl Page {
    /// The first shelf of an archive; of one whose lists are known, the first of these.
    pub fn archive(source: Source) -> Self {
        let first = Shelf::known(source.feed()).and_then(|lists| Some(lists.lines.into_iter().next()?.url));
        Self::Shelf(vec![(source.title().into(), first.unwrap_or_else(|| source.feed().into()))])
    }

    /// The page that tells how a piece of work goes; none for what the archive's own page tells of.
    pub fn of(job: &Job) -> Option<Self> {
        match job {
            Job::Scan | Job::Join(_) => Some(Self::Wifi),
            Job::Models | Job::Brief(_) => Some(Self::Briefs),
            Job::Fetch => Some(Self::Sources),
            Job::Shelf(_) | Job::Piece(..) => None,
        }
    }

    /// Whether it is a page of the settings.
    pub fn is_setting(&self) -> bool {
        !matches!(self, Self::Front | Self::Shelf(_))
    }

    /// The address of the shelf it shows.
    pub fn shelf(&self) -> Option<&str> {
        if let Self::Shelf(trail) = self { trail.last().map(|(_, url)| url.as_str()) } else { None }
    }

    /// The page a step back leads to; none from the front page and from the first of the settings.
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::Front | Self::Root => None,
            Self::Shelf(trail) if trail.len() > 1 => Some(Self::Shelf(trail[..trail.len() - 1].into())),
            Self::Shelf(_) => Some(Self::Front),
            Self::Source(_) => Some(Self::Sources),
            Self::Known(_) | Self::Seen => Some(Self::Wifi),
            Self::Model | Self::Effort | Self::Language => Some(Self::Briefs),
            Self::Stock => Some(Self::Device),
            _ => Some(Self::Root),
        }
    }

    pub fn title(&self) -> String {
        let title = match self {
            Self::Front => "Voyagex",
            Self::Shelf(trail) => trail.last().map_or("", |(title, _)| title.as_str()),
            Self::Root => "Settings",
            Self::Theme => "Theme",
            Self::Sources => "Sources",
            Self::Source(source) => source.title(),
            Self::Briefs => "Briefs",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Language => "Language",
            Self::Wifi | Self::Known(_) | Self::Seen => "Wi-Fi",
            Self::Device => "Device",
            Self::Stock => "Amazon\u{2019}s interface",
        };
        title.into()
    }

    /// What the page says over its rows; nothing on most.
    pub fn note(&self, facts: &Facts) -> String {
        let zone = facts.settings.zone();
        let is_bare = || facts.index.entries.iter().all(|entry| entry.section() != Section::Magazines);
        match (self, facts.running) {
            (Self::Front, _) if facts.settings.section == Section::Magazines && is_bare() => {
                let (hour, minute) = power::EDITION;
                format!(
                    "There is no article yet. New ones come every day at {hour:02}:{minute:02}, and with Fetch now in Settings, Sources."
                )
            }
            (Self::Sources, Some(Job::Fetch)) => FETCHING.into(),
            (Self::Sources, _) if facts.edition.fetched == 0 => "Nothing was fetched yet.".into(),
            (Self::Sources, _) => {
                let Edition { fetched, kept, failed, closed } = facts.edition;
                let told = moment(&zone, *fetched);
                format!("Last fetch {told}: {kept} new, {closed} not readable, {failed} failed.")
            }
            (Self::Source(source), _) if !facts.index.entries.iter().any(|entry| entry.is_from(*source)) => {
                "There is no article of it here.".into()
            }
            (Self::Wifi, Some(Job::Scan)) => "Looking for networks.".into(),
            (Self::Wifi, Some(Job::Join(network))) => format!("Joining {}.", network.ssid),
            (Self::Wifi, _) if facts.networks.is_empty() => "No network is known.".into(),
            (Self::Known(ssid), _) => ssid.clone(),
            (Self::Seen, _) if facts.seen.is_empty() => "No network was found.".into(),
            (Self::Briefs, Some(Job::Models)) => "Asking OpenAI for its models.".into(),
            (Self::Model, _) if facts.models.is_empty() => "OpenAI lists no model from version 6 on.".into(),
            (Self::Shelf(_), Some(Job::Shelf(url))) if self.shelf() == Some(url) => {
                "The list is being fetched.".into()
            }
            (Self::Stock, _) => "The Kindle restarts into Amazon\u{2019}s interface and stays with it. The way back is vx install from a computer.".into(),
            _ => String::new(),
        }
    }

    /// The word at the right of the page's foot with what a tap on it asks for; none while that runs.
    pub fn action(&self, running: Option<&Job>) -> Option<(&'static str, Act)> {
        let (word, job) = match self {
            Self::Shelf(trail) if *self == Self::archive(Source::HackerNews) => {
                let lists = (LISTS.into(), Source::HackerNews.feed().into());
                return Some((LISTS, Act::Open(Self::Shelf(trail.iter().cloned().chain([lists]).collect()))));
            }
            Self::Shelf(_) => ("Refresh", Job::Shelf(self.shelf().filter(|url| Shelf::known(url).is_none())?.into())),
            Self::Seen => ("Refresh", Job::Scan),
            Self::Wifi => ("Join another", Job::Scan),
            Self::Sources => ("Fetch now", Job::Fetch),
            _ => return None,
        };
        (running != Some(&job)).then_some((word, Act::Run(job)))
    }

    /// The page's rows, each with what a tap on it asks for.
    pub fn rows(&self, facts: &Facts) -> Vec<(Row, Act)> {
        let settings = facts.settings;
        let zone = settings.zone();
        let open = |page: Self, detail: &str| (Row::new(&page.title(), detail), Act::Open(page));
        let told = |label: &str, detail: &str| (Row::new(label, detail), Act::Nothing);
        match self {
            Self::Front => facts.front(),
            Self::Shelf(trail) => {
                let source = trail.first().and_then(|(_, url)| Source::of_page(&Url::parse(url)?));
                let source = source.unwrap_or(Source::Typewriter);
                let row = |line: &Line| {
                    let (row, act) = match line.is_shelf {
                        true => {
                            let further = (archive::title(line), line.url.clone());
                            let trail = trail.iter().cloned().chain([further]).collect();
                            let row = Row { said: line.said.clone(), ..Row::new(&line.title, "") };
                            (row, Act::Open(Self::Shelf(trail)))
                        }
                        false => facts.piece(source, line),
                    };
                    (row.under_group(&line.group), act)
                };
                facts.shelf.lines.iter().map(row).collect()
            }
            Self::Root => vec![
                open(Self::Theme, settings.theme.title()),
                open(Self::Sources, &format!("fetched {}", moment(&zone, facts.edition.fetched))),
                open(Self::Briefs, &settings.model),
                open(Self::Wifi, &format!("{} known", facts.networks.len())),
                open(Self::Device, &battery(facts.supply)),
            ],
            Self::Theme => {
                let choice = |theme: Theme| (Row::choice(theme.title(), theme == settings.theme), Act::Theme(theme));
                Theme::ALL.into_iter().map(choice).collect()
            }
            Self::Sources => {
                let of = |section: Section| {
                    let sources = Source::ALL.into_iter().filter(move |source| Section::of(*source) == section);
                    grouped(section.title(), sources.map(|source| facts.source(source)))
                };
                Section::ALL.into_iter().flat_map(of).collect()
            }
            Self::Source(source) => {
                let held = facts.index.entries.iter().enumerate().filter(|(_, entry)| entry.is_from(*source));
                held.map(|(at, _)| facts.article(at)).collect()
            }
            Self::Briefs => vec![
                (Row::new(&Self::Model.title(), &settings.model), Act::Run(Job::Models)),
                open(Self::Effort, settings.effort),
                open(Self::Language, settings.language.name()),
            ],
            Self::Model => {
                let choice = |id: &String| (Row::choice(id, *id == settings.model), Act::Model(id.clone()));
                facts.models.iter().map(choice).collect()
            }
            Self::Effort => {
                let choice = |effort| (Row::choice(effort, effort == settings.effort), Act::Effort(effort));
                EFFORTS.into_iter().map(choice).collect()
            }
            Self::Language => {
                let choice = |language: Language| {
                    (Row::choice(language.name(), language == settings.language), Act::Language(language))
                };
                Language::ALL.into_iter().map(choice).collect()
            }
            Self::Wifi => {
                let known = |network: &Network| {
                    (Row::new(&network.ssid, "known"), Act::Open(Self::Known(network.ssid.clone())))
                };
                facts.networks.iter().map(known).collect()
            }
            Self::Known(ssid) => vec![(Row::new("Forget this network", ""), Act::Forget(ssid.clone()))],
            Self::Seen => {
                let seen = |network: &Seen| {
                    let ssid = network.ssid.clone();
                    match network.is_keyed {
                        true => (Row::new(&ssid, "passphrase"), Act::Type(ssid)),
                        false => {
                            let row = Row::new(&ssid, "open");
                            (row, Act::Run(Job::Join(Network { ssid, passphrase: String::new() })))
                        }
                    }
                };
                facts.seen.iter().map(seen).collect()
            }
            Self::Device => {
                let (free, total) = facts.storage;
                let state = [
                    told("Battery", &battery(facts.supply)),
                    told("Storage", &format!("{} free of {}", gigabytes(free), gigabytes(total))),
                    told("Clock", &moment(&zone, facts.now)),
                    told("Version", session::VERSION),
                ];
                let power = [
                    (Row::new("Restart", ""), Act::End(Ending::Reboot)),
                    (Row::new("Power off", ""), Act::End(Ending::Poweroff)),
                    open(Self::Stock, ""),
                ];
                state.into_iter().chain(grouped("Power", power.into_iter())).collect()
            }
            Self::Stock => vec![(Row::new("Leave voyagex", ""), Act::End(Ending::Stock))],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::library::{Entry, Position, Progress};

    /// 2026-12-15 16:41:01 UTC.
    const NOW: i64 = 1_797_352_861;
    const DAY: i64 = 86_400;

    /// An article of a source, begun, and last opened at a moment.
    fn entry(source: Source, name: &str, published: &str, opened: i64) -> Entry {
        Entry {
            path: format!("library/{}/{name}.md", source.name()),
            source: source.name().into(),
            title: name.into(),
            published: published.into(),
            key: format!("aeon.co/{name}"),
            progress: Progress::Begun(Position::default(), 10),
            opened,
            ..Entry::default()
        }
    }

    /// The rows of a page with their acts, and what the page says, for a Kindle with one network, these articles and one fetch.
    fn set_of(page: &Page, section: Section, entries: &[Entry], running: Option<&Job>) -> (Vec<Row>, Vec<Act>, String) {
        let mut index = Index::default();
        entries.iter().for_each(|entry| index.add(entry.clone()));
        let line = |group: &str, title: &str, url: &str| Line {
            group: group.into(),
            title: title.into(),
            author: "B. Writer".into(),
            url: url.into(),
            is_shelf: url.contains("tetw.org"),
            published: "1996-12-01".into(),
            ..Line::default()
        };
        let shelf = Shelf {
            lines: vec![
                line("Time", "Kept", "http://aeon.co/a/"),
                line("", "Closed", "https://example.org/closed"),
                line("", "New", "https://example.org/new"),
                line("", "More", "https://tetw.org/Time"),
            ],
        };
        let feeds = format!(
            "feed https://aeon.co/feed.rss\nfetched {NOW}\nfeed https://nautil.us/feed/\nfetched {}\n",
            NOW - 3 * DAY
        );
        let facts = Facts {
            shelf: &shelf,
            lacking: &[("https://example.org/closed".into(), "example.org refused with 403.".into())],
            settings: &Settings { zone_rule: "CET-1".into(), section, ..Settings::default() },
            index: &index,
            edition: &Edition { fetched: NOW, kept: 3, failed: 1, closed: 2 },
            feeds: &Feeds::parse(&feeds),
            networks: &[Network { ssid: "Home".into(), passphrase: "x".into() }],
            seen: &[
                Seen { ssid: "Cafe".into(), level: -48, is_keyed: false },
                Seen { ssid: "Library".into(), level: -60, is_keyed: true },
            ],
            models: &["gpt-7-luna".into(), "gpt-6.1-terra".into()],
            supply: Some(Supply { percent: 87, millivolts: 4000, is_cabled: true }),
            storage: (2_640_000_000, 3_260_000_000),
            running,
            now: NOW,
        };
        let (rows, acts) = page.rows(&facts).into_iter().unzip();
        (rows, acts, page.note(&facts))
    }

    /// The same of one article of Aeon's, never opened.
    fn set(page: &Page, running: Option<&Job>) -> (Vec<Row>, Vec<Act>, String) {
        set_of(
            page,
            Section::Magazines,
            &[Entry { progress: Progress::Unread, ..entry(Source::Aeon, "a", "", 0) }],
            running,
        )
    }

    /// The same, of each row its label and its detail alone.
    fn shown(page: &Page, running: Option<&Job>) -> (Vec<(String, String)>, Vec<Act>, String) {
        let (rows, acts, said) = set(page, running);
        (rows.into_iter().map(|row| (row.label, row.detail)).collect(), acts, said)
    }

    fn row(label: &str, detail: &str) -> (String, String) {
        (label.into(), detail.into())
    }

    /// Of each row the name of its group and its label.
    fn groups(rows: &[Row]) -> Vec<(&str, &str)> {
        rows.iter().map(|row| (row.group.as_str(), row.label.as_str())).collect()
    }

    #[test]
    fn magazines_stand_by_their_date_under_the_one_to_go_on_with() {
        let entries = [
            entry(Source::Aeon, "new", "2026-12-15", 0),
            entry(Source::Aeon, "begun", "2026-12-01", 7),
            entry(Source::ThreeQuarks, "before", "2026-12-10", 5),
            entry(Source::HackerNews, "thread", "2026-12-14", 9),
        ];
        let (rows, acts, said) = set_of(&Page::Front, Section::Magazines, &entries, None);
        let expected = [("Continue reading", "begun"), ("Latest", "new"), ("", "before")];
        assert_eq!((groups(&rows), said.as_str()), (expected.into(), ""), "each once, and nothing of an archive");
        assert_eq!(acts[0], Act::Read(3), "at its place in the index");
        let (rows, _, _) = set_of(&Page::Front, Section::Magazines, &entries[..1], None);
        assert_eq!(groups(&rows), [("Latest", "new")], "without one to go on with there is no such group");
        let (rows, _, said) = set_of(&Page::Front, Section::Magazines, &entries[3..], None);
        assert!(rows.is_empty() && said.contains("06:30"), "an empty section says when articles come: {said}");
    }

    #[test]
    fn archives_stand_over_what_was_opened_from_them() {
        let entries = [
            entry(Source::TextFiles, "old", "1984-01-15", 9),
            entry(Source::HackerNews, "thread", "2026-12-14", 5),
            entry(Source::Aeon, "new", "2026-12-15", 12),
        ];
        let (rows, acts, _) = set_of(&Page::Front, Section::Archives, &entries, None);
        let expected = [
            ("", "Hacker News"),
            ("", "The Electric Typewriter"),
            ("", "textfiles.com"),
            ("Opened from here, latest first", "old"),
            ("", "thread"),
        ];
        assert_eq!(groups(&rows), expected);
        assert!(rows[..3].iter().all(|row| !row.said.is_empty()), "each with what it holds");
        let Act::Open(news) = &acts[0] else { panic!("an archive is opened: {:?}", acts[0]) };
        assert_eq!(news.shelf(), Some("https://news.ycombinator.com/news"), "at its stories, not at its lists");
        assert_eq!(news.parent(), Some(Page::Front));
        let Some(("Lists", Act::Open(lists))) = news.action(None) else { panic!("{:?}", news.action(None)) };
        assert_eq!((lists.parent().as_ref(), lists.action(None)), (Some(news), None), "which stand behind them");
    }

    #[test]
    fn first_page_leads_to_every_other() {
        let (rows, acts, _) = shown(&Page::Root, None);
        assert_eq!(rows[1], row("Sources", "fetched 2026-12-15 17:41"), "on the zone's clocks");
        assert_eq!((rows.len(), &rows[3]), (5, &row("Wi-Fi", "1 known")));
        for act in acts {
            let Act::Open(page) = act else { panic!("a page: {act:?}") };
            assert!(page.parent() == Some(Page::Root) && page.is_setting(), "{page:?} leads back");
        }
        assert_eq!(Page::Root.parent(), None, "from the first a step back leaves");
        assert_eq!(Page::Stock.parent(), Some(Page::Device));
    }

    #[test]
    fn pages_tell_the_kindles_state() {
        let (rows, acts, _) = shown(&Page::Device, None);
        assert_eq!(rows[0], row("Battery", "87 %, on the cable"));
        assert_eq!(rows[1], row("Storage", "2.6 GB free of 3.2 GB"));
        assert_eq!(rows[2], row("Clock", "2026-12-15 17:41"));
        assert_eq!(acts[4..], [Act::End(Ending::Reboot), Act::End(Ending::Poweroff), Act::Open(Page::Stock)]);
    }

    #[test]
    fn sources_tell_what_they_brought() {
        let (rows, acts, said) = set(&Page::Sources, None);
        assert_eq!(said, "Last fetch 2026-12-15 17:41: 3 new, 2 not readable, 1 failed.");
        let groups: Vec<&str> = rows.iter().map(|row| row.group.as_str()).collect();
        let expected = ["Magazines & Digests", "", "", "", "", "", "", "Aggregators & Archives", "", ""];
        assert_eq!(groups, expected, "under the names of their sections");
        assert_eq!((rows[3].detail.as_str(), rows[3].said.as_str()), ("1 article", ""));
        assert_eq!(rows[1].said, "Last answered 2026-12-12", "one that has fallen silent");
        assert_eq!(acts[3], Act::Open(Page::Source(Source::Aeon)), "each leads to its articles");
        assert_eq!(set(&Page::Source(Source::Aeon), None).1, [Act::Read(0)]);
        assert_eq!(set(&Page::Source(Source::Quanta), None).2, "There is no article of it here.");
        assert_eq!(Page::Sources.action(None), Some(("Fetch now", Act::Run(Job::Fetch))));
        assert_eq!(Page::Sources.action(Some(&Job::Fetch)), None, "once at a time");
        assert_eq!(set(&Page::Sources, Some(&Job::Fetch)).2, FETCHING);
    }

    #[test]
    fn shelf_tells_what_is_kept_and_what_is_closed() {
        let archive = Page::archive(Source::Typewriter);
        let (rows, acts, _) = set(&archive, None);
        let told: Vec<(&str, &str)> =
            rows[1..].iter().map(|row| (row.under.first().map_or("", String::as_str), row.detail.as_str())).collect();
        let expected = [("example.org refused with 403.", "Not readable"), ("B. Writer", "Online"), ("", "")];
        assert_eq!(told, expected, "who wrote it, or why it did not come");
        assert_eq!((rows[0].group.as_str(), rows[0].detail.as_str()), ("Time", "Unread"), "as any list shows it");
        assert_eq!(rows[2].over, ["example.org", "1996-12-01"], "where and when a piece appeared that is not here yet");
        assert_eq!(acts[0], Act::Read(0), "a kept article is read, whatever form its address has");
        let Act::Run(asked @ Job::Piece(Source::Typewriter, _)) = &acts[2] else {
            panic!("another is fetched: {:?}", acts[2])
        };
        assert_eq!(set(&archive, Some(asked)).0[2].detail, "Loading", "which its line tells");
        let Act::Open(further) = &acts[3] else { panic!("a further shelf is opened: {:?}", acts[3]) };
        assert_eq!(
            (further.title().as_str(), further.parent()),
            ("Time", Some(archive.clone())),
            "from which a step leads back"
        );
        let look = Job::Shelf(Source::Typewriter.feed().into());
        let refresh = Some(("Refresh", Act::Run(look.clone())));
        assert_eq!(archive.action(None), refresh, "the list is asked for again from its foot");
        assert_eq!(archive.action(Some(&look)), None, "once at a time");
        assert_eq!(set(&archive, Some(&look)).2, "The list is being fetched.");
        let stories = set(&Page::archive(Source::HackerNews), None).1;
        assert!(matches!(&stories[2], Act::Run(Job::Piece(Source::HackerNews, _))), "a piece of the archive it is of");
    }

    #[test]
    fn networks_are_joined_and_forgotten() {
        let (rows, acts, _) = shown(&Page::Wifi, None);
        assert_eq!((rows, acts), (vec![row("Home", "known")], vec![Act::Open(Page::Known("Home".into()))]));
        assert_eq!(Page::Wifi.action(None), Some(("Join another", Act::Run(Job::Scan))));
        assert_eq!(shown(&Page::Known("Home".into()), None).1, [Act::Forget("Home".into())]);
        let (_, acts, _) = shown(&Page::Seen, None);
        let open = Network { ssid: "Cafe".into(), passphrase: String::new() };
        assert_eq!(acts[0], Act::Run(Job::Join(open.clone())), "an open network is joined at once");
        assert_eq!(acts[1], Act::Type("Library".into()), "a keyed one asks for its passphrase");
        assert_eq!(shown(&Page::Wifi, Some(&Job::Join(open))).2, "Joining Cafe.");
    }

    #[test]
    fn choices_mark_the_one_taken() {
        let (rows, acts, _) = set(&Page::Model, None);
        assert_eq!((rows[0].mark, rows[1].mark), (Some(false), Some(true)));
        assert_eq!(acts[0], Act::Model("gpt-7-luna".into()));
        assert_eq!(shown(&Page::Theme, None).0[3].0, "Classic Mac");
        assert_eq!(shown(&Page::Effort, None).1.len(), EFFORTS.len());
    }
}
