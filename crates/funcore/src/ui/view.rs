use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::codec::png;
use crate::domain::edition::{self, Edition, Feeds};
use crate::domain::library::{self, Entry, Index, Position, Progress};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{SIZES, Settings, Theme};
use crate::gfx::face::Fonts;
use crate::gfx::picture::Picture;
use crate::gfx::{Refresh, Waveform};
use crate::input::evdev::Event;
use crate::input::keys::{Key, Stroke};
use crate::input::touch::{Gesture, Point, Tracker, Way};
use crate::input::{Device, Input};
use crate::net::wpa::{self, Network, Seen};
use crate::session::{self, Ending};
use crate::text::hyphen::Patterns;
use crate::ui::elements::{Canvas, TARGET};
use crate::ui::job::Job;
use crate::ui::keyboard::{self, Keyboard};
use crate::ui::look::Look;
use crate::ui::screens::article::{Button, Head, Layout, Painted};
use crate::ui::screens::brief::{self, Offer};
use crate::ui::screens::front::{self, Front};
use crate::ui::screens::menu::{self, Row};
use crate::ui::screens::panel::{self, Panel};
use crate::ui::settings::{Act, Facts, Page, battery};
use crate::ui::{notice, themes};

const MILLISECONDS: u64 = 1000;
/// The partial page turns after which a full refresh clears their traces: KOReader's default.
const FULL_EVERY: u32 = 6;
/// The field of an article's front matter that names its lead image.
const IMAGE: &str = "image";
/// A wake this many seconds before the alarm's time is the alarm's: the clock that wakes the Kindle and the system's count whole seconds and stand up to one apart (measured: a wake in the second before).
const ALARM_SLACK: i64 = 1;
const BRIEF: &str = "Brief";
/// The words to tap at the foot of an article's page.
const ARTICLE_FOOT: [(Button, &str); 2] = [(Button::Brief, BRIEF), (Button::Size, "Text size")];
const NO_BRIEF: &str = "No brief of this piece is kept.";
const WRITING: &str = "The brief is being written.";
const BUSY: &str = "The network is in use. Try again in a while.";

/// A moment on the wall clock, as an input record carries it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub seconds: i64,
    pub micros: u32,
}

/// The time a happening comes at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Now {
    pub wall: Stamp,
    /// Milliseconds on a clock that neither jumps nor runs while the Kindle sleeps.
    pub up: u64,
}

/// The files the interface begins with, each as its text; a file that is not there is empty.
pub struct Setup<'a> {
    pub settings: &'a str,
    pub index: &'a str,
    pub edition: &'a str,
    pub patterns: &'a str,
    pub exceptions: &'a str,
}

/// What the shell tells the interface.
#[derive(Clone, Copy, Debug)]
pub enum Happening<'a> {
    /// The session begins.
    Started,
    /// A device's record.
    Event(Device, Event),
    /// An input the console was asked for.
    Request(Input),
    /// The time the interface asked to be told of has come.
    Tick,
    /// The suspend the interface asked for has returned: the Kindle is awake again.
    Woke,
    /// The suspend the interface asked for was refused: the Kindle never slept.
    Refused,
    /// The session is about to end at the console's word.
    Leaving,
    /// A fetch was asked for.
    FetchAsked,
    /// The work the interface started is over, with what it brought or why it failed.
    Worked { job: &'a Job, outcome: Result<&'a str, &'a str> },
    /// The strikes of the theme that was asked for are there.
    FontsLoaded,
    /// The battery's and the charger's files, as asked for.
    Supply { battery: &'a str, cable: &'a str },
    /// The bytes the userstore has free and how many it holds, as asked for.
    Storage { free: u64, total: u64 },
    /// The library's files, as asked for, each by its path from the home.
    Listed(&'a [String]),
    /// A file's bytes, as asked for; none where it is not there.
    Loaded { path: &'a str, bytes: &'a [u8] },
}

/// What the interface has the shell do, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Print a line to the log.
    Log(String),
    /// Show the picture's part.
    Show(Refresh),
    /// Set the frontlight's level, of 4095.
    Light(u16),
    /// Set the alarm that wakes the Kindle to this second of UTC.
    Alarm(i64),
    /// Suspend; the next happening is `Woke` or `Refused`.
    Suspend,
    /// Read the battery's and the charger's files; the next happening is `Supply`.
    ReadSupply,
    /// List the library's files; the next happening is `Listed`.
    List,
    /// Read the file at this path from the home; the next happening is `Loaded`.
    Read(String),
    /// Write the text to the file at this path from the home.
    Write(String, String),
    /// Do work on the network beside the interface; `Worked` tells its end.
    Work(Job),
    /// Read how much room the userstore has; the next happening is `Storage`.
    ReadStorage,
    /// Read the strikes of this theme in place of those that are loaded; the next happening is `FontsLoaded`.
    LoadFonts(Theme),
    End(Ending),
}

/// The page that a page key or a swipe across turns to from this one; none for any other input.
fn turned(input: Input, page: usize) -> Option<usize> {
    let (next, previous) = (page + 1, page.saturating_sub(1));
    match input {
        Input::Key(Key::Next) => Some(next),
        Input::Key(Key::Previous) => Some(previous),
        Input::Key(Key::Power) => None,
        Input::Gesture(gesture) => match gesture.way()? {
            Way::Left => Some(next),
            Way::Right => Some(previous),
            Way::Up | Way::Down => None,
        },
    }
}

fn is_way(input: Input, way: Way) -> bool {
    matches!(input, Input::Gesture(gesture) if gesture.way() == Some(way))
}

/// What an input makes of the pages it meets.
enum Move {
    Nothing,
    /// Another page is to be shown.
    Shown,
    Pressed(Button),
    Left,
}

/// A text's pages as they are read.
struct Pages {
    layout: Layout,
    page: usize,
    /// Where the page the reader last turned to began, which a change of the text size keeps.
    place: Position,
    painted: Painted,
}

impl Pages {
    fn at(layout: Layout, page: usize) -> Self {
        Self { place: layout.position_of(page), layout, page, painted: Painted::default() }
    }

    fn paint(&mut self, canvas: &mut Canvas, words: &[(Button, &str)]) {
        self.painted = self.layout.paint(canvas, self.page, words);
    }

    /// Takes an input: turns the page, or tells of the word it pressed or that it leaves the text, as a turn past the last page does.
    fn take(&mut self, input: Input, width: i32) -> Move {
        let page = match input {
            Input::Gesture(Gesture::Tap(at)) if at.y < self.painted.top => return Move::Left,
            Input::Gesture(Gesture::Tap(at)) => {
                match self.painted.buttons.iter().find(|(area, _)| contains(area, at)) {
                    Some((_, button)) => return Move::Pressed(*button),
                    None if at.x < width / 3 => self.page.saturating_sub(1),
                    None => self.page + 1,
                }
            }
            _ if is_way(input, Way::Up) => return Move::Left,
            _ => match turned(input, self.page) {
                Some(page) => page,
                None => return Move::Nothing,
            },
        };
        // Past the last page lies what the text was opened from.
        if page >= self.layout.pages() {
            return Move::Left;
        }
        if page == self.page {
            return Move::Nothing;
        }
        (self.page, self.place) = (page, self.layout.position_of(page));
        Move::Shown
    }
}

/// The page of an article's brief.
enum Brief {
    /// None is shown: one is offered, with why the last try gave none, or one is being written.
    Missing {
        cause: Option<String>,
        is_writing: bool,
        painted: Offer,
    },
    Shown(Box<Pages>),
}

/// An article being read.
struct Reading {
    /// The article's place in the index.
    at: usize,
    pages: Pages,
    body: String,
    /// The lead picture as it is kept, for the layout of another text size.
    lead: Option<Picture>,
    /// The brief's page, where that lies over the article.
    brief: Option<Brief>,
}

/// A passphrase being typed.
struct Typing {
    ssid: String,
    keyboard: Keyboard,
    painted: keyboard::Painted,
}

/// A page of the settings as it is shown.
struct Menu {
    page: Page,
    /// The page of its rows, where they are more than the screen takes.
    turn: usize,
    /// Why what was last asked for failed, which the page says in place of its own note.
    cause: Option<String>,
    painted: menu::Menu,
    /// What a tap on each of its rows asks for.
    acts: Vec<Act>,
    typing: Option<Typing>,
}

impl Menu {
    fn at(page: Page) -> Self {
        Self { page, turn: 0, cause: None, painted: menu::Menu::default(), acts: Vec::new(), typing: None }
    }
}

enum Screen {
    Front,
    Article(Box<Reading>),
    Settings(Box<Menu>),
}

/// What the files that are being read are for.
enum Awaiting {
    Nothing,
    /// The articles the index does not know yet, this many of them.
    Entries(usize),
    /// The article at this place in the index, to be opened.
    Article(usize),
    /// The lead picture of the article at this place in the index, whose file's text this is.
    Lead(usize, String),
    /// The brief of the article that is open.
    Brief,
}

/// The interface: what is on the screen, and what each happening makes of it.
pub struct View {
    settings: Settings,
    look: Look,
    patterns: Patterns,
    index: Index,
    /// The briefs the library held when it was last listed, and those written since.
    briefs: Vec<String>,
    edition: Edition,
    screen: Screen,
    /// The front page's page, what it last painted, and the article that was last opened.
    list_page: usize,
    front: Option<Front>,
    current: Option<usize>,
    awaiting: Awaiting,
    /// What runs on the network, which takes one piece of work at a time.
    running: Option<Job>,
    /// The quick panel, where that lies over the screen.
    panel: Option<Panel>,
    /// What the settings' pages tell of: the battery as it was last read, the userstore's room, the feeds, the networks that are known, those a scan saw, and the models.
    supply: Option<Supply>,
    storage: (u64, u64),
    feeds: Feeds,
    networks: Vec<Network>,
    seen: Vec<Seen>,
    models: Vec<String>,
    /// The partial page turns since the last full refresh.
    turns: u32,
    width: i32,
    tracker: Tracker,
    /// When the last input came, on the clock of `Now::up`.
    idle_from: u64,
    /// Whether the idle time has passed and the Kindle sleeps unless it is on the cable.
    is_sleep_due: bool,
    woke: Option<Stamp>,
    /// Whether the power key is down by a press that counts.
    is_power_down: bool,
    /// The alarm the Kindle sleeps with.
    alarm: Option<i64>,
    /// Since when the Kindle keeps its sleep screen awake, a suspend having been refused; on the clock of `Now::up`.
    dozing_from: Option<u64>,
    /// Whether the Kindle keeps its sleep screen awake until what runs on the network is over.
    is_delivering: bool,
}

