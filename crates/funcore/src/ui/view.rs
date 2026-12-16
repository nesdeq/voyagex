use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::codec::png;
use crate::domain::archive::{self, Line, Shelf};
use crate::domain::edition::{self, Edition, Feeds};
use crate::domain::library::{self, Entry, Index, Position, Progress, Section};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{Settings, Theme};
use crate::domain::sources::Source;
use crate::gfx::face::Fonts;
use crate::gfx::picture::Picture;
use crate::gfx::{Rect, Refresh, Waveform};
use crate::input::evdev::Event;
use crate::input::keys::{Key, Stroke};
use crate::input::touch::{Gesture, Point, Tracker, Way};
use crate::input::{Device, Input};
use crate::net::wpa::{self, Network, Seen};
use crate::session::{self, Ending};
use crate::text::hyphen::Patterns;
use crate::ui::elements::{Canvas, Foot, Frame, TARGET};
use crate::ui::job::Job;
use crate::ui::keyboard::{self, Keyboard};
use crate::ui::look::{Chrome, Look};
use crate::ui::pages::{Act, Facts, Page, battery};
use crate::ui::screens::article::{Head, Layout, Painted};
use crate::ui::screens::brief::{self, Offer};
use crate::ui::screens::listing;
use crate::ui::screens::menu::{self, Row};
use crate::ui::screens::panel::{self, Panel};
use crate::ui::{notice, themes};

const MILLISECONDS: u64 = 1000;
/// The partial page turns after which a full refresh clears their traces: KOReader's default.
const FULL_EVERY: u32 = 6;
/// The waveform of a partial page turn.
const TURN: Waveform = Waveform::Reagl;
/// The field of an article's front matter that names its lead image.
const IMAGE: &str = "image";
/// A wake this many seconds before the alarm's time is the alarm's: the clock that wakes the Kindle and the system's count whole seconds and stand up to one apart (measured: a wake in the second before).
const ALARM_SLACK: i64 = 1;
const BRIEF: &str = "Brief";
const NO_BRIEF: &str = "There is no brief of this article yet.";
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
    /// The strikes of the look that was asked for are there.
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
    /// Read the strikes of this theme at this text size in place of those that are loaded; the next happening is `FontsLoaded`.
    LoadFonts(Theme, usize),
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
    /// The word at the right of the foot was tapped.
    Pressed,
    Left,
}

/// A text's pages as they are read.
struct Pages {
    layout: Layout,
    page: usize,
    /// Where the page the reader last turned to began, which a change of the text size keeps.
    place: Position,
    painted: Painted,
    /// What is laid out: the text, and the lead picture as it is kept.
    body: String,
    lead: Option<Picture>,
}

impl Pages {
    /// Lays a text out under its head and its lead picture, open at the page that holds a position.
    fn new(
        canvas: &mut Canvas,
        head: &Head,
        body: String,
        patterns: &Patterns,
        lead: Option<Picture>,
        place: Position,
    ) -> Self {
        let layout = Layout::new(canvas, head, &body, Some(patterns), lead.as_ref());
        let page = layout.page_of(place);
        Self { place: layout.position_of(page), layout, page, painted: Painted::default(), body, lead }
    }

    /// Lays the text out anew in the canvas's look, at the place it is read at.
    fn relay(&mut self, canvas: &mut Canvas, head: &Head, patterns: &Patterns) {
        self.layout = Layout::new(canvas, head, &self.body, Some(patterns), self.lead.as_ref());
        self.page = self.layout.page_of(self.place);
    }

    fn paint(&mut self, canvas: &mut Canvas, action: &str) {
        self.painted = self.layout.paint(canvas, self.page, action);
    }

