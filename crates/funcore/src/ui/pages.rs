use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::base::time::Zone;
use crate::domain::archive::{self, Line, Shelf};
use crate::domain::edition::{Edition, Feeds, Order};
use crate::domain::job::Job;
use crate::domain::library::{Entry, Index, Progress, Section};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{EFFORTS, Language, Settings, Theme};
use crate::domain::sources::{Kind, Source};
use crate::net::wpa::{Network, Seen};
use crate::session::{self, Ending};
use crate::ui::elements::NAME;
use crate::ui::screens::listing;
use crate::ui::screens::menu::Row;

const NEVER: &str = "none yet";
const GIGABYTE: u64 = 1_000_000_000;
/// The names over the groups of the front page: the archives, what was opened from a section, and what was not yet.
const SOURCES: &str = "Sources";
const OPENED: &str = "Opened from here";
const DATED: &str = "By date";
/// What stands at the right of a row that leads to a list.
const ONWARD: &str = "\u{203A}";
/// The word that leads from the first list of Hacker News to the others.
const LISTS: &str = "Lists";
const ALL_SOURCES: &str = "All sources";
const EDITION: Job = Job::Fetch(Order::Edition);

/// A page of rows: the front page, a shelf of an archive, the articles to be managed, or one of the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The section that is open.
    Front,
    /// The last of these shelves, each by its name and its address, opened from the one before it; the first is its archive's.
    Shelf(Vec<(String, String)>),
    /// The articles to be ticked and then hidden or deleted.
    Articles,
    /// Which of them are shown.
    Filter,
    Root,
    Theme,
    Sources,
    Briefs,
    Model,
    Effort,
    Language,
    /// Whether the finished articles stay in the lists or are hidden once a week.
    Finished,
    Wifi,
    /// A network the Kindle knows, by its name.
    Known(String),
    /// The networks the last scan saw.
    Seen,
    Device,
    /// The way back to Amazon's interface.
    Stock,
}

/// How an article has to stand to be shown among those to be managed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Neither finished nor hidden.
    #[default]
    Unread,
    Finished,
    Hidden,
    Any,
}

impl Standing {
    pub const ALL: [Self; 4] = [Self::Unread, Self::Finished, Self::Hidden, Self::Any];

    pub fn title(self) -> &'static str {
        match self {
            Self::Unread => "Unread",
            Self::Finished => "Finished",
            Self::Hidden => "Hidden",
            Self::Any => "All articles",
        }
    }
}

/// Which articles are shown to be managed: how they stand, and the source that brought or picked them where it is one alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub standing: Standing,
    pub source: Option<Source>,
}

impl Filter {
    fn takes(&self, entry: &Entry) -> bool {
        let is_read = entry.progress == Progress::Read;
        let is_meant = match self.standing {
            Standing::Unread => !entry.is_hidden && !is_read,
            Standing::Finished => !entry.is_hidden && is_read,
            Standing::Hidden => entry.is_hidden,
            Standing::Any => true,
        };
        is_meant && self.source.is_none_or(|source| entry.is_from(source))
    }
}

/// What the page of articles shows, and those of them that are ticked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sorting {
    pub filter: Filter,
    /// Their paths.
    pub ticked: BTreeSet<String>,
    /// Whether the reader is asked if they are to be deleted.
    pub is_asked: bool,
}

impl Sorting {
    /// That of a screen which shows no articles to be managed.
    pub const NONE: &Self =
        &Self { filter: Filter { standing: Standing::Unread, source: None }, ticked: BTreeSet::new(), is_asked: false };
}

/// What a tap asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Open(Page),
    /// Open the page of articles with this filter.
    Browse(Filter),
    /// Show the articles of this filter.
    Filter(Filter),
    /// Tick the article at this place in the index, or untick it.
    Tick(usize),
    /// Tick every article that is shown, or none.
    TickAll(bool),
    /// Hide the articles that are ticked, or show them again.
    Hide(bool),
    /// Ask whether the articles that are ticked are to be deleted, or leave it.
    Ask(bool),
    /// Delete the articles that are ticked.
    Delete,
    /// Open the article at this place in the index.
    Read(usize),
    /// Open the page of an archive's piece that is not here yet, and fetch it.
    Await(Source, Line),
    /// Show what came since the page was opened.
    Show,
    Theme(Theme),
    Model(String),
    Effort(&'static str),
    Language(Language),
    /// Have the finished articles hidden every Monday, or leave them in the lists.
    Tidy(bool),
    Run(Job),
    Stop(Order),
    /// Have the passphrase of this network typed, and join it.
    Type(String),
    Forget(String),
    End(Ending),
}

/// What is the case on a page, and up to two words for what can be done about it, each with what a tap on it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub told: String,
    pub offers: Vec<(&'static str, Act)>,
}

impl Status {
    pub fn new(told: &str, word: &'static str, act: Act) -> Self {
        Self { told: told.into(), offers: vec![(word, act)] }
    }

    /// What is told and the words for what can be done, as they are set.
    pub fn words(&self) -> (&str, [&str; 2]) {
        let word = |place: usize| self.offers.get(place).map_or("", |(word, _)| word);
        (self.told.trim_end_matches('.'), [word(0), word(1)])
    }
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
    /// The list that is open as it is shown, and a newer one that came since.
    pub shelf: &'a Shelf,
    pub newer: Option<&'a Shelf>,
    /// The keys of what the open list shows: first as many as it was opened with, then what came since, each where it was added.
    pub shown: &'a [String],
    pub opened: usize,
    pub sorting: &'a Sorting,
    /// What runs on the network, what was asked for last at the end; and what failed when it last ran, each with why.
    pub running: &'a [Job],
    pub failed: &'a [(Job, String)],
    /// How many articles of the magazines there were when the edition was asked for.
    pub held_before: usize,
    pub supply: Option<Supply>,
    /// The bytes the userstore has free, and how many it holds.
    pub storage: (u64, u64),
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

/// The word that takes an article out of the lists, or brings back one that is hidden.
pub fn hiding(is_hidden: bool) -> &'static str {
    if is_hidden { "Unhide" } else { "Hide" }
}