impl View {
    pub fn new(setup: &Setup, width: i32) -> Self {
        let settings = Settings::parse(setup.settings);
        Self {
            look: themes::look(settings.theme, settings.size),
            settings,
            patterns: Patterns::parse(setup.patterns, setup.exceptions),
            index: Index::parse(setup.index),
            briefs: Vec::new(),
            edition: Edition::parse(setup.edition),
            screen: Screen::Front,
            list_page: 0,
            front: None,
            current: None,
            awaiting: Awaiting::Nothing,
            running: None,
            panel: None,
            supply: None,
            storage: (0, 0),
            feeds: Feeds::default(),
            networks: Vec::new(),
            seen: Vec::new(),
            models: Vec::new(),
            turns: 0,
            width,
            tracker: Tracker::new(width),
            idle_from: 0,
            is_sleep_due: false,
            woke: None,
            is_power_down: false,
            alarm: None,
            dozing_from: None,
            is_delivering: false,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The milliseconds from now after which the interface is to be told `Tick`: the idle time's end, or while it dozes the alarm or the next try to sleep.
    pub fn tick_in(&self, now: &Now) -> u64 {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        match (self.dozing_from, self.alarm) {
            (Some(from), Some(alarm)) => {
                let to_alarm = (alarm - now.wall.seconds).max(0) as u64 * MILLISECONDS;
                (from + idle).saturating_sub(now.up).min(to_alarm)
            }
            _ => (self.idle_from + idle).saturating_sub(now.up),
        }
    }

    /// Takes what happened, paints what it changes, and returns what the shell is to do.
    pub fn feed(&mut self, happening: Happening, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        match happening {
            Happening::Started => {
                self.idle_from = now.up;
                let mut steps = vec![Step::Light(self.settings.light), Step::List, Step::ReadSupply];
                steps.extend(self.due(now));
                steps
            }
            Happening::Listed(files) => {
                let known = self.index.entries.len();
                self.reindex(|index| index.keep(files));
                let is_changed = self.index.entries.len() != known;
                self.briefs = files.iter().filter(|file| library::is_brief(file)).cloned().collect();
                let missing: Vec<String> = self.index.missing(files).into_iter().map(String::from).collect();
                self.awaiting = Awaiting::Entries(missing.len());
                match missing.is_empty() {
                    true => self.indexed(is_changed, now, picture, fonts),
                    false => missing.into_iter().map(Step::Read).collect(),
                }
            }
            Happening::Loaded { path, bytes } if path == edition::LAST => {
                self.edition = Edition::parse(core::str::from_utf8(bytes).unwrap_or_default());
                Vec::new()
            }
            Happening::Loaded { path, bytes } if path == edition::FEEDS => {
                self.feeds = Feeds::parse(core::str::from_utf8(bytes).unwrap_or_default());
                Vec::new()
            }
            Happening::Loaded { path, bytes } if path == wpa::SECRETS => {
                self.networks = wpa::networks(core::str::from_utf8(bytes).unwrap_or_default());
                Vec::new()
            }
            Happening::Loaded { path, bytes } => {
                let text = core::str::from_utf8(bytes).unwrap_or_default();
                match core::mem::replace(&mut self.awaiting, Awaiting::Nothing) {
                    Awaiting::Entries(left) => {
                        let entry = Entry::of_file(path, text);
                        let entry = entry.unwrap_or_else(|| Entry {
                            path: path.into(),
                            title: path.into(),
                            ..Entry::default()
                        });
                        self.reindex(|index| index.add(entry));
                        self.awaiting = Awaiting::Entries(left.saturating_sub(1));
                        if left > 1 { Vec::new() } else { self.indexed(true, now, picture, fonts) }
                    }
                    Awaiting::Article(at) => {
                        let has_image =
                            library::split(text).is_some_and(|(fields, _)| fields.iter().any(|(key, _)| *key == IMAGE));
                        match library::lead_path(path).filter(|_| has_image) {
                            Some(lead) => {
                                self.awaiting = Awaiting::Lead(at, text.into());
                                vec![Step::Read(lead)]
                            }
                            None => self.open(at, text, None, picture, fonts),
                        }
                    }
                    Awaiting::Lead(at, file) => {
                        let lead =
                            png::decode(bytes).ok().map(|(width, height, pixels)| Picture::of(width, height, pixels));
                        self.open(at, &file, lead, picture, fonts)
                    }
                    Awaiting::Brief => self.show_brief(text, now, picture, fonts),
                    Awaiting::Nothing => Vec::new(),
                }
            }
            Happening::Event(Device::Panel, event) => match self.tracker.feed(&event) {
                Some(gesture) => self.take(Input::Gesture(gesture), now, picture, fonts),
                None => Vec::new(),
            },
            Happening::Event(Device::Keys, event) => {
                let stamp = Stamp { seconds: i64::from(event.seconds), micros: event.micros };
                match Key::stroke(&event) {
                    // The press that woke the Kindle is no request to sleep again.
                    Some(Stroke::Pressed(Key::Power)) if self.woke.is_some_and(|woke| stamp <= woke) => {
                        vec![Step::Log("wake press".into())]
                    }
                    Some(Stroke::Pressed(Key::Power)) => {
                        self.is_power_down = true;
                        Vec::new()
                    }
                    // The power key acts when it is let go, so that its release does not come as an interrupt while the Kindle suspends.
                    Some(Stroke::Released(Key::Power)) if core::mem::take(&mut self.is_power_down) => {
                        self.take(Input::Key(Key::Power), now, picture, fonts)
                    }
                    Some(Stroke::Pressed(key)) => {
                        self.tracker.squeeze(true);
                        self.take(Input::Key(key), now, picture, fonts)
                    }
                    Some(Stroke::Released(Key::Next | Key::Previous)) => {
                        self.tracker.squeeze(false);
                        Vec::new()
                    }
                    Some(Stroke::Released(Key::Power)) | None => Vec::new(),
                }
            }
            Happening::Request(input) => self.take(input, now, picture, fonts),
            Happening::Tick if self.tick_in(now) > 0 => Vec::new(),
            Happening::Tick => match (self.dozing_from, self.alarm) {
                (Some(_), Some(alarm)) if now.wall.seconds >= alarm => self.deliver(),
                (Some(_), _) => vec![Step::Suspend],
                // What runs on the network keeps the Kindle awake.
                (None, _) if self.running.is_some() => {
                    self.idle_from = now.up;
                    Vec::new()
                }
                (None, _) => {
                    self.is_sleep_due = true;
                    vec![Step::ReadSupply]
                }
            },
            Happening::Woke => {
                self.woke = Some(now.wall);
                match self.alarm.is_some_and(|alarm| now.wall.seconds + ALARM_SLACK >= alarm) {
                    true => self.deliver(),
                    false => self.wake(now, picture, fonts),
                }
            }
            Happening::Refused => {
                self.dozing_from = Some(now.up);
                vec![Step::Log("suspend refused".into())]
            }
            Happening::Leaving => self.kept(),
            Happening::FetchAsked => {
                vec![self.run(Job::Fetch).unwrap_or_else(|| Step::Log("the network is in use".into()))]
            }
            Happening::Worked { job, outcome } => {
                (self.running, self.idle_from) = (None, now.up);
                match job {
                    Job::Fetch => {
                        vec![Step::Read(edition::LAST.into()), Step::Read(edition::FEEDS.into()), Step::List]
                    }
                    Job::Brief(path) => self.briefed(path, outcome, now, picture, fonts),
                    Job::Scan | Job::Join(_) | Job::Models => self.settled(job, outcome, now, picture, fonts),
                }
            }
            Happening::FontsLoaded => {
                self.paint(now, picture, fonts);
                vec![self.full(picture)]
            }
            Happening::Storage { free, total } => {
                self.storage = (free, total);
                self.paint(now, picture, fonts);
                vec![self.full(picture)]
            }
            Happening::Supply { battery, cable } => {
                let is_sleep_due = core::mem::take(&mut self.is_sleep_due);
                let supply = Supply::parse(battery, cable);
                self.supply = supply.or(self.supply);
                match supply {
                    Some(supply) if supply.is_spent() => {
                        let mut canvas = Canvas { picture, fonts, look: &self.look };
                        notice::paint(&mut canvas, &["The battery is empty.", "Charge the Kindle."]);
                        let mut steps = self.kept();
                        steps.extend([
                            Step::Log("battery spent".into()),
                            self.full(picture),
                            Step::End(Ending::Poweroff),
                        ]);
                        steps
                    }
                    Some(supply) if is_sleep_due && supply.is_cabled => {
                        self.idle_from = now.up;
                        Vec::new()
                    }
                    // A supply that is not read counts as off the cable.
                    _ if is_sleep_due => self.sleep(now, picture, fonts),
                    Some(_) => Vec::new(),
                    None => vec![Step::Log("battery not read".into())],
                }
            }
        }
    }

    /// Changes the index and keeps the places it is held at on their articles; an open article whose entry is gone is left.
    fn reindex(&mut self, change: impl FnOnce(&mut Index)) {
        let path = |index: &Index, at: Option<usize>| Some(index.entries.get(at?)?.path.clone());
        let open = if let Screen::Article(reading) = &self.screen { Some(reading.at) } else { None };
        let (current, open) = (path(&self.index, self.current), path(&self.index, open));
        change(&mut self.index);
        let place = |index: &Index, path: Option<String>| {
            index.entries.iter().position(|entry| Some(&entry.path) == path.as_ref())
        };
        self.current = place(&self.index, current);
        let open = place(&self.index, open);
        if let Screen::Article(reading) = &mut self.screen {
            match open {
                Some(at) => reading.at = at,
                None => self.screen = Screen::Front,
            }
        }
    }

    /// The index is whole: marks the articles that have a brief, keeps it, and shows the front page where that is the screen and it has changed, or the page of the settings that tells of the library.
    fn indexed(&mut self, is_changed: bool, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.awaiting = Awaiting::Nothing;
        for entry in &mut self.index.entries {
            entry.has_brief = library::brief_path(&entry.path).is_some_and(|brief| self.briefs.contains(&brief));
        }
        let mut steps = vec![Step::Write(library::INDEX.into(), self.index.write())];
        let is_stale = match &mut self.screen {
            Screen::Front => is_changed || self.front.is_none(),
            Screen::Article(_) => false,
            Screen::Settings(menu) => {
                menu.cause = None;
                matches!(menu.page, Page::Root | Page::Edition | Page::Sources)
            }
        };
        if core::mem::take(&mut self.is_delivering) {
            steps.extend(self.rest(now));
        } else if is_stale && self.dozing_from.is_none() {
            self.paint(now, picture, fonts);
            steps.push(self.full(picture));
        }
        steps
    }

    /// The step that starts work on the network; none while other work runs.
    fn run(&mut self, job: Job) -> Option<Step> {
        if self.running.is_some() {
            return None;
        }
        self.running = Some(job.clone());
        Some(Step::Work(job))
    }

    /// The step that starts a fetch where the edition's time has come since the last one and the network is free.
    fn due(&mut self, now: &Now) -> Option<Step> {
        let is_due = self.edition.is_due(&self.settings.zone(), now.wall.seconds, power::EDITION);
        if is_due { self.run(Job::Fetch) } else { None }
    }

    /// Paints the screen that is shown.
    fn paint(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) {
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        match &mut self.screen {
            Screen::Front => {
                let date = self.settings.zone().date(now.wall.seconds);
                let front = front::paint(&mut canvas, &self.index, self.list_page, &date, self.current);
                self.list_page = self.list_page.min(front.pages - 1);
                self.front = Some(front);
            }
            Screen::Article(reading) => match &mut reading.brief {
                None => reading.pages.paint(&mut canvas, &ARTICLE_FOOT),
                Some(Brief::Shown(pages)) => pages.paint(&mut canvas, &[]),
                Some(Brief::Missing { cause, is_writing, painted }) => {
                    let title = self.index.entries.get(reading.at).map_or("", |entry| entry.title.as_str());
                    let sends = format!(
                        "Writing one sends the piece\u{2019}s text to OpenAI, to {} at effort {}, over Wi-Fi, and keeps the answer beside the piece.",
                        self.settings.model, self.settings.effort
                    );
                    let (first, button) = match (*is_writing, cause.as_deref()) {
                        (true, _) => (WRITING, None),
                        (false, Some(cause)) => (cause, Some("Try again")),
                        (false, None) => (NO_BRIEF, Some("Write the brief")),
                    };
                    let said = [first, sends.as_str()];
                    *painted = brief::paint(&mut canvas, title, &said[..1 + usize::from(!*is_writing)], button);
                }
            },
            Screen::Settings(menu) => match &mut menu.typing {
                Some(typing) => {
                    let asked = format!("Passphrase of {}", typing.ssid);
                    typing.painted = typing.keyboard.paint(&mut canvas, menu.page.title(), &asked, "join");
                }
                None => {
                    let facts = Facts {
                        settings: &self.settings,
                        index: &self.index,
                        edition: &self.edition,
                        feeds: &self.feeds,
                        networks: &self.networks,
                        seen: &self.seen,
                        models: &self.models,
                        supply: self.supply,
                        storage: self.storage,
                        running: self.running.as_ref(),
                        now: now.wall.seconds,
                    };
                    let said = menu.cause.clone().unwrap_or_else(|| menu.page.note(&facts));
                    let (rows, acts): (Vec<Row>, Vec<Act>) = menu.page.rows(&facts).into_iter().unzip();
                    menu.painted = menu::paint(&mut canvas, menu.page.title(), &said, &rows, menu.turn);
                    menu.acts = acts;
                }
            },
        }
        if let Some(panel) = &mut self.panel {
            let (zone, at) = (self.settings.zone(), now.wall.seconds);
            let network = match &self.running {
                None => "Wi-Fi is off",
                Some(Job::Fetch) => "Wi-Fi is on: fetching the edition",
                Some(Job::Brief(_)) => "Wi-Fi is on: writing a brief",
                Some(Job::Scan) => "Wi-Fi is on: looking for networks",
                Some(Job::Join(_)) => "Wi-Fi is on: joining a network",
                Some(Job::Models) => "Wi-Fi is on: asking for the models",
            };
            let clock = format!("{}, {}", zone.time(at), zone.date(at));
            let lines = [clock.as_str(), &format!("Battery {}", battery(self.supply)), network];
            *panel = panel::paint(&mut canvas, self.settings.light, &lines);
        }
    }

    /// The step that shows a new screen or a page with a picture: every pixel driven, which clears the traces of the pages before.
    fn full(&mut self, picture: &Picture) -> Step {
        self.turns = 0;
        Step::Show(Refresh { area: picture.area(), waveform: Waveform::Gc16, is_full: true })
    }

    /// The step that shows a page turn.
    fn turn(&mut self, picture: &Picture) -> Step {
        self.turns += 1;
        let has_picture = matches!(&self.screen, Screen::Article(reading) if reading.brief.is_none() && reading.pages.painted.has_picture);
        match self.turns >= FULL_EVERY || has_picture {
            true => self.full(picture),
            false => Step::Show(Refresh { area: picture.area(), waveform: self.look.turn, is_full: false }),
        }
    }

    fn take(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        if self.dozing_from.is_some() || self.is_delivering {
            return if input == Input::Key(Key::Power) { self.wake(now, picture, fonts) } else { Vec::new() };
        }
        if input == Input::Key(Key::Power) {
            return self.sleep(now, picture, fonts);
        }
        self.idle_from = now.up;
        let mut steps = vec![Step::Log(format!("{input}"))];
        let is_from_edge = matches!(input, Input::Gesture(Gesture::Swipe { from, .. }) if from.y < TARGET);
        steps.extend(match (&self.screen, self.panel) {
            (_, Some(panel)) => self.on_panel(panel, input, now, picture, fonts),
            _ if is_from_edge && is_way(input, Way::Down) => {
                self.panel = Some(Panel::default());
                self.paint(now, picture, fonts);
                self.panel.map(over).into_iter().collect()
            }
            (Screen::Front, _) => self.on_front(input, now, picture, fonts),
            (Screen::Article(_), _) => self.on_article(input, now, picture, fonts),
            (Screen::Settings(_), _) => self.on_settings(input, now, picture, fonts),
        });
        steps.push(Step::ReadSupply);
        steps
    }

    /// Sets the light where the slider is touched; a swipe up or a tap below the panel closes it.
    fn on_panel(&mut self, panel: Panel, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Input::Gesture(Gesture::Tap(at) | Gesture::Swipe { to: at, .. }) = input else { return Vec::new() };
        let slider = panel.slider;
        if is_way(input, Way::Up) || at.y >= panel.area.bottom() {
            self.panel = None;
            self.paint(now, picture, fonts);
            return vec![over(panel)];
        }
        if !(slider.top..slider.bottom()).contains(&at.y) {
            return Vec::new();
        }
        self.settings.light = power::light_at(at.x - slider.left, slider.width);
        panel::paint_slider(&mut Canvas { picture, fonts, look: &self.look }, &slider, self.settings.light);
        vec![
            Step::Light(self.settings.light),
            Step::Show(Refresh { area: slider, waveform: Waveform::Du, is_full: false }),
            Step::Write(session::SETTINGS.into(), self.settings.write()),
        ]
    }

    fn on_front(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Some(front) = &self.front else { return Vec::new() };
        if let Input::Gesture(Gesture::Tap(at)) = input {
            if at.y < front.top {
                // The page is painted once the room on the userstore, the last of what it tells of, has come.
                self.screen = Screen::Settings(Box::new(Menu::at(Page::Root)));
                return vec![Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage];
            }
            let Some((_, entry)) = front.rows.iter().find(|(area, _)| contains(area, at)) else { return Vec::new() };
            let Some(path) = self.index.entries.get(*entry).map(|entry| entry.path.clone()) else {
                return Vec::new();
            };
            self.awaiting = Awaiting::Article(*entry);
            return vec![Step::Read(path)];
        }
        match turned(input, self.list_page).filter(|page| *page < front.pages && *page != self.list_page) {
            Some(page) => self.list_page = page,
            None => return Vec::new(),
        }
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
    }

    fn on_settings(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Settings(menu) = &mut self.screen else { return Vec::new() };
        let top = menu.typing.as_ref().map_or(menu.painted.top, |typing| typing.painted.top);
        let is_back = is_way(input, Way::Up) || matches!(input, Input::Gesture(Gesture::Tap(at)) if at.y < top);
        if let Some(typing) = &mut menu.typing {
            if is_back {
                menu.typing = None;
                self.paint(now, picture, fonts);
                return vec![self.full(picture)];
            }
            let Input::Gesture(Gesture::Tap(at)) = input else { return Vec::new() };
            let keys = &typing.painted.keys;
            let Some(key) = keys.iter().find(|(area, _)| contains(area, at)).map(|(_, key)| *key) else {
                return Vec::new();
            };
            let layer = typing.keyboard.layer();
            if typing.keyboard.press(key) {
                let passphrase = core::mem::take(&mut typing.keyboard.typed);
                let network = Network { ssid: core::mem::take(&mut typing.ssid), passphrase };
                return self.act(Act::Run(Job::Join(network)), now, picture, fonts);
            }
            let (field, board) = (typing.painted.field, typing.painted.board);
            let area = if typing.keyboard.layer() == layer { field } else { field.join(&board) };
            self.paint(now, picture, fonts);
            return vec![Step::Show(Refresh { area, waveform: self.look.turn, is_full: false })];
        }
        match (is_back, menu.page.parent()) {
            (true, Some(page)) => return self.act(Act::Open(page), now, picture, fonts),
            (true, None) => {
                self.screen = Screen::Front;
                self.paint(now, picture, fonts);
                return vec![self.full(picture)];
            }
            (false, _) => {}
        }
        if let Input::Gesture(Gesture::Tap(at)) = input {
            let row = menu.painted.rows.iter().find(|(area, _)| contains(area, at)).map(|(_, row)| *row);
            let act = row.and_then(|row| menu.acts.get(row).cloned()).unwrap_or(Act::Nothing);
            return self.act(act, now, picture, fonts);
        }
        match turned(input, menu.turn).filter(|turn| *turn < menu.painted.pages && *turn != menu.turn) {
            Some(turn) => menu.turn = turn,
            None => return Vec::new(),
        }
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
    }

    /// Does what a row of the settings asks for, and shows the page that comes of it.
    fn act(&mut self, act: Act, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Settings(menu) = &mut self.screen else { return Vec::new() };
        let before = self.settings.clone();
        let mut steps = Vec::new();
        let mut started = None;
        match act {
            Act::Nothing => return steps,
            Act::Open(page) => **menu = Menu::at(page),
            Act::Theme(theme) => {
                self.settings.theme = theme;
                self.look = themes::look(theme, self.settings.size);
                return vec![Step::Write(session::SETTINGS.into(), self.settings.write()), Step::LoadFonts(theme)];
            }
            Act::Size(size) => {
                self.settings.size = size;
                self.look = themes::look(self.settings.theme, size);
            }
            Act::Model(model) => {
                self.settings.model = model;
                **menu = Menu::at(Page::Briefs);
            }
            Act::Effort(effort) => {
                self.settings.effort = effort;
                **menu = Menu::at(Page::Briefs);
            }
            Act::Language(language) => {
                self.settings.language = language;
                **menu = Menu::at(Page::Briefs);
            }
            Act::Run(job) => {
                **menu = Menu::at(Page::of(&job));
                if self.running.is_some() {
                    menu.cause = Some(BUSY.into());
                }
                started = self.run(job);
            }
            Act::Type(ssid) => {
                let typing = Typing { ssid, keyboard: Keyboard::default(), painted: keyboard::Painted::default() };
                menu.typing = Some(typing);
                self.paint(now, picture, fonts);
                return vec![self.full(picture)];
            }
            Act::Forget(ssid) => {
                self.networks.retain(|network| network.ssid != ssid);
                steps.push(Step::Write(wpa::SECRETS.into(), wpa::secrets(&self.networks)));
                **menu = Menu::at(Page::Wifi);
            }
            Act::Sleep => return self.sleep(now, picture, fonts),
            Act::End(ending) => {
                let mut canvas = Canvas { picture, fonts, look: &self.look };
                match ending {
                    Ending::Poweroff => (self.look.art)(&mut canvas),
                    Ending::Stock => notice::paint(&mut canvas, &["Starting Amazon\u{2019}s interface."]),
                    Ending::Restart | Ending::Reboot => notice::paint(&mut canvas, &["Restarting."]),
                }
                return vec![self.full(picture), Step::End(ending)];
            }
        }
        if self.settings != before {
            steps.push(Step::Write(session::SETTINGS.into(), self.settings.write()));
        }
        self.paint(now, picture, fonts);
        steps.push(self.turn(picture));
        steps.extend(started);
        steps
    }

    /// Work a page of the settings asked for is over: the page shows what it brought, or why it failed, where it is still open.
    fn settled(
        &mut self,
        job: &Job,
        outcome: Result<&str, &str>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let mut page = Page::of(job);
        let is_open = matches!(&self.screen, Screen::Settings(menu) if menu.page == page);
        let mut steps = Vec::new();
        match (job, outcome) {
            (Job::Scan, Ok(results)) => (self.seen, page) = (wpa::seen(results), Page::Seen),
            (Job::Join(network), Ok(_)) => {
                self.networks = wpa::with(core::mem::take(&mut self.networks), network.clone());
                steps.push(Step::Write(wpa::SECRETS.into(), wpa::secrets(&self.networks)));
            }
            (Job::Models, Ok(ids)) => (self.models, page) = (ids.lines().map(String::from).collect(), Page::Model),
            _ => {}
        }
        if is_open {
            let cause = outcome.err().map(String::from);
            self.screen = Screen::Settings(Box::new(Menu { cause, ..Menu::at(page) }));
            if !self.is_delivering {
                self.paint(now, picture, fonts);
                steps.push(self.turn(picture));
            }
        }
        if core::mem::take(&mut self.is_delivering) {
            steps.extend(self.rest(now));
        }
        steps
    }

    /// Lays out the article whose file has come, under its lead picture where one came, and shows it where the reader left it.
    fn open(
        &mut self,
        at: usize,
        file: &str,
        lead: Option<Picture>,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let Some(entry) = self.index.entries.get(at) else { return Vec::new() };
        let body: String = library::split(file).map_or("", |(_, body)| body).into();
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let layout = Layout::new(&mut canvas, &head(entry), &body, Some(&self.patterns), lead.as_ref());
        let page = match entry.progress {
            Progress::Begun(position, _) => layout.page_of(position),
            Progress::Unread | Progress::Read => 0,
        };
        let mut pages = Pages::at(layout, page);
        pages.paint(&mut canvas, &ARTICLE_FOOT);
        self.screen = Screen::Article(Box::new(Reading { at, pages, body, lead, brief: None }));
        self.current = Some(at);
        self.arrived();
        vec![self.full(picture)]
    }

    /// Notes how far the article is read: begun at its page, or read once its last page has shown.
    fn arrived(&mut self) {
        let Screen::Article(reading) = &self.screen else { return };
        let (pages, entry) = (&reading.pages, &mut self.index.entries[reading.at]);
        if pages.page + 1 >= pages.layout.pages() {
            entry.progress = Progress::Read;
        } else if entry.progress != Progress::Read {
            let far = (pages.page * 100 / pages.layout.pages()) as u8;
            entry.progress = Progress::Begun(pages.layout.position_of(pages.page), far);
        }
    }

    /// The step that keeps the index where an article is open, whose progress it holds.
    fn kept(&self) -> Vec<Step> {
        match self.screen {
            Screen::Article(_) => vec![Step::Write(library::INDEX.into(), self.index.write())],
            Screen::Front | Screen::Settings(_) => Vec::new(),
        }
    }

    fn on_article(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let (is_brief, made) = match &mut reading.brief {
            None => (false, reading.pages.take(input, self.width)),
            Some(Brief::Shown(pages)) => (true, pages.take(input, self.width)),
            Some(Brief::Missing { painted, .. }) => (true, offered(painted, input)),
        };
        match (is_brief, made) {
            (_, Move::Nothing) => Vec::new(),
            (_, Move::Shown) => {
                if !is_brief {
                    self.arrived();
                }
                self.paint(now, picture, fonts);
                vec![self.turn(picture)]
            }
            (false, Move::Left) => self.leave(now, picture, fonts),
            (false, Move::Pressed(Button::Size)) => self.resize(picture, fonts),
            (false, Move::Pressed(Button::Brief)) => self.open_brief(now, picture, fonts),
            (true, Move::Pressed(Button::Brief)) => self.ask_brief(now, picture, fonts),
            (true, Move::Left | Move::Pressed(Button::Size)) => {
                if let Some(reading) = reading_of(&mut self.screen) {
                    reading.brief = None;
                }
                self.paint(now, picture, fonts);
                vec![self.full(picture)]
            }
        }
    }

    /// Goes back to the front page, the article's progress kept.
    fn leave(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let mut steps = self.kept();
        self.screen = Screen::Front;
        self.paint(now, picture, fonts);
        steps.push(self.full(picture));
        steps
    }

    /// Sets the article in the next text size, at the place it is read at.
    fn resize(&mut self, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        self.settings.size = (self.settings.size + 1) % SIZES;
        self.look = themes::look(self.settings.theme, self.settings.size);
        let pages = &mut reading.pages;
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let head = head(&self.index.entries[reading.at]);
        pages.layout = Layout::new(&mut canvas, &head, &reading.body, Some(&self.patterns), reading.lead.as_ref());
        pages.page = pages.layout.page_of(pages.place);
        pages.paint(&mut canvas, &ARTICLE_FOOT);
        vec![Step::Write(session::SETTINGS.into(), self.settings.write()), self.full(picture)]
    }

    /// Shows the open article's brief where one is kept, and the page that offers one where none is.
    fn open_brief(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &self.screen else { return Vec::new() };
        let entry = self.index.entries.get(reading.at).filter(|entry| entry.has_brief);
        match entry.and_then(|entry| library::brief_path(&entry.path)) {
            Some(path) => {
                self.awaiting = Awaiting::Brief;
                vec![Step::Read(path)]
            }
            None => self.offer(None, false, now, picture, fonts),
        }
    }

    /// Shows the page of a brief that is not there: over the article as a new screen, in place of the page before as a turned one.
    fn offer(
        &mut self,
        cause: Option<String>,
        is_writing: bool,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let is_new = reading.brief.is_none();
        reading.brief = Some(Brief::Missing { cause, is_writing, painted: Offer::default() });
        self.paint(now, picture, fonts);
        vec![if is_new { self.full(picture) } else { self.turn(picture) }]
    }

    /// Asks for the open article's brief, unless the network is in use.
    fn ask_brief(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &self.screen else { return Vec::new() };
        let Some(path) = self.index.entries.get(reading.at).map(|entry| entry.path.clone()) else { return Vec::new() };
        let Some(started) = self.run(Job::Brief(path)) else {
            return self.offer(Some(BUSY.into()), false, now, picture, fonts);
        };
        let mut steps = self.offer(None, true, now, picture, fonts);
        steps.push(started);
        steps
    }

    /// Sets the open article's brief, whose file has come, and shows its first page; a file that is not there is a brief that is offered.
    fn show_brief(&mut self, text: &str, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        if text.trim().is_empty() {
            return self.offer(None, false, now, picture, fonts);
        }
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let Some(entry) = self.index.entries.get(reading.at) else { return Vec::new() };
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let head = Head { title: &entry.title, source: &entry.source, facts: [BRIEF, &entry.source, &entry.published] };
        let layout = Layout::new(&mut canvas, &head, text, Some(&self.patterns), None);
        let is_new = reading.brief.is_none();
        reading.brief = Some(Brief::Shown(Box::new(Pages::at(layout, 0))));
        self.paint(now, picture, fonts);
        vec![if is_new { self.full(picture) } else { self.turn(picture) }]
    }

    /// A brief's request is over: marks the article where it is written, and shows it, or why there is none, on the page that waits for it.
    fn briefed(
        &mut self,
        path: &str,
        outcome: Result<&str, &str>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let kept = library::brief_path(path);
        let mut steps = Vec::new();
        if outcome.is_ok() {
            self.briefs.extend(kept.clone());
            self.index.entries.iter_mut().filter(|entry| entry.path == path).for_each(|entry| entry.has_brief = true);
            steps.push(Step::Write(library::INDEX.into(), self.index.write()));
        }
        let is_resting = self.dozing_from.is_some() || self.is_delivering;
        let waiting = reading_of(&mut self.screen).filter(|reading| {
            let is_its = self.index.entries.get(reading.at).is_some_and(|entry| entry.path == path);
            is_its && matches!(reading.brief, Some(Brief::Missing { is_writing: true, .. }))
        });
        match (waiting, is_resting, outcome) {
            (None, _, _) => {}
            // Under the sleep screen nothing is painted: the wake shows the article, or why its brief is not there.
            (Some(reading), true, Ok(_)) => reading.brief = None,
            (Some(reading), true, Err(cause)) => {
                let cause = Some(cause.into());
                reading.brief = Some(Brief::Missing { cause, is_writing: false, painted: Offer::default() });
            }
            (Some(_), false, Ok(_)) => {
                self.awaiting = Awaiting::Brief;
                steps.extend(kept.map(Step::Read));
            }
            (Some(_), false, Err(cause)) => {
                steps.extend(self.offer(Some(cause.into()), false, now, picture, fonts));
            }
        }
        if core::mem::take(&mut self.is_delivering) {
            steps.extend(self.rest(now));
        }
        steps
    }

    /// Shows the screen the Kindle went to sleep on, and fetches where the edition's time has passed without a fetch.
    fn wake(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        (self.dozing_from, self.is_delivering, self.alarm) = (None, false, None);
        self.idle_from = now.up;
        self.tracker = Tracker::new(self.width);
        self.paint(now, picture, fonts);
        let mut steps =
            vec![Step::Log("wake".into()), Step::Light(self.settings.light), self.full(picture), Step::ReadSupply];
        steps.extend(self.due(now));
        steps
    }

    /// The edition's time has come under the sleep screen: the screen stays, and the fetch's end sends the Kindle back to sleep.
    fn deliver(&mut self) -> Vec<Step> {
        (self.dozing_from, self.is_delivering, self.alarm) = (None, true, None);
        let mut steps = vec![Step::Log("edition due".into())];
        steps.extend(self.run(Job::Fetch));
        steps
    }

    /// Shows the sleep screen and puts the Kindle to rest.
    fn sleep(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.panel = None;
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        (self.look.art)(&mut canvas);
        let mut steps = self.kept();
        steps.extend([self.full(picture), Step::Light(0)]);
        steps.extend(self.rest(now));
        steps
    }

    /// The steps that suspend the Kindle under its sleep screen with the alarm set for the next edition; what runs on the network is waited for.
    fn rest(&mut self, now: &Now) -> Vec<Step> {
        if self.running.is_some() {
            self.is_delivering = true;
            return vec![Step::Log("sleep once the network is free".into())];
        }
        let (hour, minute) = power::EDITION;
        let alarm = self.settings.zone().next(now.wall.seconds, hour, minute);
        self.alarm = Some(alarm);
        vec![Step::Log(format!("sleep, alarm {alarm}")), Step::Alarm(alarm), Step::Suspend]
    }
}

/// What stands over an article's first page.
fn head(entry: &Entry) -> Head<'_> {
    Head { title: &entry.title, source: &entry.source, facts: [&entry.author, &entry.source, &entry.published] }
}

fn reading_of(screen: &mut Screen) -> Option<&mut Reading> {
    if let Screen::Article(reading) = screen { Some(reading) } else { None }
}

/// What an input makes of the page of a brief that is not there.
fn offered(page: &Offer, input: Input) -> Move {
    let is_pressed = |at: Point| page.button.as_ref().is_some_and(|area| contains(area, at));
    match input {
        Input::Gesture(Gesture::Tap(at)) if is_pressed(at) => Move::Pressed(Button::Brief),
        Input::Gesture(Gesture::Tap(at)) if at.y < page.top => Move::Left,
        Input::Gesture(swipe) if swipe.way() == Some(Way::Up) => Move::Left,
        _ => Move::Nothing,
    }
}

/// The step that shows the quick panel's part of the screen anew, where the panel comes or goes.
fn over(panel: Panel) -> Step {
    Step::Show(Refresh { area: panel.area, waveform: Waveform::Gc16, is_full: true })
}

fn contains(area: &crate::gfx::Rect, at: Point) -> bool {
    (area.left..area.right()).contains(&at.x) && (area.top..area.bottom()).contains(&at.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::WHITE;

    const BATTERY: &str = "POWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_CAPACITY=99\n";
    /// 2026-12-15 16:41:01 UTC.
    const EVENING: i64 = 1_797_352_861;
    /// 06:30 UTC of the day after.
    const MORNING: i64 = 1_797_402_600;
    const PATH: &str = "library/aeon/2026-12-14-a.md";
    const LEAD: &str = "library/aeon/2026-12-14-a.lead.png";
    const KEPT_BRIEF: &str = "library/aeon/2026-12-14-a.brief.md";
    const FETCH: Step = Step::Work(Job::Fetch);
    const FETCHED: Happening = Happening::Worked { job: &Job::Fetch, outcome: Ok("") };

    struct Bench {
        view: View,
        picture: Picture,
        fonts: Fonts,
    }

    impl Bench {
        /// An interface whose last edition came at a moment.
        fn fetched(at: i64) -> Self {
            let edition = Edition { fetched: at, ..Edition::default() }.write();
            let setup = Setup { settings: "", index: "", edition: &edition, patterns: "", exceptions: "" };
            Self { view: View::new(&setup, 1072), picture: Picture::new(1072, 1448, WHITE), fonts: Fonts::default() }
        }

        fn new() -> Self {
            Self::fetched(EVENING)
        }

        fn feed(&mut self, happening: Happening, seconds: i64, up: u64) -> Vec<Step> {
            let now = Now { wall: Stamp { seconds, micros: 0 }, up };
            self.view.feed(happening, &now, &mut self.picture, &self.fonts)
        }

        /// Presses the power key and lets it go, and returns what the release brings.
        fn press_power(&mut self, seconds: i64, up: u64) -> Vec<Step> {
            assert_eq!(self.feed(power_key(seconds, 1), seconds, up), [], "the press alone does nothing");
            self.feed(power_key(seconds, 0), seconds, up)
        }

        /// A library of one article of 300 paragraphs, more than ten pages, indexed and shown on the front page; its file comes with a line more of front matter.
        fn with_article(field: &str) -> (Self, String) {
            let mut bench = Self::new();
            let body: String = (0..300).map(|number| format!("Paragraph {number} of the piece.\n\n")).collect();
            let file =
                format!("---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 200\n{field}---\n\n{body}");
            let files = [String::from(PATH)];
            assert_eq!(
                bench.feed(Happening::Listed(&files), EVENING, 0),
                [Step::Read(PATH.into())],
                "the article the index lacks"
            );
            let steps = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
            assert!(
                matches!(steps.as_slice(), [Step::Write(path, index), Step::Show(_)] if path == library::INDEX && index.contains("A Piece"))
            );
            (bench, file)
        }

        /// The same, its article opened.
        fn reading() -> Self {
            let (mut bench, file) = Self::with_article("");
            bench.tap(500, 200);
            bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
            bench
        }

        /// The same, the page that offers its brief opened from the foot.
        fn offered() -> Self {
            let mut bench = Self::reading();
            let steps = bench.tap(110, 1400);
            assert_eq!(steps[1], whole(&bench.picture, Waveform::Gc16, true), "the brief's page is a new screen");
            bench
        }

        fn tap(&mut self, x: i32, y: i32) -> Vec<Step> {
            self.feed(Happening::Request(Input::Gesture(Gesture::Tap(Point { x, y }))), EVENING, 0)
        }

        fn swipe(&mut self, from: (i32, i32), to: (i32, i32)) -> Vec<Step> {
            let gesture = Gesture::between(Point { x: from.0, y: from.1 }, Point { x: to.0, y: to.1 });
            self.feed(Happening::Request(Input::Gesture(gesture)), EVENING, 0)
        }

        fn worked(&mut self, job: Job, outcome: Result<&str, &str>, seconds: i64) -> Vec<Step> {
            self.feed(Happening::Worked { job: &job, outcome }, seconds, 0)
        }

        /// An interface whose settings are open, for a Kindle that knows one network.
        fn in_settings() -> Self {
            let mut bench = Self::new();
            bench.feed(Happening::Listed(&[]), EVENING, 0);
            let asked = bench.tap(500, 40);
            let reads = [Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage];
            assert_eq!(asked[1..4], reads, "a tap in the front page's top band asks for what the settings tell of");
            bench.feed(Happening::Loaded { path: wpa::SECRETS, bytes: b"Home\tcorrect horse\n" }, EVENING, 0);
            let shown = bench.feed(Happening::Storage { free: 1, total: 2 }, EVENING, 0);
            assert_eq!(shown, [whole(&bench.picture, Waveform::Gc16, true)], "and shows them once it has come");
            bench
        }

        /// Taps the row of the open page that asks for this.
        fn choose(&mut self, act: &Act) -> Vec<Step> {
            let Screen::Settings(menu) = &self.view.screen else { panic!("the settings are open") };
            let place = menu.acts.iter().position(|row| row == act).expect("a row that asks for it");
            let (area, _) = menu.painted.rows.iter().find(|(_, row)| *row == place).expect("the row is shown");
            self.tap(area.left + area.width / 2, area.top + area.height / 2)
        }

        fn page(&self) -> Option<&Page> {
            if let Screen::Settings(menu) = &self.view.screen { Some(&menu.page) } else { None }
        }
    }

    fn whole(picture: &Picture, waveform: Waveform, is_full: bool) -> Step {
        Step::Show(Refresh { area: picture.area(), waveform, is_full })
    }

    fn power_key(seconds: i64, value: i32) -> Happening<'static> {
        Happening::Event(Device::Keys, Event { seconds: seconds as u32, micros: 0, kind: 1, code: 116, value })
    }

    #[test]
    fn session_begins_with_the_library() {
        let mut bench = Bench::new();
        assert_eq!(
            bench.feed(Happening::Started, EVENING, 0),
            [Step::Light(power::BOOT_LIGHT), Step::List, Step::ReadSupply],
            "the light is set as it was kept, and the library is asked for"
        );
        let steps = bench.feed(Happening::Listed(&[]), EVENING, 0);
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(
            steps,
            [Step::Write(library::INDEX.into(), String::new()), shown],
            "an empty library shows an empty front page"
        );
        let mut late = Bench::fetched(EVENING - 86_400);
        let begun = late.feed(Happening::Started, EVENING, 0);
        assert_eq!(begun.last(), Some(&FETCH), "an edition that is due is fetched");
    }

    #[test]
    fn article_opens_turns_and_is_left() {
        let (mut bench, file) = Bench::with_article("");
        assert_eq!(
            bench.tap(500, 200),
            [Step::Log("tap 500 200".into()), Step::Read(PATH.into()), Step::ReadSupply],
            "a tap on its line asks for the article"
        );
        let opened = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)], "it opens as a new screen");
        let turned = bench.tap(900, 700);
        assert_eq!(
            turned[1],
            whole(&bench.picture, Waveform::Reagl, false),
            "a tap on the right turns the page without a flash"
        );
        let back = bench.feed(Happening::Request(Input::Key(Key::Previous)), EVENING, 0);
        assert_eq!(back[1], whole(&bench.picture, Waveform::Reagl, false), "the page key turns back");
        assert_eq!(
            bench.feed(Happening::Request(Input::Key(Key::Previous)), EVENING, 0).len(),
            2,
            "before the first page is nothing"
        );
        bench.tap(900, 700);
        let swipe = Input::Gesture(Gesture::between(Point { x: 500, y: 1200 }, Point { x: 500, y: 300 }));
        let left = bench.feed(Happening::Request(swipe), EVENING, 0);
        let Step::Write(path, index) = &left[1] else { panic!("the index is kept: {left:?}") };
        let progress = Index::parse(index).entries[0].progress;
        assert_eq!(path, library::INDEX, "the index's own file");
        assert!(
            matches!(progress, Progress::Begun(position, far) if position.block > 0 && far > 0),
            "a swipe up keeps where the reader was, on the second page: {progress:?}"
        );
        assert_eq!(left[2], whole(&bench.picture, Waveform::Gc16, true), "and shows the front page");
    }

    #[test]
    fn lead_picture_heads_the_first_page() {
        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.tap(500, 200);
        let asked = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        assert_eq!(asked, [Step::Read(LEAD.into())], "an article that names an image is opened with its picture");
        let lead = png::encode(4, 2, &[0; 8]);
        let opened = bench.feed(Happening::Loaded { path: LEAD, bytes: &lead }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)]);
        let black = bench.picture.pixels().iter().filter(|pixel| **pixel == 0).count();
        assert!(black > 400 * 200, "the picture fills the column's width: {black} black pixels");
        bench.tap(900, 700);
        let back = bench.feed(Happening::Request(Input::Key(Key::Previous)), EVENING, 0);
        assert_eq!(
            back[1],
            whole(&bench.picture, Waveform::Gc16, true),
            "a turn to the picture's page drives it whole"
        );

        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.tap(500, 200);
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        let opened = bench.feed(Happening::Loaded { path: LEAD, bytes: &[] }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)], "without its picture's file it opens bare");
    }

    #[test]
    fn sixth_turn_is_a_full_refresh() {
        let mut bench = Bench::reading();
        let shows: Vec<Step> = (0..6).map(|_| bench.tap(900, 700).remove(1)).collect();
        let partial = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(
            shows[..5],
            [partial.clone(), partial.clone(), partial.clone(), partial.clone(), partial],
            "five turns leave their traces"
        );
        assert_eq!(shows[5], whole(&bench.picture, Waveform::Gc16, true), "the sixth clears them");
    }

    #[test]
    fn foot_changes_the_size_and_the_top_band_goes_back() {
        let mut bench = Bench::reading();
        for size in ["size 2\n", "size 3\n"] {
            let sized = bench.tap(962, 1400);
            assert!(
                matches!(&sized[1], Step::Write(path, settings) if path == session::SETTINGS && settings.contains(size)),
                "each tap on the right word sets the next size and keeps it"
            );
        }
        let turned = bench.tap(536, 1400);
        assert_eq!(turned[1], whole(&bench.picture, Waveform::Reagl, false), "between the words the page turns");
        let page = |bench: &mut Bench| reading_of(&mut bench.view.screen).map(|reading| reading.pages.page);
        (0..3).for_each(|_| drop(bench.tap(900, 700)));
        assert_eq!(page(&mut bench), Some(4));
        (0..SIZES).for_each(|_| drop(bench.tap(962, 1400)));
        assert_eq!(page(&mut bench), Some(4), "once through the sizes is the page the reader was on");
        let back = bench.tap(500, 40);
        assert!(matches!(&back[1], Step::Write(path, _) if path == library::INDEX), "the progress is kept");
        assert!(matches!(bench.view.screen, Screen::Front), "and the front page shown");
    }

    #[test]
    fn squeeze_of_a_page_key_turns_one_page() {
        let mut bench = Bench::reading();
        (0..3).for_each(|_| drop(bench.tap(900, 700)));
        let event = |kind, code, value| Event { seconds: 0, micros: 0, kind, code, value };
        let touched = [(3, 0x39, 1), (3, 0x35, 17), (3, 0x36, 883), (0, 0, 0)];
        let lifted = [(3, 0x39, -1), (0, 0, 0)];
        for (kind, code, value) in touched {
            bench.feed(Happening::Event(Device::Panel, event(kind, code, value)), EVENING, 0);
        }
        bench.feed(Happening::Event(Device::Keys, event(1, 104, 1)), EVENING, 0);
        bench.feed(Happening::Event(Device::Keys, event(1, 104, 0)), EVENING, 0);
        for (kind, code, value) in lifted {
            bench.feed(Happening::Event(Device::Panel, event(kind, code, value)), EVENING, 0);
        }
        let page = reading_of(&mut bench.view.screen).map(|reading| reading.pages.page);
        assert_eq!(page, Some(2), "the touch a squeeze brings with it is no tap");
    }

    #[test]
    fn brief_is_asked_for_written_and_shown() {
        let mut bench = Bench::offered();
        let asked = bench.tap(300, 500);
        let turned = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(
            asked[1..3],
            [turned.clone(), Step::Work(Job::Brief(PATH.into()))],
            "the page's button says the brief is being written, and asks for it"
        );
        assert_eq!(bench.tap(300, 500).len(), 2, "while it is written there is nothing to tap");
        let steps = bench.worked(Job::Brief(PATH.into()), Ok(""), EVENING);
        let [Step::Write(_, index), Step::Read(path)] = steps.as_slice() else { panic!("the brief's file: {steps:?}") };
        assert!(Index::parse(index).entries[0].has_brief, "the article is marked");
        assert_eq!(path, KEPT_BRIEF, "and its brief is read");
        let text = "## Thesis\n\nIt holds.\n\n## Points\n\n- One.\n- Two.\n";
        let shown = bench.feed(Happening::Loaded { path: KEPT_BRIEF, bytes: text.as_bytes() }, EVENING, 0);
        assert_eq!(shown, [turned], "the brief takes the page's place");
        let article = whole(&bench.picture, Waveform::Gc16, true);
        let past = bench.feed(Happening::Request(Input::Key(Key::Next)), EVENING, 0);
        assert_eq!(past[1], article, "a turn past the brief's last page goes back to the article");
        let again = bench.tap(110, 1400);
        assert_eq!(again[1], Step::Read(KEPT_BRIEF.into()), "a brief that is kept is read, not asked for again");
        bench.feed(Happening::Loaded { path: KEPT_BRIEF, bytes: text.as_bytes() }, EVENING, 0);
        assert_eq!(bench.tap(500, 40)[1], article, "and its top band goes back to the article");
    }

    #[test]
    fn turn_past_an_articles_end_is_the_front_page() {
        let mut bench = Bench::new();
        bench.feed(Happening::Listed(&[String::from(PATH)]), EVENING, 0);
        let file = "---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 9\n---\n\nOne page of it.\n";
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        bench.tap(500, 200);
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        let past = bench.feed(Happening::Request(Input::Key(Key::Next)), EVENING, 0);
        let Step::Write(path, index) = &past[1] else { panic!("the index is kept: {past:?}") };
        assert_eq!((path.as_str(), Index::parse(index).entries[0].progress), (library::INDEX, Progress::Read));
        assert_eq!(past[2], whole(&bench.picture, Waveform::Gc16, true), "past the last page lies the front page");
    }

    #[test]
    fn brief_that_fails_says_why() {
        let mut bench = Bench::offered();
        let job = Job::Brief(PATH.into());
        bench.tap(300, 500);
        let steps = bench.worked(job.clone(), Err("OpenAI answered 401."), EVENING);
        assert_eq!(steps, [whole(&bench.picture, Waveform::Reagl, false)], "the page says why there is none");
        let again = bench.tap(300, 500);
        assert_eq!(again[2], Step::Work(job.clone()), "and offers another try");

        let mut busy = Bench::offered();
        busy.feed(Happening::FetchAsked, EVENING, 0);
        let refused = busy.tap(300, 500);
        assert!(!refused.contains(&Step::Work(job.clone())), "while a fetch runs no brief is asked for");
        let again = busy.feed(Happening::FetchAsked, EVENING, 0);
        assert_eq!(again, [Step::Log("the network is in use".into())], "nor a second fetch");

        let mut asleep = Bench::offered();
        asleep.tap(300, 500);
        let slept = asleep.press_power(EVENING, 0);
        assert_eq!(slept.last(), Some(&Step::Log("sleep once the network is free".into())));
        let steps = asleep.worked(job, Ok(""), EVENING + 30);
        assert_eq!(
            steps.last(),
            Some(&Step::Suspend),
            "a brief that ends under the sleep screen lets the Kindle sleep"
        );
    }

    #[test]
    fn kept_briefs_mark_their_articles() {
        let mut bench = Bench::new();
        let files = [String::from(KEPT_BRIEF), String::from(PATH)];
        bench.feed(Happening::Listed(&files), EVENING, 0);
        let file = "---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 9\n---\n\nText.\n";
        let steps = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        let Step::Write(_, index) = &steps[0] else { panic!("the index is kept: {steps:?}") };
        assert!(Index::parse(index).entries[0].has_brief, "an article whose brief lies beside it is marked");
    }

    #[test]
    fn power_key_sleeps_until_the_edition() {
        let mut bench = Bench::new();
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        let steps = bench.press_power(EVENING, 0);
        let slept = [
            shown.clone(),
            Step::Light(0),
            Step::Log(format!("sleep, alarm {MORNING}")),
            Step::Alarm(MORNING),
            Step::Suspend,
        ];
        assert_eq!(steps, slept, "the sleep screen, the light out, the alarm at 06:30, then the suspend");

        let woken = [Step::Log("wake".into()), Step::Light(power::BOOT_LIGHT), shown, Step::ReadSupply];
        assert_eq!(bench.feed(Happening::Woke, EVENING + 60, 0), woken, "a wake before the alarm brings no edition");
        let press = bench.feed(power_key(EVENING + 59, 1), EVENING + 60, 0);
        assert_eq!(press, [Step::Log("wake press".into())], "the press that woke the Kindle does not send it back");
        assert_eq!(bench.feed(power_key(EVENING + 60, 0), EVENING + 60, 0), [], "nor does its release");
        let again = bench.press_power(EVENING + 61, 0);
        assert_eq!(again.last(), Some(&Step::Suspend), "a press after the wake does, once the key is let go");
    }

    #[test]
    fn alarm_delivers_the_edition_under_the_sleep_screen() {
        let mut bench = Bench::new();
        bench.press_power(EVENING, 0);
        let steps = bench.feed(Happening::Woke, MORNING - 1, 0);
        assert_eq!(
            steps,
            [Step::Log("edition due".into()), FETCH],
            "the alarm's wake, which the system's clock may tell a second early, fetches and shows nothing"
        );
        let tap = Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }));
        assert_eq!(bench.feed(Happening::Request(tap), MORNING, 0), [], "the sleep screen takes no tap");
        let steps = bench.feed(FETCHED, MORNING + 40, 0);
        let asked = [Step::Read(edition::LAST.into()), Step::Read(edition::FEEDS.into()), Step::List];
        assert_eq!(steps, asked, "the fetch's end asks what it brought");
        let edition = Edition { fetched: MORNING + 40, kept: 3, failed: 0 }.write();
        bench.feed(Happening::Loaded { path: edition::LAST, bytes: edition.as_bytes() }, MORNING + 40, 0);
        let steps = bench.feed(Happening::Listed(&[]), MORNING + 40, 0);
        let next = MORNING + 86_400;
        assert_eq!(
            steps[1..],
            [Step::Log(format!("sleep, alarm {next}")), Step::Alarm(next), Step::Suspend],
            "and the Kindle sleeps again, until the next edition"
        );
        let woken = bench.feed(Happening::Woke, MORNING + 3600, 0);
        assert_eq!(woken.last(), Some(&Step::ReadSupply), "a wake after it finds the edition in and fetches nothing");
    }

    #[test]
    fn missed_edition_is_fetched_at_the_next_wake() {
        let mut bench = Bench::new();
        bench.press_power(EVENING, 0);
        bench.feed(Happening::Woke, MORNING, 0);
        let woken = bench.press_power(MORNING + 5, 0);
        assert_eq!(woken[0], Step::Log("wake".into()), "the power key ends the wait under the sleep screen");
        bench.feed(FETCHED, MORNING + 40, 0);
        let last = Edition { fetched: EVENING, ..Edition::default() }.write();
        bench.feed(Happening::Loaded { path: edition::LAST, bytes: last.as_bytes() }, MORNING + 40, 0);
        let steps = bench.feed(Happening::Listed(&[]), MORNING + 40, 0);
        assert_eq!(steps.len(), 1, "a fetch that ends while the reader reads sends nothing to sleep");
        let slept = bench.press_power(MORNING + 60, 0);
        assert_eq!(slept.last(), Some(&Step::Suspend));
        let woken = bench.feed(Happening::Woke, MORNING + 120, 0);
        assert_eq!(woken.last(), Some(&FETCH), "a fetch that reached no network leaves the edition due");
        let slept = bench.press_power(MORNING + 130, 0);
        assert_eq!(
            slept.last(),
            Some(&Step::Log("sleep once the network is free".into())),
            "a fetch that runs is waited for"
        );
    }

    #[test]
    fn fetch_brings_articles_to_the_front_page() {
        let mut bench = Bench::reading();
        bench.tap(900, 700);
        bench.feed(FETCHED, EVENING, 0);
        let files = [String::from("library/aeon/2026-12-15-b.md"), String::from(PATH)];
        assert_eq!(bench.feed(Happening::Listed(&files), EVENING, 0), [Step::Read(files[0].clone())]);
        let newer = "---\ntitle: Newer\nsource: aeon\npublished: 2026-12-15\nwords: 9\n---\n\nText.\n";
        let steps = bench.feed(Happening::Loaded { path: &files[0], bytes: newer.as_bytes() }, EVENING, 0);
        assert!(matches!(steps.as_slice(), [Step::Write(path, _)] if path == library::INDEX), "an open article stays");
        let swipe = Input::Gesture(Gesture::between(Point { x: 500, y: 1200 }, Point { x: 500, y: 300 }));
        let left = bench.feed(Happening::Request(swipe), EVENING, 0);
        let Step::Write(_, index) = &left[1] else { panic!("the index is kept: {left:?}") };
        let entries = Index::parse(index).entries;
        assert_eq!(entries[0].progress, Progress::Unread, "the newer article stands first, unread");
        assert_ne!(entries[1].progress, Progress::Unread, "and the open one keeps its own progress behind it");

        let (mut bench, _) = Bench::with_article("");
        bench.feed(FETCHED, EVENING, 0);
        let steps = bench.feed(Happening::Listed(&[String::from(PATH)]), EVENING, 0);
        assert_eq!(steps.len(), 1, "a fetch that brought nothing repaints nothing");
        let steps = bench.feed(Happening::Listed(&[]), EVENING, 0);
        assert_eq!(steps.len(), 2, "a front page whose article is gone is shown anew");
    }

    #[test]
    fn refused_suspend_dozes() {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        let mut bench = Bench::new();
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        bench.press_power(EVENING, 0);
        let steps = bench.feed(Happening::Refused, EVENING, 10);
        assert_eq!(steps, [Step::Log("suspend refused".into())], "the sleep screen stays");
        let tap = Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }));
        assert_eq!(bench.feed(Happening::Request(tap), EVENING, 20), [], "a tap wakes nothing");
        let later = Now { wall: Stamp { seconds: EVENING, micros: 0 }, up: 20 };
        assert_eq!(bench.view.tick_in(&later), idle - 10, "the next try to sleep comes an idle time after the last");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle + 10), [Step::Suspend], "the try");
        bench.feed(Happening::Refused, EVENING + 600, idle + 10);
        let near = Now { wall: Stamp { seconds: MORNING - 5, micros: 0 }, up: idle + 10 };
        assert_eq!(bench.view.tick_in(&near), 5 * MILLISECONDS, "the alarm comes before the next try");
        let steps = bench.feed(Happening::Tick, MORNING, idle + 20);
        assert_eq!(steps, [Step::Log("edition due".into()), FETCH], "at the alarm's time it fetches by itself");
        bench.feed(FETCHED, MORNING + 40, idle + 30);
        let steps = bench.feed(Happening::Listed(&[]), MORNING + 40, idle + 30);
        assert_eq!(steps.last(), Some(&Step::Suspend), "and tries to sleep again");
        bench.feed(Happening::Refused, MORNING + 40, 2 * idle);

        let woken = [Step::Log("wake".into()), Step::Light(power::BOOT_LIGHT), shown, Step::ReadSupply, FETCH];
        assert_eq!(bench.press_power(MORNING + 90, 2 * idle), woken, "the power key ends the doze");
    }

    #[test]
    fn idle_sleeps_off_the_cable_alone() {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        let mut bench = Bench::new();
        bench.feed(Happening::Started, EVENING, 0);
        assert_eq!(bench.view.tick_in(&Now { up: 1000, ..Now::default() }), idle - 1000, "the idle time that is left");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle - 1), [], "a tick before its time");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle), [Step::ReadSupply], "at its time the cable decides");
        let steps = bench.feed(Happening::Supply { battery: BATTERY, cable: "1" }, EVENING, idle);
        assert_eq!(steps, [], "on the cable the Kindle stays awake");
        assert_eq!(bench.view.tick_in(&Now { up: idle, ..Now::default() }), idle, "and counts anew");
        bench.feed(Happening::Tick, EVENING, 2 * idle);
        let steps = bench.feed(Happening::Supply { battery: BATTERY, cable: "0" }, EVENING, 2 * idle);
        assert_eq!(steps.last(), Some(&Step::Suspend), "off the cable it sleeps");
        let steps = bench.feed(Happening::Supply { battery: BATTERY, cable: "0" }, EVENING, 2 * idle);
        assert_eq!(steps, [], "a later look at the battery sleeps nothing");
    }

    #[test]
    fn fetch_runs_once_and_keeps_awake() {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        let mut bench = Bench::new();
        assert_eq!(bench.feed(Happening::FetchAsked, EVENING, 0), [FETCH], "a fetch is started");
        let again = bench.feed(Happening::FetchAsked, EVENING, 1);
        assert_eq!(again, [Step::Log("the network is in use".into())], "a second is not, while the first runs");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle), [], "the idle time does not sleep a fetch");
        bench.feed(FETCHED, EVENING, idle + 5);
        assert_eq!(
            bench.feed(Happening::Tick, EVENING, 2 * idle + 5),
            [Step::ReadSupply],
            "once it has ended the idle time counts again"
        );
    }

    #[test]
    fn settings_open_change_and_are_left() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Theme));
        let chosen = bench.choose(&Act::Theme(Theme::Night));
        assert!(matches!(&chosen[1], Step::Write(path, file) if path == session::SETTINGS && file.contains("night")));
        assert_eq!(chosen[2], Step::LoadFonts(Theme::Night), "a theme's strikes are loaded before it is shown");
        let shown = bench.feed(Happening::FontsLoaded, EVENING, 0);
        assert_eq!(shown, [whole(&bench.picture, Waveform::Gc16, true)]);
        assert_eq!(bench.picture.pixels()[0], 0, "Night is white on black");
        bench.tap(500, 40);
        assert_eq!(bench.page(), Some(&Page::Root), "the top band goes back");
        bench.choose(&Act::Open(Page::Briefs));
        bench.choose(&Act::Open(Page::Effort));
        let chosen = bench.choose(&Act::Effort("low"));
        assert!(matches!(&chosen[1], Step::Write(_, file) if file.contains("effort low\n")), "a choice is kept");
        assert_eq!(bench.page(), Some(&Page::Briefs), "and leads back to its page");
        bench.swipe((500, 1200), (500, 300));
        bench.swipe((500, 1200), (500, 300));
        assert_eq!(bench.page(), None, "a swipe up leaves page by page, the first to the front page");
    }

    #[test]
    fn network_is_scanned_typed_and_joined() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Wifi));
        let asked = bench.choose(&Act::Run(Job::Scan));
        assert_eq!(asked[2], Step::Work(Job::Scan), "the page says what it waits for, then the scan starts");
        let again = bench.choose(&Act::Run(Job::Scan));
        assert!(!again.contains(&Step::Work(Job::Scan)), "one scan at a time");
        bench.worked(Job::Scan, Ok("head\na\t2437\t-50\t[WPA2-PSK-CCMP][ESS]\tCafe\n"), EVENING);
        assert_eq!(bench.page(), Some(&Page::Seen), "what it saw takes the page's place");
        bench.choose(&Act::Type("Cafe".into()));
        let press = |bench: &mut Bench, wanted: keyboard::Key| {
            let Screen::Settings(menu) = &bench.view.screen else { panic!("the settings are open") };
            let typing = menu.typing.as_ref().expect("the keyboard is up");
            let (area, _) = typing.painted.keys.iter().find(|(_, key)| *key == wanted).expect("the key is shown");
            bench.tap(area.left + area.width / 2, area.top + area.height / 2)
        };
        "opensesame".chars().for_each(|letter| drop(press(&mut bench, keyboard::Key::Character(letter))));
        let joined = press(&mut bench, keyboard::Key::Enter);
        let job = Job::Join(Network { ssid: "Cafe".into(), passphrase: "opensesame".into() });
        assert_eq!(joined[2], Step::Work(job.clone()));
        bench.worked(job.clone(), Err("The network did not take the Kindle in."), EVENING);
        assert_eq!((bench.page(), bench.view.networks.len()), (Some(&Page::Wifi), 1), "one that refuses is not known");
        let kept = bench.worked(job, Ok(""), EVENING);
        let both = "Home\tcorrect horse\nCafe\topensesame\n";
        assert_eq!(kept[0], Step::Write(wpa::SECRETS.into(), both.into()), "one that took the Kindle in is");
        bench.choose(&Act::Open(Page::Known("Home".into())));
        let forgot = bench.choose(&Act::Forget("Home".into()));
        assert_eq!(forgot[1], Step::Write(wpa::SECRETS.into(), "Cafe\topensesame\n".into()), "a forgotten one is gone");
    }

    #[test]
    fn models_are_listed_and_chosen() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Briefs));
        bench.choose(&Act::Run(Job::Models));
        bench.worked(Job::Models, Ok("gpt-7-luna\ngpt-6.1-terra"), EVENING);
        let chosen = bench.choose(&Act::Model("gpt-7-luna".into()));
        assert!(matches!(&chosen[1], Step::Write(_, file) if file.contains("model gpt-7-luna\n")));
        bench.choose(&Act::Run(Job::Models));
        bench.tap(500, 40);
        assert_eq!(bench.worked(Job::Models, Ok("gpt-7-luna"), EVENING), [], "a page that was left is not shown again");
        assert_eq!(bench.page(), Some(&Page::Root));
    }

    #[test]
    fn fetch_runs_from_the_settings() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Edition));
        assert_eq!(bench.choose(&Act::Run(Job::Fetch))[2], FETCH);
        bench.feed(FETCHED, EVENING, 0);
        let shown = bench.feed(Happening::Listed(&[]), EVENING, 0);
        assert_eq!(
            shown[1],
            whole(&bench.picture, Waveform::Gc16, true),
            "its end shows the page with what it brought"
        );
        bench.tap(500, 40);
        bench.choose(&Act::Open(Page::Theme));
        bench.feed(FETCHED, EVENING, 0);
        assert_eq!(bench.feed(Happening::Listed(&[]), EVENING, 0).len(), 1, "a page that tells nothing of it stays");
    }

    #[test]
    fn settings_end_the_session() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Power));
        let off = bench.choose(&Act::End(Ending::Poweroff));
        assert_eq!(off[2], Step::End(Ending::Poweroff), "the sleep art first, which stays on the panel");
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Power));
        bench.choose(&Act::Open(Page::Stock));
        assert_eq!(bench.choose(&Act::End(Ending::Stock))[2], Step::End(Ending::Stock), "after a page that says so");
    }

    #[test]
    fn panel_comes_down_and_sets_the_light() {
        let mut bench = Bench::reading();
        assert_eq!(bench.swipe((500, 300), (500, 900)).len(), 2, "a swipe down from the middle is nothing");
        let opened = bench.swipe((500, 20), (500, 600));
        let panel = bench.view.panel.expect("the panel is open");
        assert_eq!(opened[1], over(panel), "only its part of the screen is shown anew");
        let slider = panel.slider;
        let set = bench.tap(slider.left + slider.width / 2, slider.top + 50);
        assert_eq!(set[1], Step::Light(1023), "half the way is a quarter of the light");
        assert!(
            matches!(&set[3], Step::Write(path, file) if path == session::SETTINGS && file.contains("light 1023\n"))
        );
        let dragged = bench.swipe((slider.left, 50), (1071, 60));
        assert_eq!(dragged[1], Step::Light(power::MOST_LIGHT), "a drag past its end is the brightest");
        let before = bench.view.settings.clone();
        assert_eq!(bench.tap(500, 900)[1], over(panel), "a tap below closes it");
        assert!(bench.view.panel.is_none() && bench.view.settings == before);
        bench.swipe((500, 20), (500, 600));
        let slept = bench.press_power(EVENING, 0);
        assert!(slept.contains(&Step::Suspend) && bench.view.panel.is_none(), "the power key sleeps from it too");
    }

    #[test]
    fn spent_battery_powers_off() {
        let mut bench = Bench::new();
        let spent = "POWER_SUPPLY_VOLTAGE_NOW=3400\nPOWER_SUPPLY_CAPACITY=2\n";
        let steps = bench.feed(Happening::Supply { battery: spent, cable: "0" }, EVENING, 0);
        assert_eq!(steps.last(), Some(&Step::End(Ending::Poweroff)), "below the limits the Kindle switches off");
        let steps = bench.feed(Happening::Supply { battery: spent, cable: "1" }, EVENING, 0);
        assert_eq!(steps, [], "on the cable it charges");
        let steps = bench.feed(Happening::Supply { battery: "", cable: "0" }, EVENING, 0);
        assert_eq!(steps, [Step::Log("battery not read".into())], "a file that is not the battery's");
    }
}
