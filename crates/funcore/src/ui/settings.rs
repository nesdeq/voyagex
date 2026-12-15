use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::base::time::Zone;
use crate::domain::edition::{Edition, Feeds};
use crate::domain::library::Index;
use crate::domain::power::Supply;
use crate::domain::settings::{EFFORTS, Language, Settings, Theme};
use crate::domain::sources::Source;
use crate::gfx::face::TEXT_POINTS;
use crate::net::wpa::{Network, Seen};
use crate::session::{self, Ending};
use crate::ui::job::Job;
use crate::ui::screens::menu::Row;

const DOT: char = '\u{B7}';
const NEVER: &str = "none yet";
const GIGABYTE: u64 = 1_000_000_000;

/// A page of the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    Root,
    Theme,
    Size,
    Wifi,
    /// A network the Kindle knows, by its name.
    Known(String),
    /// The networks the last scan saw.
    Seen,
    Briefs,
    Model,
    Effort,
    Language,
    Edition,
    Sources,
    Device,
    Power,
    /// The way back to Amazon's interface.
    Stock,
}

/// What a tap on a row asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Open(Page),
    Theme(Theme),
    Size(usize),
    Model(String),
    Effort(&'static str),
    Language(Language),
    Run(Job),
    /// Have the passphrase of this network typed, and join it.
    Type(String),
    Forget(String),
    Sleep,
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

impl Page {
    /// The page that tells how a piece of work goes.
    pub fn of(job: &Job) -> Self {
        match job {
            Job::Scan | Job::Join(_) => Self::Wifi,
            Job::Models | Job::Brief(_) => Self::Briefs,
            Job::Fetch => Self::Edition,
        }
    }

    /// The page a step back leads to; none from the first.
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::Root => None,
            Self::Known(_) | Self::Seen => Some(Self::Wifi),
            Self::Model | Self::Effort | Self::Language => Some(Self::Briefs),
            Self::Stock => Some(Self::Power),
            _ => Some(Self::Root),
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Root => "Settings",
            Self::Theme => "Theme",
            Self::Size => "Text size",
            Self::Wifi | Self::Known(_) | Self::Seen => "Wi-Fi",
            Self::Briefs => "Briefs",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Language => "Language",
            Self::Edition => "Edition",
            Self::Sources => "Sources",
            Self::Device => "Device",
            Self::Power => "Power",
            Self::Stock => "Kindle",
        }
    }

    /// What the page says over its rows; nothing on most.
    pub fn note(&self, facts: &Facts) -> String {
        match (self, facts.running) {
            (Self::Wifi, Some(Job::Scan)) => "Looking for networks.".into(),
            (Self::Wifi, Some(Job::Join(network))) => format!("Joining {}.", network.ssid),
            (Self::Wifi, _) if facts.networks.is_empty() => "No network is known.".into(),
            (Self::Known(ssid), _) => ssid.clone(),
            (Self::Seen, _) if facts.seen.is_empty() => "No network was found.".into(),
            (Self::Briefs, Some(Job::Models)) => "Asking OpenAI for its models.".into(),
            (Self::Model, _) if facts.models.is_empty() => "OpenAI lists no model from version 6 on.".into(),
            (Self::Edition, Some(Job::Fetch)) => "The edition is being fetched.".into(),
            (Self::Stock, _) => "The Kindle restarts into Amazon\u{2019}s interface and stays with it. The way back is vx install from a computer.".into(),
            _ => String::new(),
        }
    }

    /// The page's rows, each with what a tap on it asks for.
    pub fn rows(&self, facts: &Facts) -> Vec<(Row, Act)> {
        let (settings, edition) = (facts.settings, facts.edition);
        let zone = settings.zone();
        let open = |page: Self, detail: &str| (Row::new(page.title(), detail), Act::Open(page));
        let told = |label: &str, detail: &str| (Row::new(label, detail), Act::Nothing);
        let points = |size: usize| format!("{} pt", TEXT_POINTS[size.min(TEXT_POINTS.len() - 1)]);
        match self {
            Self::Root => vec![
                open(Self::Theme, settings.theme.title()),
                open(Self::Size, &points(settings.size)),
                open(Self::Wifi, &format!("{} known", facts.networks.len())),
                open(Self::Briefs, &settings.model),
                open(Self::Edition, &moment(&zone, edition.fetched)),
                open(Self::Sources, &format!("{}", Source::ALL.len())),
                open(Self::Device, &battery(facts.supply)),
                open(Self::Power, ""),
            ],
            Self::Theme => {
                let choice = |theme: Theme| (Row::choice(theme.title(), theme == settings.theme), Act::Theme(theme));
                Theme::ALL.into_iter().map(choice).collect()
            }
            Self::Size => {
                let choice = |size: usize| (Row::choice(&points(size), size == settings.size), Act::Size(size));
                (0..TEXT_POINTS.len()).map(choice).collect()
            }
            Self::Wifi => {
                let known = |network: &Network| {
                    (Row::new(&network.ssid, "known"), Act::Open(Self::Known(network.ssid.clone())))
                };
                let mut rows: Vec<_> = facts.networks.iter().map(known).collect();
                rows.push((Row::new("Join another", ""), Act::Run(Job::Scan)));
                rows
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
                let mut rows: Vec<_> = facts.seen.iter().map(seen).collect();
                rows.push((Row::new("Look again", ""), Act::Run(Job::Scan)));
                rows
            }
            Self::Briefs => vec![
                (Row::new(Self::Model.title(), &settings.model), Act::Run(Job::Models)),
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
            Self::Edition => vec![
                told("Last fetch", &moment(&zone, edition.fetched)),
                told("Articles kept", &format!("{}", edition.kept)),
                told("Requests failed", &format!("{}", edition.failed)),
                (Row::new("Fetch now", ""), Act::Run(Job::Fetch)),
            ],
            Self::Sources => {
                let source = |source: Source| {
                    let count = facts.index.entries.iter().filter(|entry| entry.source == source.name()).count();
                    let fetched =
                        facts.feeds.0.iter().find(|feed| feed.url == source.feed()).map_or(0, |feed| feed.fetched);
                    let last = if fetched == 0 { NEVER.into() } else { zone.day(fetched) };
                    told(source.title(), &format!("{count} kept {DOT} {last}"))
                };
                Source::ALL.into_iter().map(source).collect()
            }
            Self::Device => {
                let (free, total) = facts.storage;
                vec![
                    told("Battery", &battery(facts.supply)),
                    told("Storage", &format!("{} free of {}", gigabytes(free), gigabytes(total))),
                    told("Clock", &moment(&zone, facts.now)),
                    told("Version", session::VERSION),
                ]
            }
            Self::Power => vec![
                (Row::new("Sleep", ""), Act::Sleep),
                (Row::new("Restart", ""), Act::End(Ending::Reboot)),
                (Row::new("Power off", ""), Act::End(Ending::Poweroff)),
                open(Self::Stock, "Amazon\u{2019}s interface"),
            ],
            Self::Stock => vec![(Row::new("Leave voyagex", ""), Act::End(Ending::Stock))],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::library::Entry;

    /// 2026-12-15 16:41:01 UTC.
    const NOW: i64 = 1_797_352_861;

    /// The labels and details of a page's rows, and what the page says, for a Kindle with one network, one article and one fetch.
    fn shown(page: &Page, running: Option<&Job>) -> (Vec<(String, String)>, Vec<Act>, String) {
        let mut index = Index::default();
        index.add(Entry { path: "library/aeon/a.md".into(), source: "aeon".into(), ..Entry::default() });
        let facts = Facts {
            settings: &Settings { zone_rule: "CET-1".into(), ..Settings::default() },
            index: &index,
            edition: &Edition { fetched: NOW, kept: 3, failed: 1 },
            feeds: &Feeds::parse(&format!("feed https://aeon.co/feed.rss\nfetched {NOW}\n")),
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
        let (rows, acts): (Vec<Row>, Vec<Act>) = page.rows(&facts).into_iter().unzip();
        (rows.into_iter().map(|row| (row.label, row.detail)).collect(), acts, page.note(&facts))
    }

    fn row(label: &str, detail: &str) -> (String, String) {
        (label.into(), detail.into())
    }

    #[test]
    fn first_page_leads_to_every_other() {
        let (rows, acts, _) = shown(&Page::Root, None);
        assert_eq!(rows[2], row("Wi-Fi", "1 known"));
        assert_eq!(rows[4], row("Edition", "2026-12-15 17:41"), "on the zone's clocks");
        for act in acts {
            let Act::Open(page) = act else { panic!("a page: {act:?}") };
            assert_eq!(page.parent(), Some(Page::Root), "{page:?} leads back");
        }
        assert_eq!(Page::Root.parent(), None, "from the first a step back leaves");
        assert_eq!(Page::Stock.parent(), Some(Page::Power));
    }

    #[test]
    fn pages_tell_the_kindles_state() {
        let (rows, _, _) = shown(&Page::Device, None);
        assert_eq!(rows[0], row("Battery", "87 %, on the cable"));
        assert_eq!(rows[1], row("Storage", "2.6 GB free of 3.2 GB"));
        assert_eq!(rows[2], row("Clock", "2026-12-15 17:41"));
        let (rows, _, _) = shown(&Page::Sources, None);
        assert_eq!(rows[3], row("Aeon", "1 kept \u{B7} 2026-12-15"), "what is kept of it, and when it last answered");
        assert_eq!(rows[0], row("Quanta Magazine", "0 kept \u{B7} none yet"));
        let (rows, acts, _) = shown(&Page::Edition, None);
        assert_eq!((&rows[1], &acts[3]), (&row("Articles kept", "3"), &Act::Run(Job::Fetch)));
        assert_eq!(shown(&Page::Edition, Some(&Job::Fetch)).2, "The edition is being fetched.");
    }

    #[test]
    fn networks_are_joined_and_forgotten() {
        let (rows, acts, _) = shown(&Page::Wifi, None);
        assert_eq!(rows, [row("Home", "known"), row("Join another", "")]);
        assert_eq!(acts, [Act::Open(Page::Known("Home".into())), Act::Run(Job::Scan)]);
        assert_eq!(shown(&Page::Known("Home".into()), None).1, [Act::Forget("Home".into())]);
        let (_, acts, _) = shown(&Page::Seen, None);
        let open = Network { ssid: "Cafe".into(), passphrase: String::new() };
        assert_eq!(acts[0], Act::Run(Job::Join(open.clone())), "an open network is joined at once");
        assert_eq!(acts[1], Act::Type("Library".into()), "a keyed one asks for its passphrase");
        assert_eq!(shown(&Page::Wifi, Some(&Job::Join(open))).2, "Joining Cafe.");
    }

    #[test]
    fn choices_mark_the_one_taken() {
        let (_, acts, _) = shown(&Page::Model, None);
        assert_eq!(acts[0], Act::Model("gpt-7-luna".into()));
        assert_eq!(shown(&Page::Size, None).0[1].0, "10 pt");
        assert_eq!(shown(&Page::Theme, None).0[4].0, "Classic Mac");
        assert_eq!(shown(&Page::Effort, None).1.len(), EFFORTS.len());
        assert_eq!(shown(&Page::Power, None).1[1], Act::End(Ending::Reboot));
    }
}