/// Rows that stand one under the other in a group of this name.
fn grouped(group: &str, rows: impl Iterator<Item = (Row, Act)>) -> impl Iterator<Item = (Row, Act)> {
    rows.enumerate().map(move |(place, (row, act))| (row.under_group(if place == 0 { group } else { "" }), act))
}

/// The source whose list lies at an address.
fn source_of(list: &str) -> Source {
    Source::of_address(list).unwrap_or(Source::Typewriter)
}

impl Facts<'_> {
    /// A moment as it is told in passing: the time, with its day where that is not today.
    fn clock(&self, utc: i64) -> String {
        let zone = self.settings.zone();
        if zone.day(utc) == zone.day(self.now) { zone.time(utc) } else { moment(&zone, utc) }
    }

    /// The article at a place in the index as a row.
    fn article(&self, at: usize) -> (Row, Act) {
        (listing::article(&self.index.entries[at]), Act::Read(at))
    }

    /// The places of the articles in the index, by their keys.
    pub fn places(&self) -> BTreeMap<&str, usize> {
        self.index.entries.iter().enumerate().rev().map(|(at, entry)| (entry.key.as_str(), at)).collect()
    }

    /// The place among these of the article that the address of a key leads to.
    pub fn article_of(&self, key: &str, places: &BTreeMap<&str, usize>) -> Option<usize> {
        places.get(self.feeds.article(key)).copied()
    }

    /// Whether a piece of a list, whose article is at this place where it is here, opens when it is tapped and is not hidden.
    fn is_open(&self, line: &Line, article: Option<usize>) -> bool {
        article.map_or(!line.is_story(), |at| !self.index.entries[at].is_hidden)
    }

    /// The keys of all that a page could show by now, in its order: what opens when it is tapped.
    pub fn openable(&self, page: &Page) -> Vec<String> {
        match page {
            Page::Front if self.settings.section == Section::Magazines => {
                let is_meant = |entry: &&Entry| !entry.is_hidden && entry.section() == Section::Magazines;
                self.index.entries.iter().filter(is_meant).map(|entry| entry.key.clone()).collect()
            }
            Page::Shelf(_) => {
                let places = self.places();
                let lines = self.newer.unwrap_or(self.shelf).lines.iter().filter(|line| !line.is_shelf);
                let opens = |(key, line): &(String, &Line)| self.is_open(line, self.article_of(key, &places));
                lines.map(|line| (line.key(), line)).filter(opens).map(|(key, _)| key).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Those of them that the page does not show yet.
    pub fn unshown(&self, page: &Page) -> Vec<String> {
        let shown: BTreeSet<&str> = self.shown.iter().map(String::as_str).collect();
        let mut keys = self.openable(page);
        keys.retain(|key| !shown.contains(key.as_str()));
        keys
    }

    /// The rows of the section that is open, in two groups with a line between: what was opened over the other articles by their date, or the archives over what was opened from them.
    fn front(&self) -> Vec<(Row, Act)> {
        let section = self.settings.section;
        let opened = grouped(OPENED, self.index.opened(section).into_iter().map(|at| self.article(at)));
        let rows: Vec<(Row, Act)> = match section {
            Section::Magazines => {
                let places = self.places();
                let is_new = |at: &usize| {
                    let entry = &self.index.entries[*at];
                    !entry.is_hidden && entry.progress == Progress::Unread
                };
                let held = self.shown.iter().filter_map(|key| places.get(key.as_str()).copied());
                opened.chain(grouped(DATED, held.filter(is_new).map(|at| self.article(at)))).collect()
            }
            Section::Archives => {
                let archives = Source::ALL.into_iter().filter(|source| source.kind() == Kind::Archive).map(|source| {
                    let row = Row { is_entry: true, said: source.about().into(), ..Row::new(source.title(), ONWARD) };
                    (row, Act::Open(Page::archive(source)))
                });
                grouped(SOURCES, archives).chain(opened).collect()
            }
        };
        rows.into_iter().map(|(row, act)| (Row { is_parted: !row.group.is_empty(), ..row }, act)).collect()
    }

    /// The places of the articles that the filter takes, the newest first.
    pub fn managed(&self) -> Vec<usize> {
        let entries = &self.index.entries;
        (0..entries.len()).filter(|at| self.sorting.filter.takes(&entries[*at])).collect()
    }

    /// How many articles are shown to be managed, or how many are ticked with what can be done to them.
    fn sorted(&self) -> Status {
        let Sorting { filter, ticked, is_asked } = self.sorting;
        let count = ticked.len();
        if *is_asked {
            // What leaves them stands where deletion was asked for, so that a second tap there deletes nothing.
            let offers = vec![("Delete", Act::Delete), ("Keep", Act::Ask(false))];
            return Status { told: format!("Delete {count} for good?"), offers };
        }
        if count > 0 {
            let mut entries = self.index.entries.iter().filter(|entry| ticked.contains(&entry.path));
            let is_hidden = entries.all(|entry| entry.is_hidden);
            let offers = vec![(hiding(is_hidden), Act::Hide(!is_hidden)), ("Delete", Act::Ask(true))];
            return Status { told: format!("{count} ticked"), offers };
        }
        let shown = match (self.managed().len(), filter.standing) {
            (count, Standing::Any) => listing::counted(count, "article"),
            (count, standing) => format!("{count} {}", standing.title().to_lowercase()),
        };
        let source = filter.source.map_or("all sources", Source::title);
        Status::new(&format!("{shown}, {source}"), "Filter", Act::Open(Page::Filter))
    }

    /// The rows of the list that is open: in its order its further lists and the pieces it was opened with, then those that came since; the first of each group under its name.
    fn list(&self, trail: &[(String, String)]) -> Vec<(Row, Act)> {
        let source = trail.first().map_or(Source::Typewriter, |(_, url)| source_of(url));
        let mut group = "";
        let lines: Vec<(&str, String, &Line)> = self
            .shelf
            .lines
            .iter()
            .map(|line| {
                group = if line.group.is_empty() { group } else { &line.group };
                (group, line.key(), line)
            })
            .collect();
        let (opened, added) = self.shown.split_at(self.opened.min(self.shown.len()));
        let (opened, places) = (opened.iter().collect::<BTreeSet<_>>(), self.places());
        let first = lines.iter().filter(|(_, key, line)| line.is_shelf || opened.contains(key));
        let then = added.iter().filter_map(|key| lines.iter().find(|(_, known, _)| known == key));
        let mut before = "";
        let mut rows = Vec::new();
        for (group, key, line) in first.chain(then) {
            let article = self.article_of(key, &places);
            let (row, act) = if line.is_shelf {
                let further = (archive::title(line), line.url.clone());
                let trail = trail.iter().cloned().chain([further]).collect();
                (Row { said: line.said.clone(), ..Row::new(&line.title, ONWARD) }, Act::Open(Page::Shelf(trail)))
            } else if !self.is_open(line, article) {
                // It was hidden or deleted since the list was opened.
                continue;
            } else if let Some(at) = article {
                self.article(at)
            } else {
                (listing::piece(line), Act::Await(source, (*line).clone()))
            };
            rows.push((row.under_group(if *group == before { "" } else { group }), act));
            before = group;
        }
        rows
    }

    /// A source as a row: how many articles there are of it, and since when it is silent where it did not answer the last fetch.
    fn source(&self, source: Source) -> (Row, Act) {
        let zone = self.settings.zone();
        let answered = self.feeds.0.iter().find(|feed| feed.url == source.feed()).map_or(0, |feed| feed.fetched);
        let is_silent = answered != 0 && zone.day(answered) < zone.day(self.edition.fetched);
        let said = if is_silent { format!("Last answered {}", zone.day(answered)) } else { String::new() };
        let row = Row { said, ..Row::new(source.title(), &listing::count(self.index, source)) };
        (row, Act::Browse(Filter { standing: Standing::Any, source: Some(source) }))
    }

    /// What is told of a job while it runs.
    fn doing(&self, job: &Job) -> Status {
        let told = match job {
            Job::Fetch(Order::Edition) => {
                let arrived = self.index.delivered().saturating_sub(self.held_before);
                format!("Fetching new articles, {arrived} so far")
            }
            Job::Fetch(Order::List { url, .. }) => {
                let (source, list) = (source_of(url), self.newer.unwrap_or(self.shelf));
                let (open, all) =
                    (self.feeds.open(source, list).count(), list.lines.iter().filter(|line| line.is_story()).count());
                match open {
                    0 => "Fetching the list".into(),
                    open => format!("Fetching {}, {} of {all}", source.pieces(), all - open),
                }
            }
            Job::Fetch(Order::Piece(..)) => "Fetching this text".into(),
            Job::Brief(_) => "Writing the brief".into(),
            Job::Scan => "Looking for networks".into(),
            Job::Join(network) => format!("Joining {}", network.ssid),
            Job::Models => "Asking OpenAI for its models".into(),
        };
        let offers = match job {
            Job::Fetch(order @ (Order::Edition | Order::List { .. })) => vec![("Stop", Act::Stop(order.clone()))],
            _ => Vec::new(),
        };
        Status { told, offers }
    }

    /// How the last of these jobs stands: what it does, or why it failed; nothing where it did neither.
    pub fn state(&self, is_it: impl Fn(&Job) -> bool) -> Option<Status> {
        let running = self.running.iter().rev().find(|job| is_it(job)).map(|job| self.doing(job));
        running.or_else(|| {
            let (job, why) = self.failed.iter().find(|(job, _)| is_it(job))?;
            Some(Status::new(why, "Try again", Act::Run(job.clone())))
        })
    }

    /// Whether no article has come by itself yet.
    fn is_bare(&self) -> bool {
        self.index.delivered() == 0
    }

    /// How the fetch of new articles stands.
    fn fetch(&self) -> Status {
        self.state(|job| *job == EDITION).unwrap_or_else(|| {
            let told = match self.edition {
                Edition { fetched, kept, .. } if !self.is_bare() && *fetched > 0 => {
                    let new = if *kept == 0 { "nothing new".into() } else { format!("{kept} new") };
                    format!("Last fetch {}: {new}", self.clock(*fetched))
                }
                _ => "No articles yet".into(),
            };
            Status::new(&told, "Fetch now", Act::Run(EDITION))
        })
    }

    /// What the menu tells of the network on every screen: the fetch of new articles, or what else runs while that does not.
    pub fn network(&self) -> Status {
        let is_fetching = self.running.contains(&EDITION);
        let other = self.running.last().filter(|_| !is_fetching);
        other.map_or_else(|| self.fetch(), |job| self.doing(job))
    }
}

impl Page {
    /// The first shelf of an archive; of one whose lists are known, the first of these.
    pub fn archive(source: Source) -> Self {
        let first = Shelf::known(source.feed()).and_then(|lists| Some(lists.lines.into_iter().next()?.url));
        Self::Shelf(vec![(source.title().into(), first.unwrap_or_else(|| source.feed().into()))])
    }

    /// Whether it is a list to read from: the front page or a shelf.
    pub fn is_list(&self) -> bool {
        matches!(self, Self::Front | Self::Shelf(_))
    }

    /// Whether it is the page of articles to be managed or that of its filter.
    pub fn is_managing(&self) -> bool {
        matches!(self, Self::Articles | Self::Filter)
    }

    /// Whether it is a page of the settings.
    pub fn is_setting(&self) -> bool {
        !self.is_list() && !self.is_managing()
    }

    /// The address of the shelf it shows.
    pub fn shelf(&self) -> Option<&str> {
        if let Self::Shelf(trail) = self { trail.last().map(|(_, url)| url.as_str()) } else { None }
    }

    /// The page a step back leads to; none from the front page, from the articles and from the first of the settings.
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::Front | Self::Articles | Self::Root => None,
            Self::Shelf(trail) if trail.len() > 1 => Some(Self::Shelf(trail[..trail.len() - 1].into())),
            Self::Shelf(_) => Some(Self::Front),
            Self::Filter => Some(Self::Articles),
            Self::Known(_) | Self::Seen => Some(Self::Wifi),
            Self::Model | Self::Effort | Self::Language => Some(Self::Briefs),
            Self::Stock => Some(Self::Device),
            _ => Some(Self::Root),
        }
    }

    pub fn title(&self) -> String {
        let title = match self {
            Self::Front => NAME,
            Self::Shelf(trail) => trail.last().map_or("", |(title, _)| title.as_str()),
            Self::Articles => "Articles",
            Self::Filter => "Filter",
            Self::Root => "Settings",
            Self::Theme => "Theme",
            Self::Sources => "Sources",
            Self::Briefs => "Briefs",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Language => "Language",
            Self::Finished => "Finished articles",
            Self::Wifi | Self::Known(_) | Self::Seen => "Wi-Fi",
            Self::Device => "Device",
            Self::Stock => "Amazon\u{2019}s interface",
        };
        title.into()
    }

    /// The state of a page whose rows come over the network or are to be managed; none for any other.
    pub fn status(&self, facts: &Facts) -> Option<Status> {
        let new = facts.unshown(self).len();
        if new > 0 {
            return Some(Status::new(&format!("{new} new"), "Show", Act::Show));
        }
        let count = |count: usize| listing::counted(count, "network");
        match self {
            Self::Articles => Some(facts.sorted()),
            Self::Shelf(_) => {
                let url = self.shelf().filter(|url| Shelf::known(url).is_none())?;
                let is_its = |job: &Job| matches!(job, Job::Fetch(order) if order.list() == Some(url));
                Some(facts.state(is_its).unwrap_or_else(|| {
                    let job = Job::Fetch(Order::List { url: url.into(), is_new: true });
                    match facts.newer.unwrap_or(facts.shelf).fetched {
                        0 => Status::new(&format!("No {} yet", source_of(url).pieces()), "Fetch now", Act::Run(job)),
                        fetched => {
                            Status::new(&format!("List from {}", facts.clock(fetched)), "Refresh", Act::Run(job))
                        }
                    }
                }))
            }
            Self::Wifi | Self::Seen => {
                let is_its = |job: &Job| matches!(job, Job::Scan | Job::Join(_));
                Some(facts.state(is_its).unwrap_or_else(|| match (self, facts.networks.len(), facts.seen.len()) {
                    (Self::Seen, _, 0) => Status::new("No network in reach", "Look again", Act::Run(Job::Scan)),
                    (Self::Seen, _, seen) => {
                        Status::new(&format!("{} in reach", count(seen)), "Look again", Act::Run(Job::Scan))
                    }
                    (_, 0, _) => Status::new("No network known", "Join one", Act::Run(Job::Scan)),
                    (_, known, _) => {
                        Status::new(&format!("{} known", count(known)), "Join another", Act::Run(Job::Scan))
                    }
                }))
            }
            Self::Briefs => facts.state(|job| *job == Job::Models),
            _ => None,
        }
    }

    /// What the page says over its rows, or where it has none; nothing on most.
    pub fn note(&self, facts: &Facts, is_empty: bool) -> String {
        match self {
            Self::Front if is_empty => match facts.state(|job| *job == EDITION) {
                Some(status) => status.told,
                None if facts.is_bare() => "No articles yet. Fetch them from the menu.".into(),
                None => "Every article here is hidden. Articles, in the menu, shows them again.".into(),
            },
            Self::Sources if facts.edition.closed + facts.edition.failed > 0 => {
                let Edition { closed, failed, .. } = facts.edition;
                format!("Of the last fetch {closed} were not readable, and {failed} failed.")
            }
            Self::Known(ssid) => ssid.clone(),
            Self::Model if facts.models.is_empty() => "OpenAI lists no model from version 6 on.".into(),
            Self::Finished => {
                let (hour, minute) = power::EDITION;
                format!("If hidden, they leave the lists on Monday at {hour:02}:{minute:02}, or when the Kindle next wakes. Articles, in the menu, shows them again.")
            }
            Self::Stock => "The Kindle restarts into Amazon\u{2019}s interface and stays with it. The way back is vx install from a computer.".into(),
            _ => String::new(),
        }
    }

    /// The word at the right of the page's foot with what a tap on it does.
    pub fn action(&self, facts: &Facts) -> Option<(&'static str, Act)> {
        match self {
            Self::Shelf(trail) if *self == Self::archive(Source::HackerNews) => {
                let lists = (LISTS.into(), Source::HackerNews.feed().into());
                Some((LISTS, Act::Open(Self::Shelf(trail.iter().cloned().chain([lists]).collect()))))
            }
            Self::Articles => match facts.managed().len() {
                0 => None,
                all if all == facts.sorting.ticked.len() => Some(("Untick all", Act::TickAll(false))),
                _ => Some(("Tick all", Act::TickAll(true))),
            },
            _ => None,
        }
    }

    /// The page's rows, each with what a tap on it asks for.
    pub fn rows(&self, facts: &Facts) -> Vec<(Row, Act)> {
        let settings = facts.settings;
        let zone = settings.zone();
        let open = |page: Self, detail: &str| (Row::new(&page.title(), detail), Act::Open(page));
        let told = |label: &str, detail: &str| (Row::new(label, detail), Act::Nothing);
        match self {
            Self::Front => facts.front(),
            Self::Shelf(trail) => facts.list(trail),
            Self::Root => vec![
                open(Self::Theme, settings.theme.title()),
                open(Self::Sources, &format!("fetched {}", moment(&zone, facts.edition.fetched))),
                open(Self::Briefs, &settings.model),
                open(Self::Finished, if settings.tidied.is_some() { "hidden on Mondays" } else { "stay" }),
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
            Self::Articles => {
                let row = |at: usize| {
                    let entry = &facts.index.entries[at];
                    (listing::managed(entry, facts.sorting.ticked.contains(&entry.path)), Act::Read(at))
                };
                facts.managed().into_iter().map(row).collect()
            }
            Self::Filter => {
                let now = facts.sorting.filter;
                let choice = |title: &str, filter: Filter| (Row::choice(title, filter == now), Act::Filter(filter));
                let standings = Standing::ALL.map(|standing| choice(standing.title(), Filter { standing, ..now }));
                let sources = [None].into_iter().chain(Source::ALL.map(Some));
                let sources =
                    sources.map(|source| choice(source.map_or(ALL_SOURCES, Source::title), Filter { source, ..now }));
                grouped("Show", standings.into_iter()).chain(grouped("From", sources)).collect()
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
            Self::Finished => {
                let choice = |title: &str, is_hidden: bool| {
                    (Row::choice(title, is_hidden == settings.tidied.is_some()), Act::Tidy(is_hidden))
                };
                vec![choice("Stay in the lists", false), choice("Hidden every Monday morning", true)]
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
    use crate::domain::library::Position;

    /// 2026-12-15 16:41:01 UTC.
    const NOW: i64 = 1_797_352_861;
    const DAY: i64 = 86_400;
    const CLOSED: &str = "https://example.org/closed";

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

    fn line(group: &str, title: &str, url: &str) -> Line {
        Line {
            group: group.into(),
            title: title.into(),
            author: "B. Writer".into(),
            url: url.into(),
            is_shelf: url.contains("tetw.org"),
            published: "1996-12-01".into(),
            ..Line::default()
        }
    }

    /// What a page is shown of: a section, the articles there are, how they are managed, what of them the page does not show yet, with how many it was opened where not with all, and what runs and what failed.
    #[derive(Default)]
    struct Case<'a> {
        section: Section,
        entries: &'a [Entry],
        sorting: Sorting,
        coming: &'a [&'a str],
        opened: Option<usize>,
        running: &'a [Job],
        failed: &'a [(Job, String)],
        is_first: bool,
    }

    /// What a page shows.
    struct Shown {
        rows: Vec<Row>,
        acts: Vec<Act>,
        note: String,
        status: Option<Status>,
        action: Option<(&'static str, Act)>,
        network: Status,
    }

    /// What a state says, and the words for what can be done about it.
    fn words(status: &Status) -> (&str, Vec<&str>) {
        let (told, words) = status.words();
        (told, words.into_iter().filter(|word| !word.is_empty()).collect())
    }

    impl Shown {
        /// What the page's state says, and its words.
        fn told(&self) -> (&str, Vec<&str>) {
            self.status.as_ref().map_or(("", Vec::new()), words)
        }

        /// Of each row its label and its detail.
        fn labels(&self) -> Vec<(&str, &str)> {
            self.rows.iter().map(|row| (row.label.as_str(), row.detail.as_str())).collect()
        }

        /// Of each row the name of its group and its label.
        fn groups(&self) -> Vec<(&str, &str)> {
            self.rows.iter().map(|row| (row.group.as_str(), row.label.as_str())).collect()
        }
    }

    fn shown(page: &Page, case: &Case) -> Shown {
        let mut index = Index::default();
        case.entries.iter().for_each(|entry| index.add(entry.clone()));
        let lines = vec![
            line("Time", "Closed", CLOSED),
            line("", "Kept", "http://aeon.co/a/"),
            line("Space", "Coming", "https://example.org/new"),
            line("", "Text", "http://textfiles.com/a.txt"),
            line("", "More", "https://tetw.org/Time"),
        ];
        let shelf = if case.is_first { Shelf::default() } else { Shelf { fetched: NOW - 60, lines } };
        let feeds = format!(
            "feed https://aeon.co/feed.rss\nfetched {NOW}\nfeed https://nautil.us/feed/\nfetched {}\nfeed https://tetw.org/menu\nguid {CLOSED}\nguid http://aeon.co/a/\n",
            NOW - 3 * DAY
        );
        let edition = Edition { fetched: NOW - DAY, kept: 3, failed: 1, closed: 2 };
        let mut facts = Facts {
            shelf: &shelf,
            newer: None,
            shown: &[],
            opened: 0,
            sorting: &case.sorting,
            running: case.running,
            failed: case.failed,
            held_before: 0,
            settings: &Settings { zone_rule: "CET-1".into(), section: case.section, ..Settings::default() },
            index: &index,
            edition: if case.is_first { &Edition::default() } else { &edition },
            feeds: &Feeds::parse(&feeds),
            networks: &[Network { ssid: "Home".into(), passphrase: "x".into() }],
            seen: &[
                Seen { ssid: "Cafe".into(), level: -48, is_keyed: false },
                Seen { ssid: "Library".into(), level: -60, is_keyed: true },
            ],
            models: &["gpt-7-luna".into(), "gpt-6.1-terra".into()],
            supply: Some(Supply { percent: 87, millivolts: 4000, is_cabled: true }),
            storage: (2_640_000_000, 3_260_000_000),
            now: NOW,
        };
        let mut keys = facts.openable(page);
        keys.retain(|key| !case.coming.contains(&key.as_str()));
        (facts.shown, facts.opened) = (&keys, case.opened.unwrap_or(keys.len()));
        let (rows, acts): (Vec<Row>, Vec<Act>) = page.rows(&facts).into_iter().unzip();
        let (note, status, action) = (page.note(&facts, rows.is_empty()), page.status(&facts), page.action(&facts));
        Shown { rows, acts, note, status, action, network: facts.network() }
    }

    /// A page with one article of Aeon's, never opened.
    fn plain(page: &Page) -> Shown {
        running(page, &[])
    }

    fn running(page: &Page, running: &[Job]) -> Shown {
        let entries = [Entry { progress: Progress::Unread, ..entry(Source::Aeon, "a", "", 0) }];
        shown(page, &Case { entries: &entries, running, ..Case::default() })
    }

    /// The same article at another stage.
    fn at(progress: Progress, entry: Entry) -> Entry {
        Entry { progress, ..entry }
    }

    #[test]
    fn both_sections_stand_in_one_order() {
        let of = |source: Source| {
            [
                at(Progress::Unread, entry(source, "new", "2026-12-15", 0)),
                at(Progress::Read, entry(source, "finished", "2026-12-14", 8)),
                entry(source, "begun", "2026-12-01", 7),
                entry(source, "begun before", "2026-12-10", 5),
                Entry { is_hidden: true, ..entry(source, "hidden", "2026-12-12", 9) },
            ]
        };
        let entries = [of(Source::Aeon), of(Source::HackerNews)].concat();
        let opened = [(OPENED, "begun"), ("", "begun before"), ("", "finished")];
        let magazines = shown(&Page::Front, &Case { entries: &entries, ..Case::default() });
        assert_eq!(magazines.groups()[..3], opened, "those to go on with, then the finished, and none that is hidden");
        assert_eq!(magazines.groups()[3..], [("By date", "new")], "over those that were never opened");
        assert_eq!((&magazines.status, &magazines.rows[0].detail[..]), (&None, "Continue at 10 %"));
        let archives = shown(&Page::Front, &Case { section: Section::Archives, entries: &entries, ..Case::default() });
        assert_eq!(archives.groups()[3..], opened, "alike under the archives, whose lists have the others");
        for front in [magazines, archives] {
            assert!(front.rows.iter().all(|row| row.is_parted != row.group.is_empty()), "each parted by a line");
        }
    }

    #[test]
    fn what_came_since_stands_behind_the_date() {
        let entries = ["new", "before"].map(|name| at(Progress::Unread, entry(Source::Aeon, name, "2026-12-15", 0)));
        let front = shown(&Page::Front, &Case { entries: &entries, coming: &["aeon.co/new"], ..Case::default() });
        assert_eq!(front.groups(), [("By date", "before")], "under its name alone where nothing was opened");
        assert_eq!(front.status, Some(Status::new("1 new", "Show", Act::Show)));
    }

    #[test]
    fn empty_page_tells_why() {
        let of = |running: &[Job], failed: &[(Job, String)]| {
            shown(&Page::Front, &Case { running, failed, is_first: true, ..Case::default() })
        };
        let empty = of(&[], &[]);
        assert_eq!((empty.rows.len(), empty.status), (0, None));
        assert_eq!(empty.note, "No articles yet. Fetch them from the menu.");
        assert_eq!(words(&empty.network), ("No articles yet", vec!["Fetch now"]), "which offers it");
        assert_eq!(of(&[EDITION], &[]).note, "Fetching new articles, 0 so far");
        assert_eq!(of(&[], &[(EDITION, "No Wi-Fi network in reach.".into())]).note, "No Wi-Fi network in reach.");
        let entries = [Entry { is_hidden: true, ..entry(Source::Aeon, "a", "", 0) }];
        let hidden = shown(&Page::Front, &Case { entries: &entries, ..Case::default() });
        assert!(hidden.rows.is_empty() && hidden.note.starts_with("Every article here is hidden."), "{}", hidden.note);
    }

    #[test]
    fn archives_stand_over_what_was_opened_from_them() {
        let entries = [
            entry(Source::TextFiles, "old", "1984-01-15", 9),
            at(Progress::Unread, entry(Source::HackerNews, "unopened", "2026-12-14", 0)),
            entry(Source::Aeon, "new", "2026-12-15", 12),
        ];
        let front = shown(&Page::Front, &Case { section: Section::Archives, entries: &entries, ..Case::default() });
        let expected =
            [("Sources", "Hacker News"), ("", "The Electric Typewriter"), ("", "textfiles.com"), (OPENED, "old")];
        assert_eq!(front.groups(), expected, "and not over what only its list shows");
        assert!(
            front.rows[..3].iter().all(|row| !row.said.is_empty() && row.detail == ONWARD),
            "each with what it holds"
        );
        let Act::Open(news) = &front.acts[0] else { panic!("an archive is opened: {:?}", front.acts[0]) };
        assert_eq!(news.shelf(), Some("https://news.ycombinator.com/news"), "at its stories, not at its lists");
        assert_eq!(news.parent(), Some(Page::Front));
        let Some(("Lists", Act::Open(lists))) = plain(news).action else { panic!("{:?}", plain(news).action) };
        assert_eq!((lists.parent().as_ref(), plain(&lists).action), (Some(news), None), "which stand behind them");
        assert_eq!(plain(&lists).status, None, "and are known without asking");
    }

    #[test]
    fn articles_are_filtered_ticked_and_managed() {
        let entries = [
            entry(Source::Aeon, "begun", "2026-12-15", 1),
            at(Progress::Read, entry(Source::Aeon, "finished", "2026-12-14", 1)),
            Entry { is_hidden: true, ..entry(Source::Quanta, "hidden", "2026-12-13", 1) },
        ];
        let page = |standing: Standing, source: Option<Source>, ticked: &[&str], is_asked: bool| {
            let path =
                |name: &&str| entries.iter().find(|entry| entry.title == **name).expect("it is there").path.clone();
            let ticked = ticked.iter().map(path).collect();
            let sorting = Sorting { filter: Filter { standing, source }, ticked, is_asked };
            shown(&Page::Articles, &Case { entries: &entries, sorting, ..Case::default() })
        };
        let labels = |page: &Shown| page.rows.iter().map(|row| row.label.clone()).collect::<Vec<_>>();
        for (standing, source, held, told) in [
            (Standing::Unread, None, &["begun"][..], "1 unread, all sources"),
            (Standing::Finished, None, &["finished"], "1 finished, all sources"),
            (Standing::Hidden, None, &["hidden"], "1 hidden, all sources"),
            (Standing::Any, Some(Source::Aeon), &["begun", "finished"], "2 articles, Aeon"),
            (Standing::Hidden, Some(Source::Aeon), &[], "0 hidden, Aeon"),
        ] {
            let page = page(standing, source, &[], false);
            assert_eq!(
                (labels(&page), page.told()),
                (held.iter().map(|name| name.to_string()).collect(), (told, vec!["Filter"]))
            );
            assert_eq!(page.action.is_some(), !held.is_empty(), "there is something to tick");
        }
        let any = |ticked: &[&str], is_asked: bool| page(Standing::Any, None, ticked, is_asked);
        let some = any(&["finished"], false);
        assert_eq!(some.rows.iter().map(|row| row.mark).collect::<Vec<_>>(), [Some(false), Some(true), Some(false)]);
        assert_eq!((some.acts[1].clone(), some.action), (Act::Read(1), Some(("Tick all", Act::TickAll(true)))));
        let offers = |page: Shown| page.status.map(|status| status.offers);
        assert_eq!(any(&["finished"], false).told(), ("1 ticked", vec!["Hide", "Delete"]));
        assert_eq!(
            offers(any(&["hidden"], false)),
            Some(vec![("Unhide", Act::Hide(false)), ("Delete", Act::Ask(true))])
        );
        let asked = any(&["begun", "finished", "hidden"], true);
        assert_eq!(asked.told(), ("Delete 3 for good?", vec!["Delete", "Keep"]));
        assert_eq!(asked.action, Some(("Untick all", Act::TickAll(false))));
        assert_eq!(Page::Filter.parent(), Some(Page::Articles));
        let filter = plain(&Page::Filter);
        assert_eq!((filter.rows.len(), filter.rows[0].mark, filter.rows[4].mark), (15, Some(true), Some(true)));
        assert_eq!(filter.acts[1], Act::Filter(Filter { standing: Standing::Finished, source: None }));
    }

    #[test]
    fn first_page_leads_to_every_other() {
        let root = plain(&Page::Root);
        assert_eq!(root.labels()[1], ("Sources", "fetched 2026-12-14 17:41"), "on the zone's clocks");
        assert_eq!((root.rows.len(), root.labels()[4]), (6, ("Wi-Fi", "1 known")));
        assert_eq!(root.labels()[3], ("Finished articles", "stay"), "unless the reader chooses otherwise");
        for act in root.acts {
            let Act::Open(page) = act else { panic!("a page: {act:?}") };
            assert!(page.parent() == Some(Page::Root) && page.is_setting(), "{page:?} leads back");
        }
        assert_eq!(Page::Root.parent(), None, "from the first a step back leaves");
        assert_eq!(Page::Stock.parent(), Some(Page::Device));
    }

    #[test]
    fn pages_tell_the_kindles_state() {
        let device = plain(&Page::Device);
        assert_eq!(device.labels()[0], ("Battery", "87 %, on the cable"));
        assert_eq!(device.labels()[1], ("Storage", "2.6 GB free of 3.2 GB"));
        assert_eq!(device.labels()[2], ("Clock", "2026-12-15 17:41"));
        assert_eq!(device.acts[4..], [Act::End(Ending::Reboot), Act::End(Ending::Poweroff), Act::Open(Page::Stock)]);
    }

    #[test]
    fn sources_tell_what_they_brought() {
        let sources = plain(&Page::Sources);
        assert_eq!(sources.note, "Of the last fetch 2 were not readable, and 1 failed.");
        assert_eq!(sources.status, None, "the menu alone offers the fetch");
        let groups: Vec<&str> = sources.rows.iter().map(|row| row.group.as_str()).collect();
        let expected = ["Magazines & Digests", "", "", "", "", "", "", "Aggregators & Archives", "", ""];
        assert_eq!(groups, expected, "under the names of their sections");
        assert_eq!((sources.rows[3].detail.as_str(), sources.rows[3].said.as_str()), ("1 article", ""));
        assert_eq!(sources.rows[1].said, "Last answered 2026-12-12", "one that has fallen silent");
        let its = Filter { standing: Standing::Any, source: Some(Source::Aeon) };
        assert_eq!(sources.acts[3], Act::Browse(its), "each leads to its articles");
    }

    #[test]
    fn list_shows_what_opens() {
        let archive = Page::archive(Source::Typewriter);
        let list = plain(&archive);
        let expected = [("Time", "a"), ("Space", "Text"), ("", "More")];
        assert_eq!(list.groups(), expected, "neither what is closed nor what is still to come, each group by its name");
        assert_eq!(
            (list.labels()[0], list.labels()[2]),
            (("a", ""), ("More", ONWARD)),
            "a kept article as any list has it"
        );
        assert_eq!(list.acts[0], Act::Read(0), "whatever form its address has");
        assert!(matches!(&list.acts[1], Act::Await(Source::Typewriter, line) if line.title == "Text"));
        assert_eq!(list.rows[1].over, ["textfiles.com", "1996-12-01"], "where and when a text appeared");
        let Act::Open(further) = &list.acts[2] else { panic!("a further shelf is opened: {:?}", list.acts[2]) };
        let parent = Some(archive.clone());
        assert_eq!((further.title().as_str(), further.parent()), ("Time", parent), "from which a step leads back");
        let entries = [entry(Source::Aeon, "a", "", 0)];
        let filled = shown(&archive, &Case { entries: &entries, opened: Some(0), ..Case::default() });
        let expected = [("Space", "More"), ("Time", "a"), ("Space", "Text")];
        assert_eq!(filled.groups(), expected, "what comes while it is open stands under what is there");
        let hidden = [Entry { is_hidden: true, ..entry(Source::Aeon, "a", "", 0) }];
        let without = shown(&archive, &Case { entries: &hidden, ..Case::default() });
        assert_eq!(without.groups(), [("Space", "Text"), ("", "More")], "nor what is hidden");
    }

    #[test]
    fn list_tells_how_its_fetch_goes() {
        let archive = Page::archive(Source::Typewriter);
        let order = Order::List { url: Source::Typewriter.feed().into(), is_new: true };
        let job = Job::Fetch(order.clone());
        let told = |is_first: bool, running: &[Job], failed: &[(Job, String)]| {
            shown(&archive, &Case { is_first, running, failed, ..Case::default() }).status.expect("a row of state")
        };
        assert_eq!(told(false, &[], &[]), Status::new("List from 17:40", "Refresh", Act::Run(job.clone())));
        assert_eq!(told(true, &[], &[]), Status::new("No articles yet", "Fetch now", Act::Run(job.clone())));
        let running = [job.clone(), EDITION];
        assert_eq!(told(true, &running, &[]).words(), ("Fetching the list", ["Stop", ""]));
        let stop = Status::new("Fetching articles, 2 of 3", "Stop", Act::Stop(order));
        assert_eq!(told(false, &running, &[]), stop, "whatever else runs");
        let failed = [(job.clone(), "tetw.org failed with 500.".to_string())];
        assert_eq!(told(false, &[], &failed).words(), ("tetw.org failed with 500", ["Try again", ""]));
    }

    #[test]
    fn menu_tells_the_fetch_before_all_else() {
        let brief = Job::Brief("library/aeon/a.md".into());
        let told = |jobs: &[Job]| running(&Page::Theme, jobs).network.told;
        assert_eq!(told(&[EDITION, brief.clone()]), "Fetching new articles, 1 so far");
        assert_eq!(told(&[brief]), "Writing the brief");
        let told = running(&Page::Theme, &[]).network;
        assert_eq!(words(&told), ("Last fetch 2026-12-14 17:41: 3 new", vec!["Fetch now"]));
        assert_eq!(running(&Page::Theme, &[EDITION]).status, None, "a page that does not wait for it says nothing");
    }

    #[test]
    fn networks_are_joined_and_forgotten() {
        let wifi = plain(&Page::Wifi);
        assert_eq!((wifi.labels(), wifi.told()), (vec![("Home", "known")], ("1 network known", vec!["Join another"])));
        assert_eq!(wifi.acts, [Act::Open(Page::Known("Home".into()))]);
        assert_eq!(plain(&Page::Known("Home".into())).acts, [Act::Forget("Home".into())]);
        let seen = plain(&Page::Seen);
        let open = Network { ssid: "Cafe".into(), passphrase: String::new() };
        assert_eq!(seen.told(), ("2 networks in reach", vec!["Look again"]));
        assert_eq!(seen.acts[0], Act::Run(Job::Join(open.clone())), "an open network is joined at once");
        assert_eq!(seen.acts[1], Act::Type("Library".into()), "a keyed one asks for its passphrase");
        assert_eq!(running(&Page::Wifi, &[Job::Join(open)]).told(), ("Joining Cafe", vec![]));
        assert_eq!(running(&Page::Wifi, &[Job::Scan]).told(), ("Looking for networks", vec![]));
    }

    #[test]
    fn choices_mark_the_one_taken() {
        let models = plain(&Page::Model);
        assert_eq!((models.rows[0].mark, models.rows[1].mark), (Some(false), Some(true)));
        assert_eq!(models.acts[0], Act::Model("gpt-7-luna".into()));
        assert_eq!(plain(&Page::Theme).rows[3].label, "Classic Mac");
        assert_eq!(plain(&Page::Effort).acts.len(), EFFORTS.len());
        let finished = plain(&Page::Finished);
        assert_eq!((finished.rows[0].mark, finished.acts), (Some(true), vec![Act::Tidy(false), Act::Tidy(true)]));
        assert!(finished.note.contains("on Monday at 06:30,"), "{}", finished.note);
    }
}