    /// Takes an input: turns the page, or tells that it pressed the foot's word or that it leaves the text, as a turn past the last page does.
    fn take(&mut self, input: Input, width: i32) -> Move {
        let [back, action] = self.painted.foot;
        let page = match input {
            Input::Gesture(Gesture::Tap(at)) if contains(&back, at) => return Move::Left,
            Input::Gesture(Gesture::Tap(at)) if contains(&action, at) => return Move::Pressed,
            Input::Gesture(Gesture::Tap(at)) if at.x < width / 3 => self.page.saturating_sub(1),
            Input::Gesture(Gesture::Tap(_)) => self.page + 1,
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
    /// The brief's page, where that lies over the article.
    brief: Option<Brief>,
}

/// A passphrase being typed.
struct Typing {
    ssid: String,
    keyboard: Keyboard,
    painted: keyboard::Painted,
}

/// A page of rows as it is shown.
struct Menu {
    page: Page,
    /// The page of its rows, where they are more than the screen takes, and those of the pages it was opened through.
    turn: usize,
    turns: Vec<usize>,
    /// Why what was last asked for failed, which the page says in place of its own note.
    cause: Option<String>,
    painted: menu::Menu,
    /// What a tap on each of its rows asks for, and what one on the word at its foot does.
    acts: Vec<Act>,
    action: Option<Act>,
    typing: Option<Typing>,
}

impl Menu {
    fn at(page: Page) -> Self {
        Self {
            page,
            turn: 0,
            turns: Vec::new(),
            cause: None,
            painted: menu::Menu::default(),
            acts: Vec::new(),
            action: None,
            typing: None,
        }
    }

    /// Goes on to a page that one of the rows opens.
    fn descend(&mut self, page: Page) {
        let mut turns = core::mem::take(&mut self.turns);
        turns.push(self.turn);
        *self = Self { turns, ..Self::at(page) };
    }

    /// Goes back to the page this one was opened from, at the rows that were shown there.
    fn ascend(&mut self, page: Page) {
        let mut turns = core::mem::take(&mut self.turns);
        let turn = turns.pop().unwrap_or(0);
        *self = Self { turn, turns, ..Self::at(page) };
    }

    /// Whether it is the page that tells how a piece of work goes.
    fn tells_of(&self, job: &Job) -> bool {
        match job {
            Job::Shelf(url) => self.page.shelf() == Some(url),
            Job::Piece(..) => self.page.shelf().is_some(),
            _ => Page::of(job).as_ref() == Some(&self.page),
        }
    }
}

enum Screen {
    Article(Box<Reading>),
    Menu(Box<Menu>),
}

impl Screen {
    fn front() -> Self {
        Self::Menu(Box::new(Menu::at(Page::Front)))
    }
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
    /// What the screen was opened over, the front page or an archive's shelf first.
    below: Vec<Screen>,
    /// The page each section of the front page is at.
    front_turns: [usize; 2],
    /// Whether the index has been whole once, upon which the front page is shown.
    is_begun: bool,
    /// When the next edition's time comes while the Kindle is awake.
    edition_at: Option<i64>,
    awaiting: Awaiting,
    /// What runs on the network, which takes one piece of work at a time.
    running: Option<Job>,
    /// The menu, where that lies over the screen.
    panel: Option<Panel>,
    /// What the settings' pages tell of: the battery as it was last read, the userstore's room, the feeds, the networks that are known, those a scan saw, and the models.
    supply: Option<Supply>,
    storage: (u64, u64),
    feeds: Feeds,
    networks: Vec<Network>,
    seen: Vec<Seen>,
    models: Vec<String>,
    /// The archive's shelf that is open, and the addresses of its pieces that did not come, each with why.
    shelf: Shelf,
    lacking: Vec<(String, String)>,
    /// The key of an article that was asked of the archive, to be opened once the index holds it.
    coming: Option<String>,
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
            screen: Screen::front(),
            below: Vec::new(),
            front_turns: [0; 2],
            is_begun: false,
            edition_at: None,
            awaiting: Awaiting::Nothing,
            running: None,
            panel: None,
            supply: None,
            storage: (0, 0),
            feeds: Feeds::default(),
            networks: Vec::new(),
            seen: Vec::new(),
            models: Vec::new(),
            shelf: Shelf::default(),
            lacking: Vec::new(),
            coming: None,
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

    /// The milliseconds from now after which the interface is to be told `Tick`: the idle time's end or the edition's time, or while it dozes the alarm or the next try to sleep.
    pub fn tick_in(&self, now: &Now) -> u64 {
        let (from, at) = match (self.dozing_from, self.alarm) {
            (Some(from), Some(alarm)) => (from, Some(alarm)),
            _ => (self.idle_from, self.edition_at),
        };
        let idle = (from + power::IDLE_SECONDS * MILLISECONDS).saturating_sub(now.up);
        at.map_or(idle, |at| idle.min((at - now.wall.seconds).max(0) as u64 * MILLISECONDS))
    }

    fn next_edition(&self, now: &Now) -> i64 {
        let (hour, minute) = power::EDITION;
        self.settings.zone().next(now.wall.seconds, hour, minute)
    }

    /// Takes what happened, paints what it changes, and returns what the shell is to do.
    pub fn feed(&mut self, happening: Happening, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        match happening {
            Happening::Started => {
                (self.idle_from, self.edition_at) = (now.up, Some(self.next_edition(now)));
                vec![Step::Light(self.settings.light), Step::Read(edition::FEEDS.into()), Step::List, Step::ReadSupply]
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
                if self.edition.kept > 0 {
                    self.front_turns[Section::Magazines as usize] = 0;
                }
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
            Happening::Loaded { path, bytes } if path.starts_with(archive::DIRECTORY) => {
                self.shelved(path, core::str::from_utf8(bytes).unwrap_or_default(), now, picture, fonts)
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
                            None => self.open(at, text, None, now, picture, fonts),
                        }
                    }
                    Awaiting::Lead(at, file) => {
                        let lead =
                            png::decode(bytes).ok().map(|(width, height, pixels)| Picture::of(width, height, pixels));
                        self.open(at, &file, lead, now, picture, fonts)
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
            Happening::Tick if self.edition_at.is_some_and(|at| at <= now.wall.seconds) => {
                // While other work runs it is tried for again an idle time later.
                let again = now.wall.seconds + power::IDLE_SECONDS as i64;
                self.edition_at = Some(if self.running.is_some() { again } else { self.next_edition(now) });
                self.due(now).into_iter().collect()
            }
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
                        if let Screen::Menu(menu) = &mut self.screen
                            && menu.tells_of(job)
                        {
                            menu.cause = outcome.err().map(String::from);
                        }
                        vec![Step::Read(edition::LAST.into()), Step::Read(edition::FEEDS.into()), Step::List]
                    }
                    Job::Brief(path) => self.briefed(path, outcome, now, picture, fonts),
                    Job::Piece(_, line) => self.brought(line, outcome, now, picture, fonts),
                    Job::Scan | Job::Join(_) | Job::Models | Job::Shelf(_) => {
                        self.settled(job, outcome, now, picture, fonts)
                    }
                }
            }
            Happening::FontsLoaded => {
                self.relay(picture, fonts);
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

    /// Changes the index and keeps the open articles at their entries; one whose entry is gone is left.
    fn reindex(&mut self, change: impl FnOnce(&mut Index)) {
        let mut screens = core::mem::take(&mut self.below);
        screens.push(core::mem::replace(&mut self.screen, Screen::front()));
        let path_of = |screen: &Screen| match screen {
            Screen::Article(reading) => Some(self.index.entries.get(reading.at)?.path.clone()),
            Screen::Menu(_) => None,
        };
        let paths: Vec<Option<String>> = screens.iter().map(path_of).collect();
        change(&mut self.index);
        for (mut screen, path) in screens.into_iter().zip(paths) {
            if let Screen::Article(reading) = &mut screen {
                let at = path.and_then(|path| self.index.entries.iter().position(|entry| entry.path == path));
                let Some(at) = at else { continue };
                reading.at = at;
            }
            self.below.push(screen);
        }
        self.screen = self.below.pop().unwrap_or_else(Screen::front);
    }

    /// The index is whole: marks the articles that have a brief and those that were picked, keeps it, and opens the article that was waited for, or shows the front page where that is the screen and it has changed, or the page of rows that tells of the library. The first time an edition that is due is fetched.
    fn indexed(&mut self, is_changed: bool, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.awaiting = Awaiting::Nothing;
        let is_first = !self.is_begun && !self.is_delivering;
        self.is_begun |= is_first;
        let mut is_picked = false;
        for entry in &mut self.index.entries {
            entry.has_brief = library::brief_path(&entry.path).is_some_and(|brief| self.briefs.contains(&brief));
            let picked = self.feeds.pickers(&entry.key);
            is_picked |= picked != entry.picked;
            entry.picked = picked;
        }
        let mut steps = vec![Step::Write(library::INDEX.into(), self.index.write())];
        let is_stale = match &mut self.screen {
            Screen::Article(_) => false,
            Screen::Menu(menu) => match menu.page {
                Page::Front => is_changed || is_picked || is_first,
                Page::Shelf(_) => {
                    menu.cause = None;
                    true
                }
                Page::Root | Page::Sources | Page::Source(_) => true,
                _ => false,
            },
        };
        let coming = self.coming.take().filter(|_| !self.is_delivering && self.dozing_from.is_none());
        let coming = coming.and_then(|key| self.index.entries.iter().position(|entry| entry.key == key));
        if core::mem::take(&mut self.is_delivering) {
            steps.extend(self.rest(now));
        } else if let Some(at) = coming {
            steps.extend(self.ask_article(at));
        } else if is_stale && self.dozing_from.is_none() {
            self.paint(now, picture, fonts);
            steps.push(self.full(picture));
        }
        if is_first {
            steps.extend(self.due(now));
        }
        steps
    }

    /// Asks for the file of the article at a place in the index, to be opened.
    fn ask_article(&mut self, at: usize) -> Option<Step> {
        let path = self.index.entries.get(at)?.path.clone();
        self.awaiting = Awaiting::Article(at);
        Some(Step::Read(path))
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
            Screen::Article(reading) => match &mut reading.brief {
                None => reading.pages.paint(&mut canvas, BRIEF),
                Some(Brief::Shown(pages)) => pages.paint(&mut canvas, ""),
                Some(Brief::Missing { cause, is_writing, painted }) => {
                    let title = self.index.entries.get(reading.at).map_or("", |entry| entry.title.as_str());
                    let sends = format!(
                        "Writing one sends its text to OpenAI, to {} at effort {}, over Wi-Fi.",
                        self.settings.model, self.settings.effort
                    );
                    let (first, action) = match (*is_writing, cause.as_deref()) {
                        (true, _) => (WRITING, ""),
                        (false, Some(cause)) => (cause, "Try again"),
                        (false, None) => (NO_BRIEF, "Write brief"),
                    };
                    let said = [first, sends.as_str()];
                    let said = &said[..1 + usize::from(!*is_writing)];
                    *painted = brief::paint(&mut canvas, BRIEF, title, said, action);
                }
            },
            Screen::Menu(menu) => match &mut menu.typing {
                Some(typing) => {
                    let asked = format!("Passphrase of {}", typing.ssid);
                    typing.painted = typing.keyboard.paint(&mut canvas, &menu.page.title(), &asked, "join");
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
                        shelf: &self.shelf,
                        lacking: &self.lacking,
                        supply: self.supply,
                        storage: self.storage,
                        running: self.running.as_ref(),
                        now: now.wall.seconds,
                    };
                    let said = menu.cause.clone().unwrap_or_else(|| menu.page.note(&facts));
                    let (rows, acts): (Vec<Row>, Vec<Act>) = menu.page.rows(&facts).into_iter().unzip();
                    let (word, action) = menu.page.action(facts.running).unzip();
                    let section = self.settings.section;
                    let is_front = menu.page == Page::Front;
                    // The menu bar over a window has the paper's name already.
                    let title = match is_front && self.look.chrome == Chrome::Windows {
                        true => section.title().into(),
                        false => menu.page.title(),
                    };
                    let date = if is_front { self.settings.zone().date(now.wall.seconds) } else { String::new() };
                    let foot = match is_front {
                        true => Foot::Sections(Section::ALL.map(Section::title), section as usize),
                        false => Foot::Back { turn: "", action: word.unwrap_or_default() },
                    };
                    let frame = Frame { title: &title, note: &date, foot, progress: None };
                    let turn = turn_of(menu, &mut self.front_turns, section);
                    let painted = menu::paint(&mut canvas, &frame, &said, &rows, *turn);
                    *turn = (*turn).min(painted.pages - 1);
                    (menu.painted, menu.acts, menu.action) = (painted, acts, action);
                }
            },
        }
        if let Some(panel) = &mut self.panel {
            let (zone, at) = (self.settings.zone(), now.wall.seconds);
            let network = match &self.running {
                None => "Wi-Fi is off",
                Some(Job::Fetch) => "Wi-Fi is on: fetching new articles",
                Some(Job::Brief(_)) => "Wi-Fi is on: writing a brief",
                Some(Job::Scan) => "Wi-Fi is on: looking for networks",
                Some(Job::Join(_)) => "Wi-Fi is on: joining a network",
                Some(Job::Models) => "Wi-Fi is on: asking for the models",
                Some(Job::Shelf(_)) => "Wi-Fi is on: asking the archive",
                Some(Job::Piece(..)) => "Wi-Fi is on: fetching an article",
            };
            let state = [zone.time(at), zone.date(at), format!("Battery {}", battery(self.supply)), network.into()];
            *panel = panel::paint(&mut canvas, self.settings.light, self.settings.size, &state);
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
            false => Step::Show(Refresh { area: picture.area(), waveform: TURN, is_full: false }),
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
        let is_menu_asked = match input {
            Input::Gesture(Gesture::Tap(at)) => at.y < self.top(),
            Input::Gesture(Gesture::Swipe { from, .. }) => from.y < TARGET && is_way(input, Way::Down),
            Input::Key(_) => false,
        };
        steps.extend(match (&self.screen, self.panel) {
            (_, Some(panel)) => self.on_panel(panel, input, now, picture, fonts),
            _ if is_menu_asked => {
                self.panel = Some(Panel::default());
                self.paint(now, picture, fonts);
                self.panel.map(over).into_iter().collect()
            }
            (Screen::Article(_), _) => self.on_article(input, now, picture, fonts),
            (Screen::Menu(_), _) => self.on_menu(input, now, picture, fonts),
        });
        steps.push(Step::ReadSupply);
        steps
    }

    /// Where the top band of what is shown ends.
    fn top(&self) -> i32 {
        match &self.screen {
            Screen::Article(reading) => match &reading.brief {
                None => reading.pages.painted.top,
                Some(Brief::Shown(pages)) => pages.painted.top,
                Some(Brief::Missing { painted, .. }) => painted.top,
            },
            Screen::Menu(menu) => menu.typing.as_ref().map_or(menu.painted.top, |typing| typing.painted.top),
        }
    }

    /// Sets the light or the text size by the band a finger came down on, or opens the settings; a swipe up or a tap below the menu closes it.
    fn on_panel(&mut self, panel: Panel, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let (from, to) = match input {
            Input::Gesture(Gesture::Tap(at)) => (at, at),
            Input::Gesture(Gesture::Swipe { from, to }) => (from, to),
            Input::Key(_) => return Vec::new(),
        };
        if is_way(input, Way::Up) || from.y >= panel.area.bottom() {
            self.panel = None;
            self.paint(now, picture, fonts);
            return vec![over(panel)];
        }
        if contains(&panel.settings, from) && contains(&panel.settings, to) {
            return self.open_settings();
        }
        let is_on = |band: &Rect| (band.top..band.bottom()).contains(&from.y);
        if is_on(&panel.size) {
            let size = panel::size_at(to.x - panel.size.left, panel.size.width);
            if size == self.settings.size {
                return Vec::new();
            }
            self.settings.size = size;
            return self.restyle();
        }
        if !is_on(&panel.light) {
            return Vec::new();
        }
        self.settings.light = power::light_at(to.x - panel.light.left, panel.light.width);
        panel::paint_light(&mut Canvas { picture, fonts, look: &self.look }, &panel.light, self.settings.light);
        vec![
            Step::Light(self.settings.light),
            Step::Show(Refresh { area: panel.light, waveform: Waveform::Du, is_full: false }),
            Step::Write(session::SETTINGS.into(), self.settings.write()),
        ]
    }

    /// Opens the settings over what is shown; they are painted once the room on the userstore, the last of what they tell of, has come.
    fn open_settings(&mut self) -> Vec<Step> {
        self.panel = None;
        let mut steps = self.kept();
        let shown = core::mem::replace(&mut self.screen, Screen::Menu(Box::new(Menu::at(Page::Root))));
        if !matches!(&shown, Screen::Menu(menu) if menu.page.is_setting()) {
            self.below.push(shown);
        }
        steps.extend([Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage]);
        steps
    }

    fn on_menu(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &mut self.screen else { return Vec::new() };
        if let Some(typing) = &mut menu.typing {
            let Input::Gesture(Gesture::Tap(at)) = input else { return Vec::new() };
            let keys = &typing.painted.keys;
            let Some(key) = keys.iter().find(|(area, _)| contains(area, at)).map(|(_, key)| *key) else {
                if !contains(&typing.painted.back, at) {
                    return Vec::new();
                }
                menu.typing = None;
                self.paint(now, picture, fonts);
                return vec![self.full(picture)];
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
            return vec![Step::Show(Refresh { area, waveform: TURN, is_full: false })];
        }
        if let Input::Gesture(Gesture::Tap(at)) = input {
            let [left, right] = menu.painted.foot;
            let is_front = menu.page == Page::Front;
            let row = menu.painted.rows.iter().find(|(area, _)| contains(area, at)).map(|(_, row)| *row);
            let act = match (contains(&left, at), contains(&right, at)) {
                (true, _) if is_front => Some(Act::Section(Section::Magazines)),
                (true, _) => return self.back(now, picture, fonts),
                (_, true) if is_front => Some(Act::Section(Section::Archives)),
                (_, true) => menu.action.clone(),
                _ => row.and_then(|row| menu.acts.get(row).cloned()),
            };
            return self.act(act.unwrap_or(Act::Nothing), now, picture, fonts);
        }
        let pages = menu.painted.pages;
        let turn = turn_of(menu, &mut self.front_turns, self.settings.section);
        match turned(input, *turn).filter(|page| *page < pages && page != turn) {
            Some(page) => *turn = page,
            None => return Vec::new(),
        }
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
    }

    /// Goes back from a page of rows: to the one before it, or from the first to what it was opened over.
    fn back(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &mut self.screen else { return Vec::new() };
        match menu.page.parent() {
            Some(page) => {
                menu.ascend(page);
                self.come(now, picture, fonts)
            }
            None => self.uncover(now, picture, fonts),
        }
    }

    /// Shows what the screen was opened over.
    fn uncover(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.screen = self.below.pop().unwrap_or_else(Screen::front);
        self.paint(now, picture, fonts);
        vec![self.full(picture)]
    }

    /// Shows the page of rows that was gone to; a shelf of an archive once its file has come, where that is not known without.
    fn come(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &self.screen else { return Vec::new() };
        if let Some(url) = menu.page.shelf() {
            match Shelf::known(url) {
                Some(shelf) => self.shelf = shelf,
                None => return vec![Step::Read(archive::path(url))],
            }
        }
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
    }

    /// The file of a shelf has come: shows it where its page is open, and asks the archive for one that was never kept or is another by now.
    fn shelved(&mut self, path: &str, file: &str, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &self.screen else { return Vec::new() };
        let Some(url) = menu.page.shelf().filter(|url| archive::path(url) == path).map(String::from) else {
            return Vec::new();
        };
        self.shelf = Shelf::parse(file);
        let is_empty = self.shelf.lines.is_empty();
        let is_wanted = is_empty || archive::is_live(&url);
        let job = Job::Shelf(url);
        let is_asked = is_wanted && self.running.as_ref() != Some(&job);
        let started = if is_asked { self.run(job) } else { None };
        if let Screen::Menu(menu) = &mut self.screen
            && is_asked
            && is_empty
            && started.is_none()
        {
            menu.cause = Some(BUSY.into());
        }
        self.paint(now, picture, fonts);
        [self.turn(picture)].into_iter().chain(started).collect()
    }

    /// Does what a row asks for, and shows the page that comes of it.
    fn act(&mut self, act: Act, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &mut self.screen else { return Vec::new() };
        let before = self.settings.clone();
        let mut steps = Vec::new();
        let mut started = None;
        match act {
            Act::Nothing => return steps,
            Act::Open(page) => {
                menu.descend(page);
                return self.come(now, picture, fonts);
            }
            Act::Read(at) => return self.ask_article(at).into_iter().collect(),
            // A tap on the section that is open leads to its first page.
            Act::Section(section) if section == self.settings.section => self.front_turns[section as usize] = 0,
            Act::Section(section) => self.settings.section = section,
            Act::Theme(theme) => {
                self.settings.theme = theme;
                return self.restyle();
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
                if let Some(page) = Page::of(&job) {
                    **menu = Menu::at(page);
                }
                menu.cause = self.running.is_some().then(|| BUSY.into());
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

    /// Work a page of rows asked for is over: the page shows what it brought, or why it failed, where it is still open.
    fn settled(
        &mut self,
        job: &Job,
        outcome: Result<&str, &str>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let tells = |screen: &Screen| matches!(screen, Screen::Menu(menu) if menu.tells_of(job));
        let is_open = tells(&self.screen);
        // A shelf may lie under an article or the settings.
        let is_kept = is_open || self.below.iter().any(tells);
        let mut steps = Vec::new();
        let mut page = None;
        match (job, outcome) {
            (Job::Scan, Ok(results)) => (self.seen, page) = (wpa::seen(results), Some(Page::Seen)),
            (Job::Join(network), Ok(_)) => {
                self.networks = wpa::with(core::mem::take(&mut self.networks), network.clone());
                steps.push(Step::Write(wpa::SECRETS.into(), wpa::secrets(&self.networks)));
            }
            (Job::Models, Ok(ids)) => {
                (self.models, page) = (ids.lines().map(String::from).collect(), Some(Page::Model));
            }
            (Job::Shelf(_), Ok(file)) if is_kept => self.shelf = Shelf::parse(file),
            _ => {}
        }
        if let Screen::Menu(menu) = &mut self.screen
            && is_open
        {
            let (page, turns) = (page.unwrap_or_else(|| menu.page.clone()), core::mem::take(&mut menu.turns));
            **menu = Menu { cause: outcome.err().map(String::from), turns, ..Menu::at(page) };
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

    /// The request for a piece of the archive is over: its article is taken into the index and opened where its shelf is still open, or its line says why it did not come.
    fn brought(
        &mut self,
        line: &Line,
        outcome: Result<&str, &str>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        self.lacking.retain(|(url, _)| *url != line.url);
        let is_open = matches!(&self.screen, Screen::Menu(menu) if menu.page.shelf().is_some())
            && self.shelf.lines.iter().any(|other| other.url == line.url);
        match outcome {
            Ok(key) => {
                self.coming = is_open.then(|| key.into());
                vec![Step::Read(edition::FEEDS.into()), Step::List]
            }
            Err(why) => {
                self.lacking.push((line.url.clone(), why.into()));
                if core::mem::take(&mut self.is_delivering) {
                    return self.rest(now);
                }
                if !is_open || self.dozing_from.is_some() {
                    return Vec::new();
                }
                self.paint(now, picture, fonts);
                vec![self.turn(picture)]
            }
        }
    }

    /// Lays out the article whose file has come, under its lead picture where one came, and shows it where the reader left it.
    fn open(
        &mut self,
        at: usize,
        file: &str,
        lead: Option<Picture>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let Some(entry) = self.index.entries.get_mut(at) else { return Vec::new() };
        entry.opened = now.wall.seconds;
        let body = library::split(file).map_or("", |(_, body)| body).into();
        let place = match entry.progress {
            Progress::Begun(position, _) => position,
            Progress::Unread | Progress::Read => Position::default(),
        };
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let pages = Pages::new(&mut canvas, &head(entry), body, &self.patterns, lead, place);
        let article = Screen::Article(Box::new(Reading { at, pages, brief: None }));
        self.below.push(core::mem::replace(&mut self.screen, article));
        self.arrived();
        self.paint(now, picture, fonts);
        vec![self.full(picture)]
    }

    /// Notes how far the article is read: begun at its page, or read once its last page has shown.
    fn arrived(&mut self) {
        let Screen::Article(reading) = &self.screen else { return };
        let (pages, entry) = (&reading.pages, &mut self.index.entries[reading.at]);
        if pages.page + 1 >= pages.layout.pages() {
            entry.progress = Progress::Read;
        } else if entry.progress != Progress::Read {
            entry.progress = Progress::Begun(pages.layout.position_of(pages.page), pages.layout.far(pages.page));
        }
    }

    /// The step that keeps the index where an article is open, whose progress it holds.
    fn kept(&self) -> Vec<Step> {
        match self.screen {
            Screen::Article(_) => vec![Step::Write(library::INDEX.into(), self.index.write())],
            Screen::Menu(_) => Vec::new(),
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
            (false, Move::Left) => {
                let mut steps = self.kept();
                steps.extend(self.uncover(now, picture, fonts));
                steps
            }
            (false, Move::Pressed) => self.open_brief(now, picture, fonts),
            (true, Move::Pressed) => self.ask_brief(now, picture, fonts),
            (true, Move::Left) => {
                if let Some(reading) = reading_of(&mut self.screen) {
                    reading.brief = None;
                }
                self.paint(now, picture, fonts);
                vec![self.full(picture)]
            }
        }
    }

    /// Takes the look of the theme and the text size that were chosen, and asks for its strikes, which the screen is shown anew with.
    fn restyle(&mut self) -> Vec<Step> {
        let (theme, size) = (self.settings.theme, self.settings.size);
        self.look = themes::look(theme, size);
        vec![Step::Write(session::SETTINGS.into(), self.settings.write()), Step::LoadFonts(theme, size)]
    }

    /// Lays the open articles and their briefs out anew in the look.
    fn relay(&mut self, picture: &mut Picture, fonts: &Fonts) {
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        for reading in self.below.iter_mut().chain([&mut self.screen]).filter_map(reading_of) {
            let Some(entry) = self.index.entries.get(reading.at) else { continue };
            reading.pages.relay(&mut canvas, &head(entry), &self.patterns);
            if let Some(Brief::Shown(pages)) = &mut reading.brief {
                pages.relay(&mut canvas, &brief_head(entry), &self.patterns);
            }
        }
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
        let place = Position::default();
        let pages = Pages::new(&mut canvas, &brief_head(entry), text.into(), &self.patterns, None, place);
        let is_new = reading.brief.is_none();
        reading.brief = Some(Brief::Shown(Box::new(pages)));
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
        let is_waiting = |reading: &Reading| {
            let is_its = self.index.entries.get(reading.at).is_some_and(|entry| entry.path == path);
            is_its && matches!(reading.brief, Some(Brief::Missing { is_writing: true, .. }))
        };
        let is_seen = !is_resting && reading_of(&mut self.screen).is_some_and(|reading| is_waiting(reading));
        match outcome {
            Ok(_) if is_seen => {
                self.awaiting = Awaiting::Brief;
                steps.extend(kept.map(Step::Read));
            }
            Err(cause) if is_seen => steps.extend(self.offer(Some(cause.into()), false, now, picture, fonts)),
            // Under the sleep screen and the settings nothing is painted: what comes after them is the article, or why its brief is not there.
            outcome => {
                let mut readings = self.below.iter_mut().chain([&mut self.screen]).filter_map(reading_of);
                if let Some(reading) = readings.find(|reading| is_waiting(reading)) {
                    let missing = |cause: &str| Brief::Missing {
                        cause: Some(cause.into()),
                        is_writing: false,
                        painted: Offer::default(),
                    };
                    reading.brief = outcome.err().map(missing);
                }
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
        (self.idle_from, self.edition_at) = (now.up, Some(self.next_edition(now)));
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
        (self.panel, self.edition_at) = (None, None);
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
        let alarm = self.next_edition(now);
        self.alarm = Some(alarm);
        vec![Step::Log(format!("sleep, alarm {alarm}")), Step::Alarm(alarm), Step::Suspend]
    }
}

/// What stands over an article: where it appeared, then its title; and the facts every list tells of it.
fn head(entry: &Entry) -> Head<'_> {
    let facts = vec![
        listing::byline(&entry.author),
        entry.published.clone(),
        listing::length(entry.words),
        listing::pickers(entry, Source::title),
    ];
    Head { bands: [entry.place(), &entry.title], title: &entry.title, facts }
}

/// What stands over an article's brief: that it is one, and the same facts with where the article appeared.
fn brief_head(entry: &Entry) -> Head<'_> {
    let mut head = head(entry);
    head.facts.insert(1, entry.place().into());
    Head { bands: [BRIEF; 2], ..head }
}

fn reading_of(screen: &mut Screen) -> Option<&mut Reading> {
    if let Screen::Article(reading) = screen { Some(reading) } else { None }
}

/// The page of its rows that a menu shows, which the front page has for each of its sections.
fn turn_of<'a>(menu: &'a mut Menu, front: &'a mut [usize; 2], section: Section) -> &'a mut usize {
    if menu.page == Page::Front { &mut front[section as usize] } else { &mut menu.turn }
}

/// What an input makes of the page of a brief that is not there.
fn offered(page: &Offer, input: Input) -> Move {
    let [back, action] = page.foot;
    match input {
        Input::Gesture(Gesture::Tap(at)) if contains(&back, at) => Move::Left,
        Input::Gesture(Gesture::Tap(at)) if contains(&action, at) => Move::Pressed,
        _ => Move::Nothing,
    }
}

/// The step that shows the menu's part of the screen anew, where the menu comes or goes.
fn over(panel: Panel) -> Step {
    Step::Show(Refresh { area: panel.area, waveform: Waveform::Gc16, is_full: true })
}

fn contains(area: &Rect, at: Point) -> bool {
    (area.left..area.right()).contains(&at.x) && (area.top..area.bottom()).contains(&at.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::SIZE_NAMES;
    use crate::gfx::WHITE;

    const BATTERY: &str = "POWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_CAPACITY=99\n";
    /// 2026-12-15 16:41:01 UTC.
    const EVENING: i64 = 1_797_352_861;
    /// 06:30 UTC of the day after.
    const MORNING: i64 = 1_797_402_600;
    const PATH: &str = "library/aeon/2026-12-14-a.md";
    const LEAD: &str = "library/aeon/2026-12-14-a.lead.png";
    const KEPT_BRIEF: &str = "library/aeon/2026-12-14-a.brief.md";
    const SHELF: &str = "state/archive/tetw-org-menu";
    const FETCH: Step = Step::Work(Job::Fetch);
    const FETCHED: Happening = Happening::Worked { job: &Job::Fetch, outcome: Ok("") };
    /// Places on the panel: the top band, the front page's first article under the name of its group, and the two ends of the foot.
    const TOP: (i32, i32) = (500, 40);
    const FIRST: (i32, i32) = (500, 260);
    const LEFT: (i32, i32) = (60, 1400);
    const RIGHT: (i32, i32) = (1000, 1400);

    struct Bench {
        view: View,
        picture: Picture,
        fonts: Fonts,
    }

    impl Bench {
        /// An interface with this index, whose last edition came at a moment.
        fn on(index: &str, fetched: i64) -> Self {
            let edition = Edition { fetched, ..Edition::default() }.write();
            let setup = Setup { settings: "", index, edition: &edition, patterns: "", exceptions: "" };
            Self { view: View::new(&setup, 1072), picture: Picture::new(1072, 1448, WHITE), fonts: Fonts::default() }
        }

        fn new() -> Self {
            Self::on("", EVENING)
        }

        /// The front page over a library of so many articles.
        fn with_library(count: usize) -> Self {
            let entry = |number: usize| Entry {
                path: format!("library/aeon/2026-12-14-{number}.md"),
                source: "aeon".into(),
                key: format!("aeon.co/{number}"),
                ..Entry::default()
            };
            let index = Index { entries: (0..count).map(entry).collect() };
            let files: Vec<String> = index.entries.iter().map(|entry| entry.path.clone()).collect();
            let mut bench = Self::on(&index.write(), EVENING);
            bench.feed(Happening::Listed(&files), EVENING, 0);
            bench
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
            bench.tap(FIRST);
            bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
            bench
        }

        /// The same, the page that offers its brief opened from the foot.
        fn offered() -> Self {
            let mut bench = Self::reading();
            let steps = bench.tap(RIGHT);
            assert_eq!(steps[1], whole(&bench.picture, Waveform::Gc16, true), "the brief's page is a new screen");
            bench
        }

        fn tap(&mut self, (x, y): (i32, i32)) -> Vec<Step> {
            self.feed(Happening::Request(Input::Gesture(Gesture::Tap(Point { x, y }))), EVENING, 0)
        }

        /// Taps the middle of an area.
        fn press(&mut self, area: &Rect) -> Vec<Step> {
            self.tap((area.left + area.width / 2, area.top + area.height / 2))
        }

        fn key(&mut self, key: Key) -> Vec<Step> {
            self.feed(Happening::Request(Input::Key(key)), EVENING, 0)
        }

        /// The menu, opened over what is shown.
        fn menu(&mut self) -> Panel {
            self.tap(TOP);
            self.view.panel.expect("the menu is open")
        }

        fn swipe(&mut self, from: (i32, i32), to: (i32, i32)) -> Vec<Step> {
            let gesture = Gesture::between(Point { x: from.0, y: from.1 }, Point { x: to.0, y: to.1 });
            self.feed(Happening::Request(Input::Gesture(gesture)), EVENING, 0)
        }

        fn worked(&mut self, job: Job, outcome: Result<&str, &str>, seconds: i64) -> Vec<Step> {
            self.feed(Happening::Worked { job: &job, outcome }, seconds, 0)
        }

        /// Opens the settings from the menu, on a Kindle that knows one network.
        fn open_settings(&mut self) {
            let menu = self.menu();
            let asked = self.press(&menu.settings);
            let reads = [Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage];
            let asked: Vec<Step> = asked.into_iter().filter(|step| reads.contains(step)).collect();
            assert_eq!(asked, reads, "what the settings tell of is asked for");
            self.feed(Happening::Loaded { path: wpa::SECRETS, bytes: b"Home\tcorrect horse\n" }, EVENING, 0);
            let shown = self.feed(Happening::Storage { free: 1, total: 2 }, EVENING, 0);
            assert_eq!(shown, [whole(&self.picture, Waveform::Gc16, true)], "and they are shown once it has come");
            assert!(self.view.panel.is_none() && self.page() == Some(&Page::Root));
        }

        fn in_settings() -> Self {
            let mut bench = Self::new();
            bench.feed(Happening::Listed(&[]), EVENING, 0);
            bench.open_settings();
            bench
        }

        /// Taps the row of the open page that asks for this.
        fn choose(&mut self, act: &Act) -> Vec<Step> {
            let Screen::Menu(menu) = &self.view.screen else { panic!("a page of rows is open") };
            let place = menu.acts.iter().position(|row| row == act).expect("a row that asks for it");
            let (area, _) = *menu.painted.rows.iter().find(|(_, row)| *row == place).expect("the row is shown");
            self.press(&area)
        }

        fn page(&self) -> Option<&Page> {
            if let Screen::Menu(menu) = &self.view.screen { Some(&menu.page) } else { None }
        }

        fn loaded(&mut self, path: &str, text: &str) -> Vec<Step> {
            self.feed(Happening::Loaded { path, bytes: text.as_bytes() }, EVENING, 0)
        }

        /// An interface whose archive is open at its first shelf, which holds these lines, on a library of one article.
        fn at_archive(lines: &str) -> (Self, String) {
            let (mut bench, file) = Self::with_article("url: https://aeon.co/essays/a\n");
            bench.tap(RIGHT);
            let asked = bench.choose(&Act::Open(typewriter()));
            assert_eq!(asked[1], Step::Read(SHELF.into()), "the shelf as it is kept");
            bench.loaded(SHELF, lines);
            (bench, file)
        }
    }

    fn typewriter() -> Page {
        Page::archive(Source::Typewriter)
    }

    /// The file of a shelf with these lines, each a title, an author, an address, and whether it is a shelf.
    fn shelf(lines: &[(&str, &str, &str, bool)]) -> String {
        let line = |(title, author, url, is_shelf): &(&str, &str, &str, bool)| Line {
            title: (*title).into(),
            author: (*author).into(),
            url: (*url).into(),
            is_shelf: *is_shelf,
            ..Line::default()
        };
        Shelf { lines: lines.iter().map(line).collect() }.write()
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
            [Step::Light(power::BOOT_LIGHT), Step::Read(edition::FEEDS.into()), Step::List, Step::ReadSupply],
            "the light is set as it was kept, and the library is asked for"
        );
        let steps = bench.feed(Happening::Listed(&[]), EVENING, 0);
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(
            steps,
            [Step::Write(library::INDEX.into(), String::new()), shown],
            "an empty library shows an empty front page"
        );
        let mut late = Bench::on("", EVENING - 86_400);
        late.feed(Happening::Started, EVENING, 0);
        let begun = late.feed(Happening::Listed(&[]), EVENING, 0);
        assert_eq!(begun.last(), Some(&FETCH), "an edition that is due is fetched once the index knows what is kept");
        late.worked(Job::Fetch, Ok(""), EVENING);
        let again = late.feed(Happening::Listed(&[]), EVENING, 0);
        assert!(!again.contains(&FETCH), "one that reached no network is not tried on and on");
    }

    #[test]
    fn sections_are_switched_at_the_foot_and_keep_their_pages() {
        let mut bench = Bench::with_library(60);
        (0..2).for_each(|_| drop(bench.key(Key::Next)));
        let switched = bench.tap(RIGHT);
        assert!(
            matches!(&switched[1], Step::Write(path, file) if path == session::SETTINGS && file.contains("section Aggregators & Archives\n"))
        );
        assert_eq!(switched[2], whole(&bench.picture, Waveform::Reagl, false), "without a flash");
        let state = |bench: &Bench| (bench.view.settings.section, bench.view.front_turns);
        assert_eq!(state(&bench), (Section::Archives, [2, 0]));
        bench.tap(LEFT);
        assert_eq!(state(&bench), (Section::Magazines, [2, 0]), "back on the page that was left");
        bench.tap(LEFT);
        assert_eq!(state(&bench), (Section::Magazines, [0, 0]), "the open one's name leads to its first page");
        bench.key(Key::Next);
        let edition = |kept| Edition { fetched: EVENING, kept, ..Edition::default() }.write();
        bench.loaded(edition::LAST, &edition(0));
        assert_eq!(bench.view.front_turns, [1, 0], "a fetch without anything new moves nothing");
        bench.loaded(edition::LAST, &edition(3));
        assert_eq!(bench.view.front_turns, [0, 0], "new articles are shown first");
    }

    #[test]
    fn back_leads_to_what_the_settings_were_opened_over() {
        let mut bench = Bench::reading();
        bench.tap((900, 700));
        bench.open_settings();
        bench.choose(&Act::Open(Page::Theme));
        bench.choose(&Act::Theme(Theme::Newspaper));
        bench.feed(Happening::FontsLoaded, EVENING, 0);
        let menu = bench.menu();
        bench.press(&menu.settings);
        bench.feed(Happening::Storage { free: 1, total: 2 }, EVENING, 0);
        assert_eq!(bench.page(), Some(&Page::Root), "from within the settings the menu leads to their first page");
        bench.tap(LEFT);
        let reading = reading_of(&mut bench.view.screen).expect("the article");
        assert!(reading.pages.page > 0, "where it was read");
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&Page::Front));
        assert!(bench.view.below.is_empty(), "under the front page is nothing");
    }

    #[test]
    fn archive_is_browsed_and_read() {
        let lines = shelf(&[
            ("Kept", "A. Writer", "https://aeon.co/essays/a", false),
            ("New", "B. Writer", "https://example.org/new", false),
            ("Clocks", "", "https://tetw.org/Clocks", true),
        ]);
        let lines = lines.as_str();
        let (mut bench, file) = Bench::at_archive(lines);
        assert_eq!(bench.choose(&Act::Read(0))[1], Step::Read(PATH.into()), "a kept article is opened at once");
        bench.loaded(PATH, &file);
        assert!(matches!(bench.view.screen, Screen::Article(_)));
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&typewriter()), "and left for the shelf it was opened from");

        let shelf = Shelf::parse(lines);
        let piece = Job::Piece(Source::Typewriter, shelf.lines[1].clone());
        let asked = bench.choose(&Act::Run(piece.clone()));
        assert_eq!(asked[2], Step::Work(piece.clone()), "another is fetched");
        bench.worked(piece.clone(), Err("example.org refused with 403."), EVENING);
        assert_eq!(bench.page(), Some(&typewriter()), "one that does not come leaves the shelf as it is");
        bench.choose(&Act::Run(piece.clone()));
        let steps = bench.worked(piece, Ok("example.org/new"), EVENING);
        assert_eq!(steps, [Step::Read(edition::FEEDS.into()), Step::List]);
        let new = "library/tetw/2026-12-15-new.md";
        bench.feed(Happening::Listed(&[new.into(), PATH.into()]), EVENING, 0);
        let file = "---\ntitle: New\nsource: tetw\npublished: 1996-12-01\nurl: https://example.org/new\n---\n\nText.\n";
        let steps = bench.loaded(new, file);
        assert_eq!(steps.last(), Some(&Step::Read(new.into())), "one that comes is opened");

        let (mut bench, _) = Bench::at_archive("");
        let menu = Job::Shelf("https://tetw.org/menu".into());
        assert_eq!(bench.view.running, Some(menu.clone()), "a shelf that was never kept is asked of the archive");
        bench.worked(menu, Ok(lines), EVENING);
        let further = [("The Electric Typewriter", "https://tetw.org/menu"), ("Clocks", "https://tetw.org/Clocks")];
        let further = Page::Shelf(further.map(|(title, url)| (title.into(), url.into())).into());
        let steps = bench.choose(&Act::Open(further));
        assert_eq!(steps[1], Step::Read("state/archive/tetw-org-clocks".into()));
        bench.loaded("state/archive/tetw-org-clocks", lines);
        assert_eq!(bench.tap(LEFT)[1], Step::Read(SHELF.into()), "a step back is the shelf before");
        bench.loaded(SHELF, lines);
        bench.tap(LEFT);
        assert_eq!((bench.page(), bench.view.settings.section), (Some(&Page::Front), Section::Archives));
    }

    #[test]
    fn shelf_is_left_and_come_back_to_at_its_page() {
        let urls: Vec<String> = (0..150).map(|number| format!("https://tetw.org/{number}")).collect();
        let lines = shelf(&urls.iter().map(|url| ("Piece", "", url.as_str(), true)).collect::<Vec<_>>());
        let (mut bench, _) = Bench::at_archive(&lines);
        (0..2).for_each(|_| drop(bench.key(Key::Next)));
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the shelf is open") };
        let (turn, first) = (menu.turn, menu.acts[menu.painted.rows[0].1].clone());
        assert_eq!(turn, 2);
        let asked = bench.choose(&first);
        let Step::Read(further) = &asked[1] else { panic!("the further shelf's file: {asked:?}") };
        bench.loaded(further, &lines);
        assert_ne!(bench.page(), Some(&typewriter()));
        bench.tap(LEFT);
        bench.loaded(SHELF, &lines);
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the shelf is open again") };
        assert_eq!((menu.page == typewriter(), menu.turn), (true, 2), "at the rows it was left at");
    }

    #[test]
    fn live_list_is_asked_for_each_time() {
        let (mut bench, _) = Bench::with_article("");
        bench.tap(RIGHT);
        let path = "state/archive/news-ycombinator-com-news";
        let asked = bench.choose(&Act::Open(Page::archive(Source::HackerNews)));
        assert_eq!(asked[1], Step::Read(path.into()), "Hacker News opens at its stories");
        let lines = shelf(&[("A Story", "", "https://example.org/a", false)]);
        let job = Job::Shelf("https://news.ycombinator.com/news".into());
        let steps = bench.loaded(path, &lines);
        assert!(matches!(steps.as_slice(), [Step::Show(_), Step::Work(asked)] if *asked == job), "{steps:?}");
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the list is open") };
        assert_eq!(menu.painted.rows.len(), 1, "what was kept of it is shown until the new one comes");
        bench.worked(job, Err("Hacker News did not answer."), EVENING);
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the list is open") };
        assert_eq!((menu.painted.rows.len(), menu.cause.is_some()), (1, true), "and stays where none does, with why");
        let lists = bench.tap(RIGHT);
        assert!(matches!(lists[1], Step::Show(_)), "its other lists are known without asking: {lists:?}");
        assert_eq!(bench.page().and_then(Page::shelf), Some("https://news.ycombinator.com/"));
    }

    #[test]
    fn article_opens_turns_and_is_left() {
        let (mut bench, file) = Bench::with_article("");
        assert_eq!(
            bench.tap(FIRST),
            [Step::Log("tap 500 260".into()), Step::Read(PATH.into()), Step::ReadSupply],
            "a tap on its line asks for the article"
        );
        let opened = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)], "it opens as a new screen");
        let turned = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(bench.tap((900, 700))[1], turned, "a tap on the right turns the page without a flash");
        assert_eq!(bench.key(Key::Previous)[1], turned, "the page key turns back");
        assert_eq!(bench.key(Key::Previous).len(), 2, "before the first page is nothing");
        assert_eq!(bench.tap((536, 1400))[1], turned, "between the foot's words the page turns");
        assert_eq!(bench.swipe((500, 1200), (500, 300)).len(), 2, "a swipe up is nothing");
        let left = bench.tap(LEFT);
        let Step::Write(path, index) = &left[1] else { panic!("the index is kept: {left:?}") };
        let entry = &Index::parse(index).entries[0];
        assert_eq!((path.as_str(), entry.opened), (library::INDEX, EVENING), "with when it was opened");
        assert!(
            matches!(entry.progress, Progress::Begun(position, far) if position.block > 0 && far > 0),
            "and where the reader was, on the second page: {:?}",
            entry.progress
        );
        assert_eq!(left[2], whole(&bench.picture, Waveform::Gc16, true), "and the front page is shown");
        assert_eq!(bench.view.index.begun(Section::Magazines), Some(0), "which offers to go on with it");
    }

    #[test]
    fn lead_picture_heads_the_first_page() {
        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.tap(FIRST);
        let asked = bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        assert_eq!(asked, [Step::Read(LEAD.into())], "an article that names an image is opened with its picture");
        let lead = png::encode(4, 2, &[0; 8]);
        let opened = bench.feed(Happening::Loaded { path: LEAD, bytes: &lead }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)]);
        let black = bench.picture.pixels().iter().filter(|pixel| **pixel == 0).count();
        assert!(black > 400 * 200, "the picture fills the column's width: {black} black pixels");
        bench.tap((900, 700));
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(bench.key(Key::Previous)[1], shown, "a turn to the picture's page drives it whole");

        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.tap(FIRST);
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        let opened = bench.feed(Happening::Loaded { path: LEAD, bytes: &[] }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)], "without its picture's file it opens bare");
    }

    #[test]
    fn sixth_turn_is_a_full_refresh() {
        let mut bench = Bench::reading();
        let shows: Vec<Step> = (0..6).map(|_| bench.tap((900, 700)).remove(1)).collect();
        let partial = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(
            shows[..5],
            [partial.clone(), partial.clone(), partial.clone(), partial.clone(), partial],
            "five turns leave their traces"
        );
        assert_eq!(shows[5], whole(&bench.picture, Waveform::Gc16, true), "the sixth clears them");
    }

    #[test]
    fn menu_sets_the_size_and_the_reader_keeps_the_page() {
        let mut bench = Bench::reading();
        (0..4).for_each(|_| drop(bench.tap((900, 700))));
        let page = |bench: &mut Bench| reading_of(&mut bench.view.screen).map(|reading| reading.pages.page);
        assert_eq!(page(&mut bench), Some(4));
        bench.menu();
        for place in [3, 4, 0, 1, 2] {
            let band = bench.view.panel.expect("the menu stays open").size;
            let step = (band.left + (2 * place as i32 + 1) * band.width / 10, band.top + band.height / 2);
            let asked = bench.tap(step);
            let size = format!("size {}\n", SIZE_NAMES[place]);
            assert!(matches!(&asked[1], Step::Write(path, file) if path == session::SETTINGS && file.contains(&size)));
            assert_eq!(asked[2], Step::LoadFonts(Theme::Book, place), "a size's strikes are asked for");
            let shown = bench.feed(Happening::FontsLoaded, EVENING, 0);
            assert_eq!(shown, [whole(&bench.picture, Waveform::Gc16, true)], "and the page shown once they are there");
        }
        let band = bench.view.panel.expect("the menu stays open").size;
        assert_eq!(bench.press(&band).len(), 2, "the size that is set is not set again");
        bench.tap((500, 1000));
        assert_eq!((page(&mut bench), bench.view.panel), (Some(4), None), "under it is the page the reader was on");
    }

    #[test]
    fn squeeze_of_a_page_key_turns_one_page() {
        let mut bench = Bench::reading();
        (0..3).for_each(|_| drop(bench.tap((900, 700))));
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
        let asked = bench.tap(RIGHT);
        let turned = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(
            asked[1..3],
            [turned.clone(), Step::Work(Job::Brief(PATH.into()))],
            "the foot's word asks for the brief, and the page says that it is being written"
        );
        assert_eq!(bench.tap(RIGHT).len(), 2, "while it is written there is nothing to tap");
        let steps = bench.worked(Job::Brief(PATH.into()), Ok(""), EVENING);
        let [Step::Write(_, index), Step::Read(path)] = steps.as_slice() else { panic!("the brief's file: {steps:?}") };
        assert!(Index::parse(index).entries[0].has_brief, "the article is marked");
        assert_eq!(path, KEPT_BRIEF, "and its brief is read");
        let text = "## Thesis\n\nIt holds.\n\n## Points\n\n- One.\n- Two.\n";
        let shown = bench.feed(Happening::Loaded { path: KEPT_BRIEF, bytes: text.as_bytes() }, EVENING, 0);
        assert_eq!(shown, [turned], "the brief takes the page's place");
        let article = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(bench.key(Key::Next)[1], article, "a turn past the brief's last page goes back to the article");
        let again = bench.tap(RIGHT);
        assert_eq!(again[1], Step::Read(KEPT_BRIEF.into()), "a brief that is kept is read, not asked for again");
        bench.feed(Happening::Loaded { path: KEPT_BRIEF, bytes: text.as_bytes() }, EVENING, 0);
        assert_eq!(bench.tap(LEFT)[1], article, "as does the way back");
    }

    #[test]
    fn brief_that_ends_under_the_settings_is_not_waited_for() {
        for (outcome, is_article) in [(Ok(""), true), (Err("OpenAI answered 401."), false)] {
            let mut bench = Bench::offered();
            bench.tap(RIGHT);
            bench.open_settings();
            let steps = bench.worked(Job::Brief(PATH.into()), outcome, EVENING);
            assert!(!steps.iter().any(|step| matches!(step, Step::Show(_) | Step::Read(_))), "{steps:?}");
            bench.tap(LEFT);
            let reading = reading_of(&mut bench.view.screen).expect("the article lies under the settings");
            let is_told = matches!(&reading.brief, Some(Brief::Missing { is_writing: false, cause: Some(_), .. }));
            assert_eq!(
                (reading.brief.is_none(), is_told),
                (is_article, !is_article),
                "the article, or why there is none"
            );
        }
    }

    #[test]
    fn turn_past_an_articles_end_is_the_front_page() {
        let mut bench = Bench::new();
        bench.feed(Happening::Listed(&[String::from(PATH)]), EVENING, 0);
        let file = "---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 9\n---\n\nOne page of it.\n";
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        bench.tap(FIRST);
        bench.feed(Happening::Loaded { path: PATH, bytes: file.as_bytes() }, EVENING, 0);
        let past = bench.key(Key::Next);
        let Step::Write(path, index) = &past[1] else { panic!("the index is kept: {past:?}") };
        assert_eq!((path.as_str(), Index::parse(index).entries[0].progress), (library::INDEX, Progress::Read));
        assert_eq!(past[2], whole(&bench.picture, Waveform::Gc16, true), "past the last page lies the front page");
    }

    #[test]
    fn brief_that_fails_says_why() {
        let mut bench = Bench::offered();
        let job = Job::Brief(PATH.into());
        bench.tap(RIGHT);
        let steps = bench.worked(job.clone(), Err("OpenAI answered 401."), EVENING);
        assert_eq!(steps, [whole(&bench.picture, Waveform::Reagl, false)], "the page says why there is none");
        let again = bench.tap(RIGHT);
        assert_eq!(again[2], Step::Work(job.clone()), "and offers another try");

        let mut busy = Bench::offered();
        busy.feed(Happening::FetchAsked, EVENING, 0);
        let refused = busy.tap(RIGHT);
        assert!(!refused.contains(&Step::Work(job.clone())), "while a fetch runs no brief is asked for");
        let again = busy.feed(Happening::FetchAsked, EVENING, 0);
        assert_eq!(again, [Step::Log("the network is in use".into())], "nor a second fetch");

        let mut asleep = Bench::offered();
        asleep.tap(RIGHT);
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
        let edition = Edition { fetched: MORNING + 40, kept: 3, ..Edition::default() }.write();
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
    fn edition_comes_while_the_kindle_is_awake() {
        let mut bench = Bench::new();
        bench.feed(Happening::Started, EVENING, 0);
        let early = Now { wall: Stamp { seconds: MORNING - 5, micros: 0 }, up: 0 };
        assert_eq!(bench.view.tick_in(&early), 5 * MILLISECONDS, "its time comes before the idle time's end");
        assert_eq!(bench.feed(Happening::Tick, MORNING, 1), [FETCH], "at its time it is fetched");
        assert_eq!(bench.feed(Happening::Tick, MORNING, 2), [], "once");

        let mut busy = Bench::new();
        busy.feed(Happening::Started, EVENING, 0);
        busy.view.running = Some(Job::Models);
        assert_eq!(busy.feed(Happening::Tick, MORNING, 1), [], "other work is not disturbed");
        busy.worked(Job::Models, Ok(""), MORNING + 20);
        let later = MORNING + power::IDLE_SECONDS as i64;
        assert_eq!(busy.feed(Happening::Tick, later, 2), [FETCH], "and the edition comes after it");
    }

    #[test]
    fn missed_edition_is_fetched_at_the_next_wake() {
        let mut bench = Bench::new();
        bench.feed(Happening::Listed(&[]), EVENING, 0);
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
        bench.tap((900, 700));
        bench.feed(FETCHED, EVENING, 0);
        let files = [String::from("library/aeon/2026-12-15-b.md"), String::from(PATH)];
        assert_eq!(bench.feed(Happening::Listed(&files), EVENING, 0), [Step::Read(files[0].clone())]);
        let newer = "---\ntitle: Newer\nsource: aeon\npublished: 2026-12-15\nwords: 9\n---\n\nText.\n";
        let steps = bench.feed(Happening::Loaded { path: &files[0], bytes: newer.as_bytes() }, EVENING, 0);
        assert!(matches!(steps.as_slice(), [Step::Write(path, _)] if path == library::INDEX), "an open article stays");
        let left = bench.tap(LEFT);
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
        let chosen = bench.choose(&Act::Theme(Theme::Terminal));
        assert!(
            matches!(&chosen[1], Step::Write(path, file) if path == session::SETTINGS && file.contains("terminal"))
        );
        assert_eq!(chosen[2], Step::LoadFonts(Theme::Terminal, 2), "a theme's strikes are loaded before it is shown");
        let shown = bench.feed(Happening::FontsLoaded, EVENING, 0);
        assert_eq!(shown, [whole(&bench.picture, Waveform::Gc16, true)]);
        assert_eq!(bench.picture.pixels()[0], 0, "Terminal's top band is black");
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&Page::Root), "the foot's left goes back");
        bench.choose(&Act::Open(Page::Briefs));
        bench.choose(&Act::Open(Page::Effort));
        let chosen = bench.choose(&Act::Effort("low"));
        assert!(matches!(&chosen[1], Step::Write(_, file) if file.contains("effort low\n")), "a choice is kept");
        assert_eq!(bench.page(), Some(&Page::Briefs), "and leads back to its page");
        (0..2).for_each(|_| drop(bench.tap(LEFT)));
        assert_eq!(bench.page(), Some(&Page::Front), "page by page, from the first to the front page");
    }

    #[test]
    fn network_is_scanned_typed_and_joined() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Wifi));
        let asked = bench.tap(RIGHT);
        assert_eq!(asked[2], Step::Work(Job::Scan), "the page says what it waits for, then the scan starts");
        assert!(!bench.tap(RIGHT).contains(&Step::Work(Job::Scan)), "one scan at a time");
        bench.worked(Job::Scan, Ok("head\na\t2437\t-50\t[WPA2-PSK-CCMP][ESS]\tCafe\n"), EVENING);
        assert_eq!(bench.page(), Some(&Page::Seen), "what it saw takes the page's place");
        bench.choose(&Act::Type("Cafe".into()));
        bench.tap(LEFT);
        bench.choose(&Act::Type("Cafe".into()));
        let press = |bench: &mut Bench, wanted: keyboard::Key| {
            let Screen::Menu(menu) = &bench.view.screen else { panic!("the settings are open") };
            let typing = menu.typing.as_ref().expect("the keyboard is up");
            let (area, _) = *typing.painted.keys.iter().find(|(_, key)| *key == wanted).expect("the key is shown");
            bench.press(&area)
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
        bench.tap(LEFT);
        assert_eq!(bench.worked(Job::Models, Ok("gpt-7-luna"), EVENING), [], "a page that was left is not shown again");
        assert_eq!(bench.page(), Some(&Page::Root));
    }

    #[test]
    fn fetch_runs_from_the_settings() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Sources));
        assert_eq!(bench.tap(RIGHT)[2], FETCH);
        bench.feed(FETCHED, EVENING, 0);
        let shown = bench.feed(Happening::Listed(&[]), EVENING, 0);
        assert_eq!(
            shown[1],
            whole(&bench.picture, Waveform::Gc16, true),
            "its end shows the page with what it brought"
        );
        bench.tap(RIGHT);
        bench.worked(Job::Fetch, Err("No network."), EVENING);
        bench.feed(Happening::Listed(&[]), EVENING, 0);
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the sources are open") };
        assert_eq!(menu.cause.as_deref(), Some("No network."), "or why it brought nothing");
        bench.tap(LEFT);
        bench.choose(&Act::Open(Page::Theme));
        bench.feed(FETCHED, EVENING, 0);
        assert_eq!(bench.feed(Happening::Listed(&[]), EVENING, 0).len(), 1, "a page that tells nothing of it stays");
    }

    #[test]
    fn settings_end_the_session() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Device));
        let off = bench.choose(&Act::End(Ending::Poweroff));
        assert_eq!(off[2], Step::End(Ending::Poweroff), "the sleep art first, which stays on the panel");
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Device));
        bench.choose(&Act::Open(Page::Stock));
        assert_eq!(bench.choose(&Act::End(Ending::Stock))[2], Step::End(Ending::Stock), "after a page that says so");
    }

    #[test]
    fn panel_comes_down_and_sets_the_light() {
        let mut bench = Bench::reading();
        assert_eq!(bench.swipe((500, 300), (500, 900)).len(), 2, "a swipe down from the middle is nothing");
        let opened = bench.swipe((500, 20), (500, 600));
        let panel = bench.view.panel.expect("the menu is open");
        assert_eq!(opened[1], over(panel), "only its part of the screen is shown anew");
        let slider = panel.light;
        let set = bench.tap((slider.left + slider.width / 2, slider.top + 50));
        assert_eq!(set[1], Step::Light(1023), "half the way is a quarter of the light");
        assert!(
            matches!(&set[3], Step::Write(path, file) if path == session::SETTINGS && file.contains("light 1023\n"))
        );
        let dragged = bench.swipe((slider.left, 50), (1071, panel.size.top + 20));
        assert_eq!(
            dragged[1],
            Step::Light(power::MOST_LIGHT),
            "a drag past its end is the brightest, wherever it ends"
        );
        let before = bench.view.settings.clone();
        assert_eq!(bench.tap((500, 900))[1], over(panel), "a tap below closes it");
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
