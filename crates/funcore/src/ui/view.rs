use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;

use crate::codec::png;
use crate::domain::archive::{self, Line, Shelf};
use crate::domain::edition::{self, Edition, Feeds, Order};
use crate::domain::job::Job;
use crate::domain::library::{self, Entry, File, Index, Position, Progress, Section};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{SETTINGS, Settings, Theme};
use crate::domain::sources::Source;
use crate::domain::work::Made;
use crate::format::markdown;
use crate::gfx::face::Fonts;
use crate::gfx::picture::Picture;
use crate::gfx::{Rect, Refresh, Waveform};
use crate::input::evdev::Event;
use crate::input::keys::{Key, Stroke};
use crate::input::touch::{Gesture, Tracker, Way};
use crate::input::{Device, Input};
use crate::net::wpa::{self, Network, Seen};
use crate::session::Ending;
use crate::text::hyphen::Patterns;
use crate::ui::elements::{Canvas, Foot, Frame, TARGET, Taps, Touch};
use crate::ui::jobs::Jobs;
use crate::ui::keyboard::{self, Keyboard};
use crate::ui::look::{Chrome, Look};
use crate::ui::pages::{Act, Facts, Filter, Page, Sorting, Status, battery, hiding};
use crate::ui::rest::{Due, Watch};
pub use crate::ui::rest::{Now, Stamp};
use crate::ui::screens::absent::{self, Absent};
use crate::ui::screens::article::{Head, Layout, Painted};
use crate::ui::screens::listing;
use crate::ui::screens::menu::{self, Row};
use crate::ui::screens::panel::{self, Panel};
use crate::ui::{notice, themes};

/// The partial page turns after which a full refresh clears their traces: KOReader's default.
const FULL_EVERY: u32 = 6;
/// The waveform of a partial page turn.
const TURN: Waveform = Waveform::Reagl;
const BRIEF: &str = "Brief";
const ARTICLE: &str = "Article";
const EDITION: Job = Job::Fetch(Order::Edition);

/// The files the interface begins with, each as its text, empty where it is not there; the settings and the index are none where they were not read.
pub struct Setup<'a> {
    pub settings: Option<&'a str>,
    pub index: Option<&'a str>,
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
    /// The console answered a request of its own.
    Answered,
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
    /// Something came into the library.
    Told,
    /// Work the interface started is over, with what it brought or why it failed.
    Worked { job: &'a Job, outcome: Result<&'a Made, &'a str> },
    /// Nothing is left to do on the network, and Wi-Fi is down.
    Quiet,
    /// The strikes of the look that was asked for are there.
    FontsLoaded,
    /// The battery's and the charger's files, as asked for.
    Supply { battery: &'a str, cable: &'a str },
    /// The bytes the userstore has free and how many it holds, as asked for.
    Storage { free: u64, total: u64 },
    /// The library's files, as asked for, each by its path from the home; none where the library was not read.
    Listed(Option<&'a [String]>),
    /// A file's bytes, as asked for, empty where it is not there; none where it was not read.
    Loaded { path: &'a str, bytes: Option<&'a [u8]> },
}

impl Happening<'_> {
    /// Whether somebody brought it about, at the Kindle or over the cable: the session can be left or replaced.
    pub fn is_from_outside(&self) -> bool {
        match self {
            Self::Event(..) | Self::Request(_) | Self::Answered | Self::Leaving | Self::FetchAsked => true,
            Self::Started
            | Self::Tick
            | Self::Woke
            | Self::Refused
            | Self::Told
            | Self::Worked { .. }
            | Self::Quiet
            | Self::FontsLoaded
            | Self::Supply { .. }
            | Self::Storage { .. }
            | Self::Listed(_)
            | Self::Loaded { .. } => false,
        }
    }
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
    /// Delete the file at this path from the home.
    Delete(String),
    /// Do work on the network beside the interface; `Worked` tells its end, and `Quiet` that of all work.
    Work(Job),
    /// Give up what is still to come of an order.
    Stop(Order),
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
    /// The text was turned past its last page.
    Left,
}

/// A text's pages as they are read.
struct Pages {
    layout: Layout,
    page: usize,
    /// Where the page the reader last turned to began, which a change of the text size keeps.
    place: Position,
    painted: Painted,
    text: Text,
}

/// What is laid out in pages: the text, the lead picture as it is kept, and the files of the pictures the text names.
#[derive(Default)]
struct Text {
    body: String,
    lead: Option<Picture>,
    pictures: Vec<(String, Vec<u8>)>,
}

impl Text {
    fn set(&self, canvas: &mut Canvas, head: &Head, patterns: &Patterns) -> Layout {
        Layout::new(canvas, head, &self.body, Some(patterns), self.lead.as_ref(), &self.pictures)
    }
}

impl Pages {
    /// Lays a text out under its head, open at the page that holds a position.
    fn new(canvas: &mut Canvas, head: &Head, text: Text, patterns: &Patterns, place: Position) -> Self {
        let layout = text.set(canvas, head, patterns);
        let page = layout.page_of(place);
        Self { place: layout.position_of(page), layout, page, painted: Painted::default(), text }
    }

    /// Lays the text out anew in the canvas's look, at the place it is read at.
    fn relay(&mut self, canvas: &mut Canvas, head: &Head, patterns: &Patterns) {
        self.layout = self.text.set(canvas, head, patterns);
        self.page = self.layout.page_of(self.place);
    }

    fn paint(&mut self, canvas: &mut Canvas, actions: [&str; 2]) {
        self.painted = self.layout.paint(canvas, self.page, actions, &self.text.pictures);
    }

    /// Takes an input that met nothing of the frame: turns the page, or tells that it leaves the text, as a turn past the last page does.
    fn take(&mut self, input: Input, width: i32) -> Move {
        let page = match input {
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
    /// There is none yet: the page tells how it stands.
    Missing(Taps),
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

/// A piece of an archive that was tapped and is not here yet.
struct Awaited {
    source: Source,
    line: Line,
    taps: Taps,
}

impl Awaited {
    fn job(&self) -> Job {
        Job::Fetch(Order::Piece(self.source, self.line.clone()))
    }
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
    /// What the page of articles shows.
    sorting: Sorting,
    painted: menu::Menu,
    /// What a tap on each of its rows asks for.
    acts: Vec<Act>,
    typing: Option<Typing>,
}

impl Menu {
    fn at(page: Page) -> Self {
        let (sorting, painted, acts) = (Sorting::default(), menu::Menu::default(), Vec::new());
        Self { page, turn: 0, turns: Vec::new(), sorting, painted, acts, typing: None }
    }

    /// Goes on to a page that one of the rows opens.
    fn descend(&mut self, page: Page) {
        let mut turns = mem::take(&mut self.turns);
        turns.push(self.turn);
        *self = Self { turns, sorting: mem::take(&mut self.sorting), ..Self::at(page) };
    }

    /// Goes back to the page this one was opened from, at the rows that were shown there; false where none lies before it.
    fn ascend(&mut self) -> bool {
        let Some(page) = self.page.parent() else { return false };
        let mut turns = mem::take(&mut self.turns);
        let turn = turns.pop().unwrap_or(0);
        *self = Self { turn, turns, sorting: mem::take(&mut self.sorting), ..Self::at(page) };
        true
    }
}

enum Screen {
    Article(Box<Reading>),
    Awaited(Box<Awaited>),
    Menu(Box<Menu>),
}

impl Screen {
    fn front() -> Self {
        Self::Menu(Box::new(Menu::at(Page::Front)))
    }

    /// The list to read from that it is.
    fn list(&self) -> Option<&Page> {
        if let Self::Menu(menu) = self { Some(&menu.page).filter(|page| page.is_list()) } else { None }
    }

    /// The address of the archive's list it shows.
    fn shelf(&self) -> Option<&str> {
        self.list().and_then(Page::shelf)
    }
}

/// What the files that are being read are for.
enum Awaiting {
    Nothing,
    /// The articles the index does not know yet, this many of them.
    Entries(usize),
    /// The article at this place in the index, to be opened.
    Article(usize),
    /// So many pictures of the article at this place in the index, with what has come of it: its text and the pictures before.
    Pictures(usize, usize, Text),
    /// The brief of the article that is open.
    Brief,
}

/// The interface: what is on the screen, and what each happening makes of it.
pub struct View {
    settings: Settings,
    /// Whether the settings' file was read; one that was not is not written over.
    has_settings: bool,
    look: Look,
    patterns: Patterns,
    index: Index,
    /// What the index's file holds; none where it was not read, upon which it is not written over.
    index_file: Option<String>,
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
    awaiting: Awaiting,
    jobs: Jobs,
    /// How many articles of the magazines there were when the edition was asked for.
    held_before: usize,
    /// The menu, where that lies over the screen.
    panel: Option<Panel>,
    /// What the words for what can be done ask for, as they were painted last.
    offers: Vec<Act>,
    /// The paths of the articles that are to be deleted once the library is listed.
    doomed: BTreeSet<String>,
    /// What the settings' pages tell of: the battery as it was last read, the userstore's room, the feeds, the networks that are known where their file was read, those a scan saw, and the models.
    supply: Option<Supply>,
    storage: (u64, u64),
    feeds: Feeds,
    networks: Option<Vec<Network>>,
    seen: Vec<Seen>,
    models: Vec<String>,
    /// The archive's list that is open with its address, and a newer one that came since.
    shelf_at: Option<String>,
    shelf: Shelf,
    newer: Option<Shelf>,
    /// The keys of what the open list shows, the front page's or an archive's: first as many as it was opened with, then what came since.
    shown: Vec<String>,
    opened: usize,
    /// The partial page turns since the last full refresh.
    turns: u32,
    width: i32,
    tracker: Tracker,
    watch: Watch,
}

impl View {
    pub fn new(setup: &Setup, width: i32) -> Self {
        let settings = Settings::parse(setup.settings.unwrap_or_default());
        let index = Index::parse(setup.index.unwrap_or_default());
        let briefed = index.entries.iter().filter(|entry| entry.has_brief);
        Self {
            look: themes::look(settings.theme, settings.size),
            settings,
            has_settings: setup.settings.is_some(),
            patterns: Patterns::parse(setup.patterns, setup.exceptions),
            briefs: briefed.filter_map(|entry| library::brief_path(&entry.path)).collect(),
            index,
            index_file: setup.index.map(String::from),
            edition: Edition::parse(setup.edition),
            screen: Screen::front(),
            below: Vec::new(),
            front_turns: [0; 2],
            is_begun: false,
            awaiting: Awaiting::Nothing,
            jobs: Jobs::default(),
            held_before: 0,
            panel: None,
            offers: Vec::new(),
            doomed: BTreeSet::new(),
            supply: None,
            storage: (0, 0),
            feeds: Feeds::default(),
            networks: None,
            seen: Vec::new(),
            models: Vec::new(),
            shelf_at: None,
            shelf: Shelf::default(),
            newer: None,
            shown: Vec::new(),
            opened: 0,
            turns: 0,
            width,
            tracker: Tracker::new(width),
            watch: Watch::default(),
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The milliseconds from now after which the interface is to be told `Tick`.
    pub fn tick_in(&self, now: &Now) -> u64 {
        self.watch.tick_in(now)
    }

    fn next_edition(&self, now: &Now) -> i64 {
        let (hour, minute) = power::EDITION;
        self.settings.zone().next(now.wall.seconds, hour, minute)
    }

    /// Takes what happened, paints what it changes, and returns what the shell is to do.
    pub fn feed(&mut self, happening: Happening, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        match happening {
            Happening::Started => {
                self.watch.wake(now, self.next_edition(now));
                vec![Step::Light(self.settings.light), Step::Read(edition::FEEDS.into()), Step::List, Step::ReadSupply]
            }
            Happening::Listed(files) => {
                let doomed = mem::take(&mut self.doomed);
                // A library that was not read is taken to be as it was.
                let Some(files) = files else { return self.indexed(now, picture, fonts) };
                let is_doomed = |file: &String| doomed.iter().any(|article| library::is_part(file, article));
                let (gone, files): (Vec<String>, Vec<String>) = files.iter().cloned().partition(is_doomed);
                let before = self.index.delivered();
                self.reindex(|index| index.keep(&files));
                // What went does not count against what comes.
                self.held_before = self.held_before.saturating_sub(before - self.index.delivered());
                self.briefs = files.iter().filter(|file| library::is_brief(file)).cloned().collect();
                let missing: Vec<String> = self.index.missing(&files).into_iter().map(String::from).collect();
                self.awaiting = Awaiting::Entries(missing.len());
                let next = match missing.is_empty() {
                    true => self.indexed(now, picture, fonts),
                    false => missing.into_iter().map(Step::Read).collect(),
                };
                gone.into_iter().map(Step::Delete).chain(next).collect()
            }
            Happening::Loaded { path, bytes } => self.loaded(path, bytes, now, picture, fonts),
            Happening::Event(Device::Panel, event) => match self.tracker.feed(&event) {
                Some(gesture) => self.take(Input::Gesture(gesture), now, picture, fonts),
                None => Vec::new(),
            },
            Happening::Event(Device::Keys, event) => {
                let stamp = Stamp { seconds: i64::from(event.seconds), micros: event.micros };
                match Key::stroke(&event) {
                    Some(Stroke::Pressed(Key::Power)) => match self.watch.press(stamp) {
                        true => Vec::new(),
                        false => vec![Step::Log("wake press".into())],
                    },
                    Some(Stroke::Released(Key::Power)) if self.watch.release() => {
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
            Happening::Answered => Vec::new(),
            Happening::Tick => match self.watch.tick(now, self.next_edition(now), self.jobs.is_online) {
                Due::Nothing => Vec::new(),
                Due::Edition => {
                    let (mut steps, due) = (self.tidy(now), self.due(now));
                    // What was hidden changes the word at the foot of an open article too.
                    steps.extend(match steps.is_empty() {
                        true => self.refresh(now, picture, fonts),
                        false => self.repaint(&picture.clone(), now, picture, fonts),
                    });
                    steps.extend(due);
                    steps
                }
                Due::Delivery => self.deliver(),
                Due::Suspend => vec![Step::Suspend],
                Due::Sleep => vec![Step::ReadSupply],
            },
            Happening::Woke => match self.watch.woken(now) {
                true => self.deliver(),
                false => self.wake(now, picture, fonts),
            },
            Happening::Refused => {
                self.watch.refused(now);
                vec![Step::Log("suspend refused".into())]
            }
            Happening::Leaving => self.kept(),
            Happening::FetchAsked => match self.run(EDITION) {
                Some(started) if self.watch.is_resting() => {
                    self.watch.deliver();
                    vec![started]
                }
                Some(started) => self.refresh(now, picture, fonts).into_iter().chain([started]).collect(),
                None => vec![Step::Log("the fetch runs already".into())],
            },
            Happening::Told => {
                let list = self.shelf_at.as_deref().filter(|url| Shelf::known(url).is_none());
                let list = list.map(|url| Step::Read(archive::path(url)));
                [Step::Read(edition::FEEDS.into())].into_iter().chain(list).chain([Step::List]).collect()
            }
            Happening::Worked { job, outcome } => self.worked(job, outcome, now, picture, fonts),
            Happening::Quiet => {
                self.jobs.quiet();
                match !self.jobs.is_online && self.watch.is_delivering() {
                    true => self.suspend(now),
                    false => self.refresh(now, picture, fonts),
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
                let is_sleep_due = self.watch.ends_idle();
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
                        self.watch.stir(now);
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

    /// Takes a file for what it was asked for; a byte in a text that is none of one does not cost the rest.
    fn loaded(
        &mut self,
        path: &str,
        bytes: Option<&[u8]>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        let (is_read, bytes) = (bytes.is_some(), bytes.unwrap_or_default());
        let text = || String::from_utf8_lossy(bytes);
        match path {
            edition::LAST => {
                if is_read {
                    self.edition = Edition::parse(&text());
                }
                return self.refresh(now, picture, fonts);
            }
            edition::FEEDS => {
                if is_read {
                    self.feeds = Feeds::parse(&text());
                }
                return Vec::new();
            }
            wpa::SECRETS => {
                self.networks = is_read.then(|| wpa::networks(&text()));
                return Vec::new();
            }
            _ if path.starts_with(archive::DIRECTORY) => return self.shelved(path, &text(), now, picture, fonts),
            _ => {}
        }
        match mem::replace(&mut self.awaiting, Awaiting::Nothing) {
            Awaiting::Article(_) | Awaiting::Brief if !is_read => self.refresh(now, picture, fonts),
            Awaiting::Entries(left) => {
                if is_read {
                    let entry = Entry::of_file(path, &text());
                    let entry =
                        entry.unwrap_or_else(|| Entry { path: path.into(), title: path.into(), ..Entry::default() });
                    self.reindex(|index| index.add(entry));
                }
                self.awaiting = Awaiting::Entries(left.saturating_sub(1));
                if left > 1 { Vec::new() } else { self.indexed(now, picture, fonts) }
            }
            Awaiting::Article(at) => {
                let text = text();
                let file = File::parse(&text).unwrap_or_default();
                let lead = library::lead_path(path).filter(|_| !file.field(library::IMAGE).is_empty());
                let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
                let named = markdown::pictures(file.body).map(|(_, name)| format!("{folder}/{name}"));
                let files: Vec<String> = lead.into_iter().chain(named).collect();
                let text = Text { body: file.body.into(), ..Text::default() };
                if files.is_empty() {
                    return self.open(at, text, now, picture, fonts);
                }
                self.awaiting = Awaiting::Pictures(files.len(), at, text);
                files.into_iter().map(Step::Read).collect()
            }
            Awaiting::Pictures(left, at, mut text) => {
                if library::is_lead(path) {
                    text.lead = png::decode(bytes).ok().map(|(wide, high, pixels)| Picture::of(wide, high, pixels));
                } else {
                    let name = path.rsplit('/').next().unwrap_or_default();
                    text.pictures.push((name.into(), bytes.into()));
                }
                if left == 1 {
                    return self.open(at, text, now, picture, fonts);
                }
                self.awaiting = Awaiting::Pictures(left - 1, at, text);
                Vec::new()
            }
            Awaiting::Brief => self.show_brief(&text(), now, picture, fonts),
            Awaiting::Nothing => Vec::new(),
        }
    }

    /// Changes the index and keeps the open articles at their entries; one whose entry is gone is left.
    fn reindex(&mut self, change: impl FnOnce(&mut Index)) {
        let mut screens = mem::take(&mut self.below);
        screens.push(mem::replace(&mut self.screen, Screen::front()));
        let path_of = |screen: &Screen| match screen {
            Screen::Article(reading) => Some(self.index.entries.get(reading.at)?.path.clone()),
            Screen::Menu(_) | Screen::Awaited(_) => None,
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

    /// The index is whole: marks the articles that have a brief and those that were picked, keeps it, and shows what it changed. The first time the front page is shown, and an edition that is due is fetched.
    fn indexed(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.awaiting = Awaiting::Nothing;
        let (briefs, pickers) = (self.briefs.iter().collect::<BTreeSet<_>>(), self.feeds.pickers());
        for entry in &mut self.index.entries {
            entry.has_brief = library::brief_path(&entry.path).is_some_and(|brief| briefs.contains(&brief));
            entry.picked = pickers.get(entry.key.as_str()).cloned().unwrap_or_default();
        }
        let mut steps = self.index_kept();
        if self.is_begun {
            steps.extend(self.refresh(now, picture, fonts));
            return steps;
        }
        self.is_begun = true;
        steps.extend(self.tidy(now));
        let due = self.due(now);
        self.settle();
        self.paint(now, picture, fonts);
        steps.push(self.full(picture));
        steps.extend(due);
        steps
    }

    /// Asks for the file of the article at a place in the index, to be opened.
    fn ask_article(&mut self, at: usize) -> Vec<Step> {
        let Some(path) = self.index.entries.get(at).map(|entry| entry.path.clone()) else { return Vec::new() };
        self.awaiting = Awaiting::Article(at);
        vec![Step::Read(path)]
    }

    /// The step that starts work on the network; none while it runs.
    fn run(&mut self, job: Job) -> Option<Step> {
        let is_started = self.jobs.start(&job);
        if is_started && job == EDITION {
            self.held_before = self.index.delivered();
        }
        is_started.then_some(Step::Work(job))
    }

    /// The step that gives up what is still to come of an order.
    fn stop(&mut self, order: Order) -> Step {
        self.jobs.stop(&order);
        Step::Stop(order)
    }

    /// The steps that give up the lists that are open no more.
    fn leave_lists(&mut self) -> Vec<Step> {
        let is_open = |url: &str| self.below.iter().chain([&self.screen]).any(|screen| screen.shelf() == Some(url));
        let left = self.jobs.lists(|url| !is_open(url));
        left.into_iter().map(|order| self.stop(order)).collect()
    }

    /// The step that starts a fetch where the edition's time has come since the last one.
    fn due(&mut self, now: &Now) -> Option<Step> {
        let is_due = self.edition.is_due(&self.settings.zone(), now.wall.seconds, power::EDITION);
        if is_due { self.run(EDITION) } else { None }
    }

    /// Hides the finished articles where the reader has that done every Monday and it is due, and gives the steps that keep it.
    fn tidy(&mut self, now: &Now) -> Vec<Step> {
        if !self.is_begun || !self.settings.is_tidying_due(now.wall.seconds) {
            return Vec::new();
        }
        self.settings.tidied = Some(now.wall.seconds);
        let mut steps = vec![Step::Log(format!("finished articles hidden: {}", self.index.hide_finished()))];
        steps.extend(self.index_kept());
        steps.extend(self.settings_written());
        steps
    }

    fn facts(&self, now: i64) -> Facts<'_> {
        Facts {
            settings: &self.settings,
            index: &self.index,
            edition: &self.edition,
            feeds: &self.feeds,
            networks: self.networks.as_deref().unwrap_or_default(),
            seen: &self.seen,
            models: &self.models,
            shelf: &self.shelf,
            newer: self.newer.as_ref(),
            shown: &self.shown,
            opened: self.opened,
            sorting: if let Screen::Menu(menu) = &self.screen { &menu.sorting } else { Sorting::NONE },
            running: &self.jobs.running,
            failed: &self.jobs.failed,
            held_before: self.held_before,
            supply: self.supply,
            storage: self.storage,
            now,
        }
    }

    /// Has the open list show all it can by now, each at its place.
    fn settle(&mut self) {
        if self.screen.list().is_none() {
            return;
        }
        if let Some(newer) = self.newer.take() {
            self.shelf = newer;
        }
        self.shown = self.screen.list().map_or_else(Vec::new, |page| self.facts(0).openable(page));
        self.opened = self.shown.len();
    }

    /// How many pages the rows of the open menu take in the frame it was painted in last.
    fn pages(&self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> usize {
        let Screen::Menu(menu) = &self.screen else { return 0 };
        let facts = self.facts(now.wall.seconds);
        let rows: Vec<Row> = menu.page.rows(&facts).into_iter().map(|(row, _)| row).collect();
        let said = menu.page.note(&facts, rows.is_empty());
        menu::pages(&Canvas { picture, fonts, look: &self.look }, &menu.painted.content, &said, &rows)
    }

    /// Adds what came since to the list that was just painted, for as long as that has room on its one page; what it shows stays where it is. Tells whether it added something.
    fn admit(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> bool {
        let before = self.shown.len();
        let Screen::Menu(menu) = &self.screen else { return false };
        if !menu.page.is_list() || self.newer.is_some() || menu.painted.pages.len() > 1 {
            return false;
        }
        for key in self.facts(0).unshown(&menu.page) {
            self.shown.push(key);
            if self.pages(now, picture, fonts) > 1 {
                self.shown.pop();
                break;
            }
        }
        self.shown.len() > before
    }

    /// Paints anew what the reader looks at, and gives the step that shows what of it has changed. A text that is read does not change.
    fn refresh(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let is_read =
            matches!(&self.screen, Screen::Article(reading) if !matches!(reading.brief, Some(Brief::Missing(_))));
        if !self.is_begun || self.watch.is_resting() || is_read && self.panel.is_none() {
            return Vec::new();
        }
        let before = picture.clone();
        let steps = self.repaint(&before, now, picture, fonts);
        if self.admit(now, picture, fonts) { self.repaint(&before, now, picture, fonts) } else { steps }
    }

    /// Paints the screen anew, and gives the step that shows what of it differs from before.
    fn repaint(&mut self, before: &Picture, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.paint(now, picture, fonts);
        let area = picture.changed(before);
        if area.is_empty() { Vec::new() } else { vec![Step::Show(Refresh { area, waveform: TURN, is_full: false })] }
    }

    /// Takes the open article out of the lists, or has them show it again; it stays open.
    fn hide_open(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &self.screen else { return Vec::new() };
        let Some(entry) = self.index.entries.get_mut(reading.at) else { return Vec::new() };
        entry.is_hidden = !entry.is_hidden;
        let before = picture.clone();
        let mut steps = self.index_kept();
        steps.extend(self.repaint(&before, now, picture, fonts));
        steps
    }

    /// Paints the screen that is shown.
    fn paint(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) {
        let facts = self.facts(now.wall.seconds);
        let mut sheet = (String::new(), Vec::new(), "");
        let status = match &self.screen {
            Screen::Menu(menu) if menu.typing.is_none() => {
                let action = menu.page.action(&facts).map_or("", |(word, _)| word);
                let rows = menu.page.rows(&facts);
                sheet = (menu.page.note(&facts, rows.is_empty()), rows, action);
                menu.page.status(&facts)
            }
            Screen::Awaited(awaited) => facts.state(|job| *job == awaited.job()),
            Screen::Article(reading) if matches!(reading.brief, Some(Brief::Missing(_))) => {
                let entry = self.index.entries.get(reading.at);
                let job = Job::Brief(entry.map_or(String::new(), |entry| entry.path.clone()));
                let state = facts.state(|running| *running == job);
                state.or_else(|| Some(Status::new("No brief yet", "Write brief", Act::Run(job))))
            }
            _ => None,
        };
        // Only the menu tells of the network.
        let network = self.panel.is_some().then(|| facts.network());
        let words = status.as_ref().map(Status::words);
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        match &mut self.screen {
            Screen::Article(reading) => {
                let entry = self.index.entries.get(reading.at);
                let hide = hiding(entry.is_some_and(|entry| entry.is_hidden));
                match &mut reading.brief {
                    None => reading.pages.paint(&mut canvas, [hide, BRIEF]),
                    Some(Brief::Shown(pages)) => pages.paint(&mut canvas, [hide, ARTICLE]),
                    Some(Brief::Missing(taps)) => {
                        let title = entry.map_or("", |entry| entry.title.as_str());
                        let sends = format!(
                            "Writing one sends its text to OpenAI, to {} at effort {}, over Wi-Fi.",
                            self.settings.model, self.settings.effort
                        );
                        let status = words.unwrap_or_default();
                        let said = if status.1[0].is_empty() { "" } else { &sends };
                        let absent = Absent { band: BRIEF, status, title, facts: &[], said, actions: [hide, ARTICLE] };
                        *taps = absent::paint(&mut canvas, &absent);
                    }
                }
            }
            Screen::Awaited(awaited) => {
                let ([place, published], [author, length]) = awaited.line.facts();
                let facts = [author, published, length];
                let (status, title) = (words.unwrap_or_default(), awaited.line.title.as_str());
                let absent = Absent { band: &place, status, title, facts: &facts, said: "", actions: [""; 2] };
                awaited.taps = absent::paint(&mut canvas, &absent);
            }
            Screen::Menu(menu) => match &mut menu.typing {
                Some(typing) => {
                    let asked = format!("Passphrase of {}", typing.ssid);
                    typing.painted = typing.keyboard.paint(&mut canvas, &menu.page.title(), &asked, "join");
                }
                None => {
                    let (said, rows, action) = sheet;
                    let (rows, acts): (Vec<Row>, Vec<Act>) = rows.into_iter().unzip();
                    let section = self.settings.section;
                    let is_front = menu.page == Page::Front;
                    // The menu bar over a window has the paper's name already.
                    let title = match is_front && self.look.chrome == Chrome::Windows {
                        true => section.title().into(),
                        false => menu.page.title(),
                    };
                    let date = if is_front { self.settings.zone().date(now.wall.seconds) } else { String::new() };
                    let foot = match is_front {
                        true => Foot::Sections { names: Section::ALL.map(Section::title), open: section as usize },
                        false => Foot::Back { actions: [action, ""] },
                    };
                    let frame = Frame { title: &title, note: &date, status: words, foot };
                    let turn = turn_of(menu, &mut self.front_turns, section);
                    let painted = menu::paint(&mut canvas, &frame, &said, &rows, *turn);
                    *turn = (*turn).min(painted.pages.len() - 1);
                    (menu.painted, menu.acts) = (painted, acts);
                }
            },
        }
        let mut offered = status;
        if let (Some(panel), Some(network)) = (&mut self.panel, network) {
            let (zone, at) = (self.settings.zone(), now.wall.seconds);
            let wifi = if self.jobs.is_online { "Wi-Fi is on" } else { "Wi-Fi is off" };
            let state = [zone.time(at), zone.date(at), format!("Battery {}", battery(self.supply)), wifi.into()];
            *panel = panel::paint(&mut canvas, network.words(), self.settings.light, self.settings.size, &state);
            offered = Some(network);
        }
        let offers = offered.map_or_else(Vec::new, |status| status.offers);
        self.offers = offers.into_iter().map(|(_, act)| act).collect();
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
        if self.watch.is_resting() {
            return if input == Input::Key(Key::Power) { self.wake(now, picture, fonts) } else { Vec::new() };
        }
        if input == Input::Key(Key::Power) {
            return self.sleep(now, picture, fonts);
        }
        self.watch.stir(now);
        let touch = match input {
            Input::Gesture(Gesture::Tap(at)) => self.taps().at(at),
            Input::Gesture(Gesture::Swipe { from, .. }) if from.y < TARGET && is_way(input, Way::Down) => {
                Some(Touch::Menu)
            }
            _ => None,
        };
        let mut steps = vec![Step::Log(format!("{input}"))];
        steps.extend(match (self.panel, touch) {
            (Some(panel), _) => self.on_panel(panel, input, now, picture, fonts),
            (_, Some(Touch::Menu)) => self.set_panel(Some(Panel::default()), now, picture, fonts),
            (_, Some(Touch::Status(place))) => self.act(self.offered(place), now, picture, fonts),
            (_, Some(Touch::Back)) => self.back(now, picture, fonts),
            (_, Some(Touch::Home)) => self.home(now, picture, fonts),
            (_, Some(Touch::Action(place))) => match &self.screen {
                Screen::Menu(menu) => {
                    let act = menu.page.action(&self.facts(now.wall.seconds)).map_or(Act::Nothing, |(_, act)| act);
                    self.act(act, now, picture, fonts)
                }
                _ if place == 0 => self.hide_open(now, picture, fonts),
                Screen::Article(reading) if reading.brief.is_some() => self.back(now, picture, fonts),
                _ => self.open_brief(now, picture, fonts),
            },
            (_, Some(Touch::Section(place))) => self.open_section(place, now, picture, fonts),
            (_, None) => match &self.screen {
                Screen::Article(_) => self.on_article(input, now, picture, fonts),
                Screen::Menu(_) => self.on_menu(input, now, picture, fonts),
                Screen::Awaited(_) => Vec::new(),
            },
        });
        steps.push(Step::ReadSupply);
        steps
    }

    /// What the word at a place among those for what can be done asks for.
    fn offered(&self, place: usize) -> Act {
        self.offers.get(place).cloned().unwrap_or(Act::Nothing)
    }

    /// Where the rows of the list that is shown are tapped, each with its place among all rows.
    pub fn rows(&self) -> &[(Rect, usize)] {
        if let Screen::Menu(menu) = &self.screen { &menu.painted.rows } else { &[] }
    }

    /// Where the frame of what is shown is tapped.
    pub fn taps(&self) -> Taps {
        match &self.screen {
            Screen::Article(reading) => match &reading.brief {
                None => reading.pages.painted.taps,
                Some(Brief::Shown(pages)) => pages.painted.taps,
                Some(Brief::Missing(taps)) => *taps,
            },
            Screen::Awaited(awaited) => awaited.taps,
            Screen::Menu(menu) => menu.typing.as_ref().map_or(menu.painted.taps, |typing| typing.painted.taps),
        }
    }

    /// Opens the menu over what is shown, or closes it, and gives the step that shows its part of the screen anew with what else has changed since.
    fn set_panel(&mut self, panel: Option<Panel>, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let (before, open) = (picture.clone(), mem::replace(&mut self.panel, panel));
        self.paint(now, picture, fonts);
        let menu = self.panel.or(open).map_or(Rect::default(), |panel| panel.area);
        let area = menu.join(&picture.changed(&before));
        vec![Step::Show(Refresh { area, waveform: Waveform::Gc16, is_full: true })]
    }

    /// Does what the row of state offers, sets the light or the text size by the band a finger came down on, or opens the articles or the settings; a swipe up or a tap below the menu closes it.
    fn on_panel(&mut self, panel: Panel, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let (from, to) = match input {
            Input::Gesture(Gesture::Tap(at)) => (at, at),
            Input::Gesture(Gesture::Swipe { from, to }) => (from, to),
            Input::Key(_) => return Vec::new(),
        };
        if is_way(input, Way::Up) || from.y >= panel.area.bottom() {
            return self.set_panel(None, now, picture, fonts);
        }
        if from.is_in(&panel.status) {
            return self.act(self.offered(0), now, picture, fonts);
        }
        if from.is_in(&panel.articles) && to.is_in(&panel.articles) {
            return self.browse(Filter::default(), now, picture, fonts);
        }
        if from.is_in(&panel.settings) && to.is_in(&panel.settings) {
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
        let shown = Step::Show(Refresh { area: panel.light, waveform: Waveform::Du, is_full: false });
        [Step::Light(self.settings.light), shown].into_iter().chain(self.settings_written()).collect()
    }

    /// Opens a page from the menu over what is shown, or in place of it where that is a page of its kind.
    fn cover(&mut self, page: Menu, is_of_its_kind: fn(&Page) -> bool) -> Vec<Step> {
        self.panel = None;
        let steps = self.kept();
        let shown = mem::replace(&mut self.screen, Screen::Menu(Box::new(page)));
        if !matches!(&shown, Screen::Menu(menu) if is_of_its_kind(&menu.page)) {
            self.below.push(shown);
        }
        steps
    }

    /// Opens the settings; they are painted once the room on the userstore, the last of what they tell of, has come.
    fn open_settings(&mut self) -> Vec<Step> {
        let mut steps = self.cover(Menu::at(Page::Root), Page::is_setting);
        steps.extend([Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage]);
        steps
    }

    /// Opens the page that manages the articles, with those of a filter and none ticked.
    fn browse(&mut self, filter: Filter, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let sorting = Sorting { filter, ..Sorting::default() };
        let mut steps = self.cover(Menu { sorting, ..Menu::at(Page::Articles) }, Page::is_managing);
        self.paint(now, picture, fonts);
        steps.push(self.full(picture));
        steps
    }

    /// Opens a section of the front page; a tap on the one that is open leads to its first page.
    fn open_section(&mut self, place: usize, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let mut steps = Vec::new();
        if place == self.settings.section as usize {
            self.front_turns[place] = 0;
        } else {
            self.settings.section = Section::ALL[place];
            steps.extend(self.settings_written());
        }
        self.settle();
        self.paint(now, picture, fonts);
        steps.push(self.turn(picture));
        steps
    }

    fn on_menu(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Menu(menu) = &mut self.screen else { return Vec::new() };
        if let Some(typing) = &mut menu.typing {
            let Input::Gesture(Gesture::Tap(at)) = input else { return Vec::new() };
            let key = typing.painted.keys.iter().find(|(area, _)| at.is_in(area)).map(|(_, key)| *key);
            let Some(key) = key else { return Vec::new() };
            let layer = typing.keyboard.layer();
            if typing.keyboard.press(key) {
                let network = Network { ssid: typing.ssid.clone(), passphrase: typing.keyboard.typed.clone() };
                return self.act(Act::Run(Job::Join(network)), now, picture, fonts);
            }
            let (field, board) = (typing.painted.field, typing.painted.board);
            let area = if typing.keyboard.layer() == layer { field } else { field.join(&board) };
            self.paint(now, picture, fonts);
            return vec![Step::Show(Refresh { area, waveform: TURN, is_full: false })];
        }
        if let Input::Gesture(Gesture::Tap(at)) = input {
            // The margin beside an article's mark is the mark's too.
            let is_mark = menu.page == Page::Articles && at.x < menu.painted.marks;
            let is_at = |area: &Rect| at.is_in(area) || is_mark && area.rows().contains(&at.y);
            let row = menu.painted.rows.iter().find(|(area, _)| is_at(area)).map(|(_, row)| *row);
            let act = match row.and_then(|row| menu.acts.get(row).cloned()) {
                Some(Act::Read(article)) if is_mark => Act::Tick(article),
                act => act.unwrap_or(Act::Nothing),
            };
            return self.act(act, now, picture, fonts);
        }
        let pages = menu.painted.pages.len();
        let turn = turn_of(menu, &mut self.front_turns, self.settings.section);
        match turned(input, *turn).filter(|page| *page < pages && page != turn) {
            Some(page) => *turn = page,
            None => return Vec::new(),
        }
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
    }

    /// Goes one step back: from a brief to its article, from a page of rows to the one before it, from anything else to what it was opened over.
    fn back(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let is_closed = match &mut self.screen {
            Screen::Article(reading) => reading.brief.take().is_some(),
            Screen::Menu(menu) => menu.typing.take().is_some(),
            Screen::Awaited(_) => false,
        };
        if is_closed {
            self.paint(now, picture, fonts);
            return vec![self.full(picture)];
        }
        if let Screen::Menu(menu) = &mut self.screen
            && menu.ascend()
        {
            return self.come(now, picture, fonts);
        }
        let mut steps = self.kept();
        steps.extend(self.uncover(now, picture, fonts));
        steps
    }

    /// Shows what the screen was opened over.
    fn uncover(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let was_managing = matches!(&self.screen, Screen::Menu(menu) if menu.page.is_managing());
        self.screen = self.below.pop().unwrap_or_else(Screen::front);
        // A page that showed nothing has nothing that could move, and one that the reader comes to from managing it has moved.
        if was_managing || self.shown.is_empty() {
            self.settle();
        }
        let arrived = self.arrive(now, picture, fonts);
        if !arrived.is_empty() {
            return arrived;
        }
        self.paint(now, picture, fonts);
        vec![self.full(picture)]
    }

    /// Leaves everything that is open for the front page; an article keeps its place.
    fn home(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let mut steps = self.kept();
        self.below.clear();
        (self.screen, self.shelf_at) = (Screen::front(), None);
        self.settle();
        steps.extend(self.leave_lists());
        self.paint(now, picture, fonts);
        steps.push(self.full(picture));
        steps
    }

    /// Shows the page of rows that was gone to; a shelf of an archive once its file has come, where that is not known without.
    fn come(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        if let Some(url) = self.screen.shelf() {
            let Some(shelf) = Shelf::known(url) else {
                // The list that was open may be the same one.
                self.shelf_at = None;
                return vec![Step::Read(archive::path(url))];
            };
            (self.shelf_at, self.shelf, self.newer) = (Some(url.into()), shelf, None);
        } else if self.screen.list().is_some() {
            self.shelf_at = None;
        }
        self.settle();
        let mut steps = self.leave_lists();
        self.paint(now, picture, fonts);
        steps.push(self.turn(picture));
        steps
    }

    /// The file of a shelf has come. One that is open already is newer: it fills the page where that has room, and else waits until it is asked for. One that was gone to is shown, and what is missing of it is fetched.
    fn shelved(&mut self, path: &str, file: &str, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let mut shelf = Shelf::parse(file);
        let is_its = |url: &&str| archive::path(url) == path;
        if self.shelf_at.as_deref().filter(is_its).is_some() {
            // A file that was not read tells no moment.
            if shelf.fetched == 0 || shelf.fetched == self.newer.as_ref().unwrap_or(&self.shelf).fetched {
                return Vec::new();
            }
            let has_room = matches!(&self.screen, Screen::Menu(menu) if menu.page.shelf().filter(is_its).is_some() && menu.painted.pages.len() < 2);
            if self.shelf.lines.is_empty() {
                self.newer = Some(shelf);
                self.settle();
            } else if has_room && !self.shelf.lines.iter().any(|line| line.is_shelf) {
                // What is shown stays as it stands, and what the new list brings comes under it.
                let is_kept = |line: &&Line| {
                    let key = line.key();
                    self.shown.contains(&key) && !shelf.lines.iter().any(|new| new.key() == key)
                };
                let kept: Vec<Line> = self.shelf.lines.iter().filter(is_kept).cloned().collect();
                shelf.lines.extend(kept);
                (self.shelf, self.opened) = (shelf, 0);
            } else {
                self.newer = Some(shelf);
            }
            return Vec::new();
        }
        let Some(url) = self.screen.shelf().filter(is_its).map(String::from) else { return Vec::new() };
        (self.shelf_at, self.shelf, self.newer) = (Some(url.clone()), shelf, None);
        self.settle();
        let is_new = self.shelf.fetched == 0 || archive::is_live(&url);
        let source = Source::of_address(&url);
        let is_open = source.is_some_and(|source| self.feeds.open(source, &self.shelf).next().is_some());
        let mut steps = self.leave_lists();
        let started = if is_new || is_open { self.run(Job::Fetch(Order::List { url, is_new })) } else { None };
        self.paint(now, picture, fonts);
        steps.push(self.turn(picture));
        steps.extend(started);
        steps
    }

    /// Does what a tap asks for, and shows what comes of it.
    fn act(&mut self, act: Act, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let before = self.settings.clone();
        let mut steps = Vec::new();
        match (act, &mut self.screen) {
            (Act::Run(job), _) => {
                let started = self.run(job);
                // A network that is not tried, as while a scan runs, can be chosen again.
                if let (Some(Step::Work(Job::Join(_))), Screen::Menu(menu)) = (&started, &mut self.screen) {
                    **menu = Menu::at(Page::Wifi);
                }
                return self.refresh(now, picture, fonts).into_iter().chain(started).collect();
            }
            (Act::Stop(order), _) => {
                steps.push(self.stop(order));
                steps.extend(self.refresh(now, picture, fonts));
                return steps;
            }
            (Act::Show, _) => self.show_new(now, picture, fonts),
            (Act::Read(at), _) => return self.ask_article(at),
            (Act::Browse(filter), _) => return self.browse(filter, now, picture, fonts),
            (Act::Filter(filter), Screen::Menu(menu)) => {
                menu.sorting = Sorting { filter, ..Sorting::default() };
                // The articles are shown from their first page on.
                menu.turns.iter_mut().last().into_iter().for_each(|turn| *turn = 0);
                return self.refresh(now, picture, fonts);
            }
            (Act::Tick(at), Screen::Menu(menu)) => {
                let Some(path) = self.index.entries.get(at).map(|entry| entry.path.clone()) else { return steps };
                menu.sorting.is_asked = false;
                if !menu.sorting.ticked.remove(&path) {
                    menu.sorting.ticked.insert(path);
                }
                return self.refresh(now, picture, fonts);
            }
            (Act::TickAll(is_ticked), _) => {
                let managed = if is_ticked { self.facts(0).managed() } else { Vec::new() };
                let ticked = managed.into_iter().map(|at| self.index.entries[at].path.clone()).collect();
                if let Screen::Menu(menu) = &mut self.screen {
                    (menu.sorting.ticked, menu.sorting.is_asked) = (ticked, false);
                }
                return self.refresh(now, picture, fonts);
            }
            (Act::Hide(is_hidden), Screen::Menu(menu)) => {
                let ticked = mem::take(&mut menu.sorting.ticked);
                let entries = self.index.entries.iter_mut().filter(|entry| ticked.contains(&entry.path));
                entries.for_each(|entry| entry.is_hidden = is_hidden);
                steps.extend(self.index_kept());
                steps.extend(self.refresh(now, picture, fonts));
                return steps;
            }
            (Act::Ask(is_asked), Screen::Menu(menu)) => {
                menu.sorting.is_asked = is_asked;
                return self.refresh(now, picture, fonts);
            }
            (Act::Delete, Screen::Menu(menu)) => {
                self.doomed = mem::take(&mut menu.sorting.ticked);
                menu.sorting.is_asked = false;
                return vec![Step::List];
            }
            (Act::Await(source, line), screen) => {
                let awaited = Awaited { source, line, taps: Taps::default() };
                let job = awaited.job();
                self.below.push(mem::replace(screen, Screen::Awaited(Box::new(awaited))));
                let started = self.run(job);
                self.paint(now, picture, fonts);
                return [self.full(picture)].into_iter().chain(started).collect();
            }
            (Act::Open(page), Screen::Menu(menu)) => {
                menu.descend(page);
                return self.come(now, picture, fonts);
            }
            (Act::Theme(theme), _) => {
                self.settings.theme = theme;
                return self.restyle();
            }
            (Act::Model(model), Screen::Menu(menu)) => {
                self.settings.model = model;
                menu.ascend();
            }
            (Act::Effort(effort), Screen::Menu(menu)) => {
                self.settings.effort = effort;
                menu.ascend();
            }
            (Act::Language(language), Screen::Menu(menu)) => {
                self.settings.language = language;
                menu.ascend();
            }
            (Act::Tidy(is_hidden), Screen::Menu(menu)) => {
                // It counts from now on, so that what is finished stays until the next Monday.
                self.settings.tidied = is_hidden.then(|| self.settings.tidied.unwrap_or(now.wall.seconds));
                menu.ascend();
            }
            (Act::Type(ssid), Screen::Menu(menu)) => {
                let typing = Typing { ssid, keyboard: Keyboard::default(), painted: keyboard::Painted::default() };
                menu.typing = Some(typing);
                self.paint(now, picture, fonts);
                return vec![self.full(picture)];
            }
            (Act::Forget(ssid), Screen::Menu(menu)) => {
                menu.ascend();
                steps.extend(self.networks_kept(|networks| wpa::without(networks, &ssid)));
            }
            (Act::End(ending), _) => {
                let mut canvas = Canvas { picture, fonts, look: &self.look };
                match ending {
                    Ending::Poweroff => themes::paint_art(self.settings.theme, &mut canvas),
                    Ending::Stock => notice::paint(&mut canvas, &["Starting Amazon\u{2019}s interface."]),
                    Ending::Restart | Ending::Reboot => notice::paint(&mut canvas, &["Restarting."]),
                }
                return vec![self.full(picture), Step::End(ending)];
            }
            _ => return steps,
        }
        if self.settings != before {
            steps.extend(self.settings_written());
        }
        self.paint(now, picture, fonts);
        steps.push(self.turn(picture));
        steps
    }

    /// Has the open list show what came since, at the page that holds the first of it.
    fn show_new(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) {
        let Some(page) = self.screen.list() else { return };
        let new: BTreeSet<String> = self.facts(0).unshown(page).into_iter().collect();
        self.settle();
        self.paint(now, picture, fonts);
        let Screen::Menu(menu) = &mut self.screen else { return };
        let is_new = |act: &Act| matches!(act, Act::Read(at) if new.contains(&self.index.entries[*at].key));
        let first = menu.acts.iter().position(is_new).unwrap_or(0);
        let turn = menu.painted.pages.iter().position(|rows| rows.contains(&first)).unwrap_or(0);
        *turn_of(menu, &mut self.front_turns, self.settings.section) = turn;
    }

    /// Work on the network is over: takes what it brought, or why it failed, and shows what that changes of what the reader looks at.
    fn worked(
        &mut self,
        job: &Job,
        outcome: Result<&Made, &str>,
        now: &Now,
        picture: &mut Picture,
        fonts: &Fonts,
    ) -> Vec<Step> {
        self.watch.stir(now);
        self.jobs.end(job, outcome.err());
        let mut steps = Vec::new();
        match (job, outcome) {
            (Job::Fetch(Order::Edition), _) => {
                return vec![Step::Read(edition::FEEDS.into()), Step::Read(edition::LAST.into())];
            }
            (Job::Scan, Ok(Made::Networks(seen))) => {
                self.seen.clone_from(seen);
                self.follow(&Page::Wifi, Page::Seen);
            }
            (Job::Join(network), Ok(_)) => {
                steps.extend(self.networks_kept(|networks| wpa::with(networks, network.clone())));
            }
            (Job::Models, Ok(Made::Models(ids))) => {
                self.models.clone_from(ids);
                self.follow(&Page::Briefs, Page::Model);
            }
            (Job::Brief(path), Ok(_)) => {
                self.briefs.extend(library::brief_path(path));
                let entries = self.index.entries.iter_mut();
                entries.filter(|entry| entry.path == *path).for_each(|entry| entry.has_brief = true);
                steps.extend(self.index_kept());
            }
            _ => {}
        }
        let shown = match self.arrive(now, picture, fonts) {
            arrived if arrived.is_empty() => self.refresh(now, picture, fonts),
            arrived => arrived,
        };
        steps.extend(shown);
        steps
    }

    /// Goes on to a page of rows from the one that waits for it, where that is still open.
    fn follow(&mut self, from: &Page, page: Page) {
        if let Screen::Menu(menu) = &mut self.screen
            && menu.page == *from
        {
            menu.descend(page);
        }
    }

    /// The steps that open the text the screen waits for, where that is here by now.
    fn arrive(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        if self.watch.is_resting() {
            return Vec::new();
        }
        match &self.screen {
            Screen::Awaited(awaited) => {
                let facts = self.facts(0);
                let at = facts.article_of(&awaited.line.key(), &facts.places());
                at.map_or_else(Vec::new, |at| self.ask_article(at))
            }
            Screen::Article(reading) => {
                let has_come = self.index.entries.get(reading.at).is_some_and(|entry| entry.has_brief);
                let is_awaited = matches!(reading.brief, Some(Brief::Missing(_)));
                if is_awaited && has_come { self.open_brief(now, picture, fonts) } else { Vec::new() }
            }
            Screen::Menu(_) => Vec::new(),
        }
    }

    /// Lays out the article whose text has come with its pictures, and shows it where the reader left it; it takes the place of the page that waited for it.
    fn open(&mut self, at: usize, text: Text, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Some(entry) = self.index.entries.get_mut(at) else { return Vec::new() };
        entry.opened = now.wall.seconds;
        let place = match entry.progress {
            Progress::Begun(position, _) => position,
            Progress::Unread | Progress::Read => Position::default(),
        };
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let pages = Pages::new(&mut canvas, &head(entry), text, &self.patterns, place);
        let article = Screen::Article(Box::new(Reading { at, pages, brief: None }));
        let shown = mem::replace(&mut self.screen, article);
        if !matches!(shown, Screen::Awaited(_)) {
            self.below.push(shown);
        }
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

    /// The step that keeps the index, where its file does not hold it already.
    fn index_kept(&mut self) -> Vec<Step> {
        let Some(file) = &mut self.index_file else { return Vec::new() };
        let index = self.index.write();
        if index == *file {
            return Vec::new();
        }
        file.clone_from(&index);
        vec![Step::Write(library::INDEX.into(), index)]
    }

    fn settings_written(&self) -> Option<Step> {
        self.has_settings.then(|| Step::Write(SETTINGS.into(), self.settings.write()))
    }

    /// Changes the networks that are known, and gives the step that keeps them.
    fn networks_kept(&mut self, change: impl FnOnce(Vec<Network>) -> Vec<Network>) -> Option<Step> {
        let networks = change(self.networks.take()?);
        Some(Step::Write(wpa::SECRETS.into(), wpa::secrets(self.networks.insert(networks))))
    }

    /// The step that keeps the index where an article is open, whose progress it holds.
    fn kept(&mut self) -> Vec<Step> {
        match self.screen {
            Screen::Article(_) => self.index_kept(),
            Screen::Menu(_) | Screen::Awaited(_) => Vec::new(),
        }
    }

    fn on_article(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let made = match &mut reading.brief {
            None => reading.pages.take(input, self.width),
            Some(Brief::Shown(pages)) => pages.take(input, self.width),
            Some(Brief::Missing(_)) => Move::Nothing,
        };
        let is_brief = reading.brief.is_some();
        match made {
            Move::Nothing => Vec::new(),
            Move::Shown => {
                if !is_brief {
                    self.arrived();
                }
                self.paint(now, picture, fonts);
                vec![self.turn(picture)]
            }
            Move::Left => self.back(now, picture, fonts),
        }
    }

    /// Takes the look of the theme and the text size that were chosen, and asks for its strikes, which the screen is shown anew with.
    fn restyle(&mut self) -> Vec<Step> {
        let (theme, size) = (self.settings.theme, self.settings.size);
        self.look = themes::look(theme, size);
        self.settings_written().into_iter().chain([Step::LoadFonts(theme, size)]).collect()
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
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let entry = self.index.entries.get(reading.at).filter(|entry| entry.has_brief);
        if let Some(path) = entry.and_then(|entry| library::brief_path(&entry.path)) {
            self.awaiting = Awaiting::Brief;
            return vec![Step::Read(path)];
        }
        reading.brief = Some(Brief::Missing(Taps::default()));
        self.paint(now, picture, fonts);
        vec![self.full(picture)]
    }

    /// Sets the open article's brief, whose file has come, and shows its first page; a file that is not there is a brief that is offered.
    fn show_brief(&mut self, text: &str, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let Some(entry) = self.index.entries.get_mut(reading.at) else { return Vec::new() };
        if text.trim().is_empty() {
            entry.has_brief = false;
            return self.open_brief(now, picture, fonts);
        }
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let place = Position::default();
        let text = Text { body: text.into(), ..Text::default() };
        let pages = Pages::new(&mut canvas, &brief_head(entry), text, &self.patterns, place);
        reading.brief = Some(Brief::Shown(Box::new(pages)));
        self.paint(now, picture, fonts);
        vec![self.full(picture)]
    }

    /// Shows the screen the Kindle went to sleep on, a list with all that came since, and fetches where the edition's time has passed without a fetch.
    fn wake(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.watch.wake(now, self.next_edition(now));
        self.tracker.let_go();
        let (tidied, due) = (self.tidy(now), self.due(now));
        if self.screen.list().is_some_and(|page| !self.facts(0).unshown(page).is_empty()) {
            self.show_new(now, picture, fonts);
        }
        self.paint(now, picture, fonts);
        let mut steps =
            vec![Step::Log("wake".into()), Step::Light(self.settings.light), self.full(picture), Step::ReadSupply];
        steps.extend(tidied);
        steps.extend(self.arrive(now, picture, fonts));
        steps.extend(due);
        steps
    }

    /// The edition's time has come under the sleep screen: the screen stays, and the fetch's end sends the Kindle back to sleep.
    fn deliver(&mut self) -> Vec<Step> {
        self.watch.deliver();
        let mut steps = vec![Step::Log("edition due".into())];
        steps.extend(self.run(EDITION));
        steps
    }

    /// Shows the sleep screen and puts the Kindle to rest; what only the open list waits for is given up.
    fn sleep(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.panel = None;
        themes::paint_art(self.settings.theme, &mut Canvas { picture, fonts, look: &self.look });
        let mut steps = self.kept();
        steps.extend(self.jobs.lists(|_| true).into_iter().map(|order| self.stop(order)));
        steps.extend([self.full(picture), Step::Light(0)]);
        steps.extend(self.suspend(now));
        steps
    }

    /// The steps that suspend the Kindle under its sleep screen with the alarm set for the next edition; what runs on the network is waited for.
    fn suspend(&mut self, now: &Now) -> Vec<Step> {
        if self.jobs.is_online {
            self.watch.deliver();
            return vec![Step::Log("sleep once the network is quiet".into())];
        }
        let alarm = self.next_edition(now);
        self.watch.suspend(alarm);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::settings::{SIZE_NAMES, SIZES};
    use crate::gfx::WHITE;
    use crate::gfx::font::samples;
    use crate::input::touch::Point;
    use crate::ui::pages::Standing;
    use crate::ui::rest::MILLISECONDS;

    const BATTERY: &str = "POWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_CAPACITY=99\n";
    /// 2026-12-15 16:41:01 UTC.
    const EVENING: i64 = 1_797_352_861;
    /// 06:30 UTC of the day after.
    const MORNING: i64 = 1_797_402_600;
    const PATH: &str = "library/aeon/2026-12-14-a.md";
    const LEAD: &str = "library/aeon/2026-12-14-a.lead.png";
    const KEPT_BRIEF: &str = "library/aeon/2026-12-14-a.brief.md";
    const SHELF: &str = "state/archive/tetw-org-menu";
    const NEWS: &str = "state/archive/news-ycombinator-com-news";
    const FETCH: Step = Step::Work(EDITION);
    const FETCHED: Happening = Happening::Worked { job: &EDITION, outcome: Ok(&Made::Nothing) };
    /// Places on the panel: the header, and the two ends of the foot, at the left of which a step back begins.
    const TOP: (i32, i32) = (500, 40);
    const LEFT: (i32, i32) = (60, 1400);
    const RIGHT: (i32, i32) = (1000, 1400);

    struct Bench {
        view: View,
        picture: Picture,
        fonts: Fonts,
    }

    impl Bench {
        /// An interface with these settings and this index, whose last edition came at a moment.
        fn on(settings: Option<&str>, index: Option<&str>, fetched: i64) -> Self {
            let edition = Edition { fetched, ..Edition::default() }.write();
            let setup = Setup { settings, index, edition: &edition, patterns: "", exceptions: "" };
            let mut fonts = Fonts::default();
            let looks = Theme::ALL.into_iter().flat_map(|theme| (0..SIZES).map(move |size| (theme, size)));
            for kind in looks.flat_map(|(theme, size)| themes::strikes(theme, size)) {
                fonts.add(kind.face, kind.em, samples::strike());
            }
            Self { view: View::new(&setup, 1072), picture: Picture::new(1072, 1448, WHITE), fonts }
        }

        fn new() -> Self {
            Self::on(Some(""), Some(""), EVENING)
        }

        /// The front page over a library of so many articles.
        fn with_library(count: usize) -> Self {
            let mut bench = Self::new();
            bench.come_in(count);
            bench
        }

        /// The library holds so many articles of Aeon's by now.
        fn come_in(&mut self, count: usize) -> Vec<Step> {
            let path = |number: usize| format!("library/aeon/2026-12-14-{number}.md");
            let files: Vec<String> = (0..count).map(path).collect();
            let asked = self.listed(&files);
            let missing = asked.iter().filter_map(|step| if let Step::Read(path) = step { Some(path) } else { None });
            let mut steps = Vec::new();
            for path in missing {
                let file = format!("---\ntitle: {path}\nsource: aeon\nurl: https://aeon.co/{path}\n---\n\nText.\n");
                steps = self.loaded(path, &file);
            }
            steps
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
            assert_eq!(bench.listed(&files), [Step::Read(PATH.into())], "the article the index lacks");
            let steps = bench.loaded(PATH, &file);
            assert!(
                matches!(steps.as_slice(), [Step::Write(path, index), Step::Show(_)] if path == library::INDEX && index.contains("A Piece"))
            );
            (bench, file)
        }

        /// The same, its article opened.
        fn reading() -> Self {
            let (mut bench, file) = Self::with_article("");
            bench.choose(&Act::Read(0));
            bench.loaded(PATH, &file);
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
            assert!(!area.is_empty(), "there is something to tap");
            self.tap((area.left + area.width / 2, area.top + area.height / 2))
        }

        /// Taps the first of the words for what can be done on the page.
        fn press_status(&mut self) -> Vec<Step> {
            let [area, _] = self.view.taps().status;
            self.press(&area)
        }

        /// Taps what the menu offers about the network, and closes the menu again.
        fn press_network(&mut self) -> Vec<Step> {
            let menu = self.menu();
            let steps = self.press(&menu.status);
            self.tap((500, 1300));
            steps
        }

        fn go_home(&mut self) -> Vec<Step> {
            let area = self.view.taps().home;
            self.press(&area)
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

        fn worked(&mut self, job: Job, outcome: Result<Made, &str>, seconds: i64) -> Vec<Step> {
            let outcome = outcome.as_ref().map_err(|why| *why);
            self.feed(Happening::Worked { job: &job, outcome }, seconds, 0)
        }

        /// Opens the settings from the menu, on a Kindle that knows one network.
        fn open_settings(&mut self) {
            let menu = self.menu();
            let asked = self.press(&menu.settings);
            let reads = [Step::Read(wpa::SECRETS.into()), Step::Read(edition::FEEDS.into()), Step::ReadStorage];
            let asked: Vec<Step> = asked.into_iter().filter(|step| reads.contains(step)).collect();
            assert_eq!(asked, reads, "what the settings tell of is asked for");
            self.loaded(wpa::SECRETS, "Home\tcorrect horse\n");
            let shown = self.feed(Happening::Storage { free: 1, total: 2 }, EVENING, 0);
            assert_eq!(shown, [whole(&self.picture, Waveform::Gc16, true)], "and they are shown once it has come");
            assert!(self.view.panel.is_none() && self.page() == Some(&Page::Root));
        }

        fn in_settings() -> Self {
            let mut bench = Self::new();
            bench.listed(&[]);
            bench.open_settings();
            bench
        }

        fn acts(&self) -> &[Act] {
            if let Screen::Menu(menu) = &self.view.screen { &menu.acts } else { &[] }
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

        /// What the state of the open page says.
        fn status(&self) -> String {
            let page = self.page().expect("a page of rows is open");
            page.status(&self.view.facts(EVENING)).map_or(String::new(), |status| status.told)
        }

        /// What the open page says over its rows, and what the menu tells of the network.
        fn note(&self) -> String {
            self.page().expect("a page of rows is open").note(&self.view.facts(EVENING), self.acts().is_empty())
        }

        fn network(&self) -> String {
            self.view.facts(EVENING).network().told
        }

        fn labels(&self) -> Vec<String> {
            let page = self.page().expect("a page of rows is open");
            page.rows(&self.view.facts(EVENING)).into_iter().map(|(row, _)| row.label).collect()
        }

        fn listed(&mut self, files: &[String]) -> Vec<Step> {
            self.feed(Happening::Listed(Some(files)), EVENING, 0)
        }

        fn loaded(&mut self, path: &str, text: &str) -> Vec<Step> {
            self.feed(Happening::Loaded { path, bytes: Some(text.as_bytes()) }, EVENING, 0)
        }

        /// A file was asked for and not read.
        fn unread(&mut self, path: &str) -> Vec<Step> {
            self.feed(Happening::Loaded { path, bytes: None }, EVENING, 0)
        }

        /// An interface whose archive is open at its first shelf, which holds these lines, on a library of one article.
        fn at_archive(source: Source, path: &str, lines: &str) -> (Self, String, Vec<Step>) {
            let (mut bench, file) = Self::with_article("url: https://aeon.co/essays/a\n");
            bench.tap(RIGHT);
            let asked = bench.choose(&Act::Open(Page::archive(source)));
            assert_eq!(asked[1], Step::Read(path.into()), "the shelf as it is kept");
            let steps = bench.loaded(path, lines);
            (bench, file, steps)
        }

        /// A story has come: its article is listed and read into the index.
        fn bring(&mut self, name: &str) -> Vec<Step> {
            let told = self.feed(Happening::Told, EVENING, 0);
            assert_eq!(told.last(), Some(&Step::List), "what came is looked for");
            let path = format!("library/hackernews/2026-12-15-{name}.md");
            let mut files: Vec<String> = self.view.index.entries.iter().map(|entry| entry.path.clone()).collect();
            files.push(path.clone());
            self.listed(&files);
            self.loaded(
                &path,
                &format!("---\ntitle: {name}\nsource: hackernews\nurl: https://example.org/{name}\n---\n\nText.\n"),
            )
        }
    }

    fn typewriter() -> Page {
        Page::archive(Source::Typewriter)
    }

    fn list(source: Source, is_new: bool) -> Order {
        Order::List { url: Page::archive(source).shelf().expect("a shelf").into(), is_new }
    }

    /// The file of a shelf with these lines, each a title and an address, that came at a moment.
    fn shelf(fetched: i64, lines: &[(&str, &str)]) -> String {
        let line = |(title, url): &(&str, &str)| Line {
            title: (*title).into(),
            url: (*url).into(),
            is_shelf: url.contains("tetw.org"),
            ..Line::default()
        };
        Shelf { fetched, lines: lines.iter().map(line).collect() }.write()
    }

    fn whole(picture: &Picture, waveform: Waveform, is_full: bool) -> Step {
        Step::Show(Refresh { area: picture.area(), waveform, is_full })
    }

    /// The step that shows the menu's part of the screen anew.
    fn over(panel: Panel) -> Step {
        Step::Show(Refresh { area: panel.area, waveform: Waveform::Gc16, is_full: true })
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
        let steps = bench.listed(&[]);
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(steps, [shown], "an empty library too is shown, and an index that has not changed is not written");
        assert_eq!(bench.note(), "No articles yet. Fetch them from the menu.");
        let mut late = Bench::on(Some(""), Some(""), EVENING - 86_400);
        late.feed(Happening::Started, EVENING, 0);
        let begun = late.listed(&[]);
        assert_eq!(begun.last(), Some(&FETCH), "an edition that is due is fetched once the index knows what is kept");
        assert_eq!(late.note(), "Fetching new articles, 0 so far", "which the page says from the first");
        late.worked(EDITION, Err("No Wi-Fi network in reach."), EVENING);
        let again = late.listed(&[]);
        assert!(!again.contains(&FETCH), "one that reached no network is not tried on and on");
        assert_eq!(late.note(), "No Wi-Fi network in reach.");
        assert!(late.press_network().contains(&FETCH), "but when the reader says so");
    }

    #[test]
    fn what_is_not_read_is_not_written_over() {
        let is_write = |step: &Step| matches!(step, Step::Write(..) | Step::Delete(_));
        let (mut bench, file) = Bench::with_article("");
        bench.view.index.entries[0].has_brief = true;
        let kept = bench.view.index.write();
        let mut bench = Bench::on(Some(""), Some(&kept), EVENING);
        let shown = bench.feed(Happening::Listed(None), EVENING, 0);
        assert_eq!(shown, [whole(&bench.picture, Waveform::Gc16, true)], "a library that is not listed is as it was");
        assert_eq!(bench.view.index.write(), kept);
        assert_eq!(bench.listed(&[PATH.into(), LEAD.into(), "library/aeon/b.md".into()]).len(), 1);
        bench.unread("library/aeon/b.md");
        assert_eq!(bench.labels(), ["A Piece"], "an article that is not read is not listed by its path");
        bench.choose(&Act::Read(0));
        assert_eq!((bench.unread(PATH), bench.page()), (vec![], Some(&Page::Front)), "nor opened and finished");
        let menu = bench.menu();
        bench.press(&menu.articles);
        bench.tap(RIGHT);
        for place in [1, 0] {
            let area = bench.view.taps().status[place];
            bench.press(&area);
        }
        let mut steps = bench.feed(Happening::Listed(None), EVENING, 0);
        steps.extend(bench.listed(&[PATH.into()]));
        assert!(
            !steps.iter().any(is_write) && bench.labels().len() == 1,
            "nor is any deleted, then or later: {steps:?}"
        );
        bench.loaded(edition::FEEDS, "feed https://example.org/feed\n");
        let told = (bench.view.edition, bench.view.feeds.clone());
        for path in [edition::FEEDS, edition::LAST] {
            bench.unread(path);
        }
        assert_eq!((bench.view.edition, bench.view.feeds.clone()), told, "what is known of the last fetch stands");

        let mut bench = Bench::on(None, None, EVENING);
        bench.listed(&[PATH.into()]);
        let mut steps = bench.loaded(PATH, &file);
        assert_eq!(bench.labels(), ["A Piece"], "without its index the library is shown all the same");
        bench.choose(&Act::Read(0));
        bench.loaded(PATH, &file);
        steps.extend(bench.tap(LEFT));
        bench.open_settings();
        bench.unread(wpa::SECRETS);
        bench.choose(&Act::Open(Page::Theme));
        steps.extend(bench.choose(&Act::Theme(Theme::Swiss)));
        assert!(steps.contains(&Step::LoadFonts(Theme::Swiss, 2)), "a choice holds for the session");
        let cafe = Network { ssid: "Cafe".into(), passphrase: String::new() };
        steps.extend(bench.worked(Job::Join(cafe), Ok(Made::Nothing), EVENING));
        assert!(!steps.iter().any(is_write), "neither the index nor the settings nor the networks: {steps:?}");
    }

    #[test]
    fn brief_that_is_not_read_is_not_asked_for_again() {
        let mut bench = Bench::reading();
        bench.view.index.entries[0].has_brief = true;
        for _ in 0..2 {
            assert_eq!(bench.tap(RIGHT)[1], Step::Read(KEPT_BRIEF.into()));
            assert_eq!(bench.unread(KEPT_BRIEF), [], "the article stays open, and its brief is known");
        }
    }

    #[test]
    fn empty_page_fills_and_then_stands_still() {
        let mut bench = Bench::new();
        bench.listed(&[]);
        assert!(bench.press_network().contains(&FETCH));
        assert_eq!(bench.view.jobs.running, [EDITION]);
        let shown = bench.come_in(1);
        assert!(matches!(shown.last(), Some(Step::Show(refresh)) if !refresh.is_full), "an article shows as it comes");
        assert_eq!((bench.acts().len(), bench.network().as_str()), (1, "Fetching new articles, 1 so far"));
        assert_eq!(bench.status(), "", "of which the page itself says nothing");
        bench.come_in(60);
        let full = bench.acts().len();
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the front page") };
        assert!(full > 1 && menu.painted.pages.len() == 1, "{full} rows on one page");
        assert_eq!(bench.status(), format!("{} new", 60 - full), "the rest waits");
        let before = bench.view.shown.clone();
        bench.come_in(61);
        assert_eq!(bench.view.shown, before, "and nothing moves");
        let shown = bench.press_status();
        assert_eq!(shown[1], whole(&bench.picture, Waveform::Reagl, false));
        assert_eq!((bench.acts().len(), bench.network().as_str()), (61, "Fetching new articles, 61 so far"));
        let is_new = |act: &Act| matches!(act, Act::Read(at) if !before.contains(&bench.view.index.entries[*at].key));
        let Screen::Menu(menu) = &bench.view.screen else { panic!("the front page") };
        assert!(menu.painted.rows.iter().any(|(_, row)| is_new(&menu.acts[*row])), "at the page that holds the first");
        assert!(bench.press_network().contains(&Step::Stop(Order::Edition)), "which can be stopped");
        assert!(bench.view.jobs.running.is_empty());
    }

    #[test]
    fn articles_are_ticked_hidden_and_deleted() {
        let mut bench = Bench::with_library(3);
        let path = |number: usize| format!("library/aeon/2026-12-14-{number}.md");
        let tick = |bench: &mut Bench, row: usize| {
            let (area, _) = bench.view.rows()[row];
            bench.tap((40, area.top + area.height / 2))
        };
        let word = |bench: &mut Bench, place: usize| {
            let area = bench.view.taps().status[place];
            bench.press(&area)
        };
        let menu = bench.menu();
        bench.press(&menu.articles);
        assert_eq!((bench.page(), bench.status().as_str()), (Some(&Page::Articles), "3 unread, all sources"));
        let ticked = tick(&mut bench, 1);
        assert!(
            matches!(ticked[1], Step::Show(refresh) if !refresh.is_full),
            "a mark shows without a flash: {ticked:?}"
        );
        assert_eq!(bench.status(), "1 ticked");
        tick(&mut bench, 1);
        assert_eq!(bench.status(), "3 unread, all sources", "a second tap takes it back");
        tick(&mut bench, 1);
        let hidden = word(&mut bench, 0);
        assert!(
            matches!(&hidden[1], Step::Write(file, index) if file == library::INDEX && index.contains("\thidden\n"))
        );
        assert_eq!(bench.labels(), [path(0), path(2)]);
        bench.tap(LEFT);
        assert_eq!(
            (bench.labels(), bench.status()),
            (vec![path(0), path(2)], String::new()),
            "it has left the front page"
        );

        let menu = bench.menu();
        bench.press(&menu.articles);
        word(&mut bench, 0);
        assert_eq!(bench.page(), Some(&Page::Filter));
        let hidden = Filter { standing: Standing::Hidden, source: None };
        bench.choose(&Act::Filter(hidden));
        bench.tap(LEFT);
        assert_eq!((bench.labels(), bench.status().as_str()), (vec![path(1)], "1 hidden, all sources"));
        bench.tap(RIGHT);
        assert_eq!(bench.status(), "1 ticked", "all that are shown");
        word(&mut bench, 0);
        bench.tap(LEFT);
        assert_eq!((bench.labels().len(), bench.status()), (3, String::new()), "shown again, at its place");

        let menu = bench.menu();
        bench.press(&menu.articles);
        tick(&mut bench, 0);
        word(&mut bench, 1);
        assert_eq!(bench.status(), "Delete 1 for good?");
        word(&mut bench, 1);
        assert_eq!(bench.status(), "1 ticked", "a second tap at the same place deletes nothing");
        word(&mut bench, 1);
        assert_eq!(word(&mut bench, 0)[1..], [Step::List, Step::ReadSupply]);
        let files =
            ["0.brief.md", "0.lead.png", "0.md", "1.md", "2.md"].map(|name| format!("library/aeon/2026-12-14-{name}"));
        let steps = bench.listed(&files);
        let deleted = files[..3].iter().cloned().map(Step::Delete).collect::<Vec<_>>();
        assert_eq!(steps[..3], deleted, "with its brief and its pictures");
        assert!(matches!(&steps[3], Step::Write(file, index) if file == library::INDEX && index.lines().count() == 2));
        assert_eq!((bench.labels(), bench.status().as_str()), (vec![path(1), path(2)], "2 unread, all sources"));
    }

    #[test]
    fn page_of_articles_keeps_its_filter_under_another() {
        let mut bench = Bench::with_library(2);
        let menu = bench.menu();
        bench.press(&menu.articles);
        bench.press_status();
        bench.choose(&Act::Filter(Filter { standing: Standing::Hidden, source: None }));
        bench.tap(LEFT);
        bench.open_settings();
        bench.choose(&Act::Open(Page::Sources));
        bench.choose(&Act::Browse(Filter { standing: Standing::Any, source: Some(Source::Aeon) }));
        assert_eq!(bench.status(), "2 articles, Aeon");
        (0..3).for_each(|_| drop(bench.tap(LEFT)));
        assert_eq!((bench.page(), bench.status().as_str()), (Some(&Page::Articles), "0 hidden, all sources"));
        bench.press_status();
        assert_eq!(bench.page(), Some(&Page::Filter));
        bench.tap(LEFT);
        assert_eq!(bench.status(), "0 hidden, all sources", "also where the filters are only looked at");
    }

    #[test]
    fn open_article_is_hidden_and_shown_again() {
        let mut bench = Bench::reading();
        let press = |bench: &mut Bench| {
            let [hide, _] = bench.view.taps().actions;
            bench.press(&hide)
        };
        let before = bench.picture.clone();
        let hidden = press(&mut bench);
        assert!(
            matches!(&hidden[1], Step::Write(file, index) if file == library::INDEX && index.contains("\thidden\n"))
        );
        let Step::Show(refresh) = &hidden[2] else { panic!("the word changes: {hidden:?}") };
        assert!(!refresh.is_full && refresh.area.top > 1448 - TARGET, "and nothing else: {:?}", refresh.area);
        bench.tap(LEFT);
        assert!(bench.labels().is_empty(), "it has left the list it was opened from");
        assert!(bench.note().starts_with("Every article here is hidden."), "{}", bench.note());

        let mut bench = Bench::reading();
        (0..2).for_each(|_| drop(press(&mut bench)));
        assert!(bench.picture == before, "a second tap takes it back");
        bench.tap(LEFT);
        assert_eq!(bench.labels(), ["A Piece"]);
    }

    #[test]
    fn finished_articles_are_hidden_on_monday_where_that_is_chosen() {
        // 06:30 UTC of 2026-12-21.
        let monday = MORNING + 5 * 86_400;
        let is_hiding = |step: &Step| matches!(step, Step::Write(file, index) if file == library::INDEX && index.contains("\thidden\n"));
        let mut bench = Bench::with_library(2);
        bench.view.index.entries[0].progress = Progress::Read;
        bench.open_settings();
        bench.choose(&Act::Open(Page::Finished));
        let chosen = bench.choose(&Act::Tidy(true));
        let kept = |step: &Step, moment: i64| matches!(step, Step::Write(path, file) if path == SETTINGS && file.contains(&format!("tidied {moment}\n")));
        assert!(kept(&chosen[1], EVENING) && bench.page() == Some(&Page::Root), "{chosen:?}");
        bench.go_home();
        bench.press_power(EVENING, 0);
        let woken = bench.feed(Happening::Woke, EVENING + 60, 0);
        assert!(!woken.iter().any(is_hiding) && bench.labels().len() == 2, "not before Monday: {woken:?}");
        bench.press_power(EVENING + 120, 0);
        bench.feed(Happening::Woke, monday, 0);
        let woken = bench.press_power(monday + 3600, 0);
        assert!(woken.iter().any(is_hiding) && woken.iter().any(|step| kept(step, monday + 3600)), "{woken:?}");
        assert_eq!(bench.labels().len(), 1, "at the first wake after its morning");
        bench.view.index.entries[0].is_hidden = false;
        bench.press_power(monday + 3700, 0);
        bench.press_power(monday + 3800, 0);
        assert_eq!(bench.labels().len(), 2, "and one that is shown again stays until the next");

        let mut bench = Bench::reading();
        bench.view.index.entries[0].progress = Progress::Read;
        bench.view.settings.tidied = Some(EVENING);
        bench.view.watch.wake(&Now::default(), monday);
        let steps = bench.feed(Happening::Tick, monday, 1);
        let [Step::Log(_), hiding, _, Step::Show(refresh), fetch] = steps.as_slice() else { panic!("{steps:?}") };
        assert!(is_hiding(hiding) && *fetch == FETCH, "while the Kindle is awake at its time");
        assert!(!refresh.is_full && refresh.area.top > 1448 - TARGET, "the open article offers to show it again");
    }

    #[test]
    fn several_articles_are_gone_on_with() {
        let mut bench = Bench::with_library(3);
        let long: String = (0..300).map(|number| format!("Paragraph {number} of the piece.\n\n")).collect();
        for (moment, number) in [(1, 2), (2, 1)] {
            let path = format!("library/aeon/2026-12-14-{number}.md");
            let row = bench.labels().iter().position(|label| *label == path).expect("it is listed");
            let (area, _) = bench.view.rows()[row];
            bench.press(&area);
            let file = format!("---\ntitle: {path}\nsource: aeon\n---\n\n{long}");
            bench.feed(Happening::Loaded { path: &path, bytes: Some(file.as_bytes()) }, EVENING + moment, 0);
            bench.tap(LEFT);
        }
        let order = [1, 2, 0].map(|number| format!("library/aeon/2026-12-14-{number}.md"));
        assert_eq!(bench.labels(), order, "the one opened last first, then the one before it");
    }

    #[test]
    fn sections_are_switched_at_the_foot_and_keep_their_pages() {
        let mut bench = Bench::with_library(60);
        (0..2).for_each(|_| drop(bench.key(Key::Next)));
        let switched = bench.tap(RIGHT);
        assert!(
            matches!(&switched[1], Step::Write(path, file) if path == SETTINGS && file.contains("section Aggregators & Archives\n"))
        );
        assert_eq!(switched[2], whole(&bench.picture, Waveform::Reagl, false), "without a flash");
        let state = |bench: &Bench| (bench.view.settings.section, bench.view.front_turns);
        assert_eq!(state(&bench), (Section::Archives, [2, 0]));
        bench.tap(LEFT);
        assert_eq!(state(&bench), (Section::Magazines, [2, 0]), "back on the page that was left");
        bench.come_in(63);
        assert_eq!((state(&bench).1, bench.status().as_str()), ([2, 0], "3 new"), "what comes moves nothing");
        bench.tap(LEFT);
        assert_eq!(state(&bench), (Section::Magazines, [0, 0]), "the open one's name leads to its first page");
        assert_eq!(bench.acts().len(), 63, "with all that came");
    }

    #[test]
    fn back_leads_to_what_the_settings_were_opened_over() {
        let mut bench = Bench::reading();
        (0..3).for_each(|_| drop(bench.tap((900, 700))));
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
    fn home_is_one_tap_from_everywhere() {
        let mut bench = Bench::reading();
        bench.tap((900, 700));
        bench.open_settings();
        bench.choose(&Act::Open(Page::Theme));
        let home = bench.go_home();
        assert_eq!(home[1], whole(&bench.picture, Waveform::Gc16, true));
        assert_eq!((bench.page(), bench.view.below.len()), (Some(&Page::Front), 0), "past all that lay between");
        assert!(matches!(bench.view.index.entries[0].progress, Progress::Begun(..)), "the article keeps its place");

        let mut bench = Bench::offered();
        let home = bench.go_home();
        assert!(matches!(&home[1], Step::Write(path, _) if path == library::INDEX), "which is written down: {home:?}");
        assert_eq!(bench.page(), Some(&Page::Front));

        let order = list(Source::HackerNews, true);
        let (mut bench, ..) = Bench::at_archive(Source::HackerNews, NEWS, "");
        assert_eq!(bench.view.jobs.running, [Job::Fetch(order.clone())]);
        assert!(bench.go_home().contains(&Step::Stop(order)), "a list that is left is not fetched on");
        assert!(bench.view.jobs.running.is_empty());
    }

    #[test]
    fn archive_is_browsed_and_read() {
        let lines = [
            ("Kept", "https://aeon.co/essays/a"),
            ("New", "https://example.org/new"),
            ("Clocks", "https://tetw.org/Clocks"),
        ];
        let lines = shelf(EVENING, &lines);
        let (mut bench, file, steps) = Bench::at_archive(Source::Typewriter, SHELF, &lines);
        let order = list(Source::Typewriter, false);
        assert_eq!(steps.last(), Some(&Step::Work(Job::Fetch(order.clone()))), "what is missing is fetched");
        assert_eq!(bench.acts().len(), 2, "and no line that does not open is shown");
        assert_eq!(bench.choose(&Act::Read(0))[1], Step::Read(PATH.into()), "a kept article is opened at once");
        bench.loaded(PATH, &file);
        assert!(matches!(bench.view.screen, Screen::Article(_)));
        assert_eq!(bench.view.jobs.running.len(), 1, "the list is fetched on under it");
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&typewriter()), "and left for the shelf it was opened from");
        bench.bring("new");
        assert_eq!(bench.acts().len(), 3, "a story stands in the list once it is here");

        let further = [("The Electric Typewriter", "https://tetw.org/menu"), ("Clocks", "https://tetw.org/Clocks")];
        let further = Page::Shelf(further.map(|(title, url)| (title.into(), url.into())).into());
        let steps = bench.choose(&Act::Open(further));
        assert_eq!(steps[1], Step::Read("state/archive/tetw-org-clocks".into()));
        let steps = bench.loaded("state/archive/tetw-org-clocks", "");
        assert_eq!(steps[0], Step::Stop(order), "one list at a time");
        let asked = Order::List { url: "https://tetw.org/Clocks".into(), is_new: true };
        assert_eq!(steps.last(), Some(&Step::Work(Job::Fetch(asked))), "a shelf that was never kept is asked for");
        assert_eq!(bench.tap(LEFT)[1], Step::Read(SHELF.into()), "a step back is the shelf before");
        bench.loaded(SHELF, &lines);
        bench.tap(LEFT);
        assert_eq!((bench.page(), bench.view.settings.section), (Some(&Page::Front), Section::Archives));
    }

    #[test]
    fn text_that_is_tapped_opens_at_once_and_comes() {
        let url = "http://textfiles.com/stories/a.txt";
        let path = "state/archive/textfiles-com-directory-html";
        let lines = shelf(EVENING, &[("A Text", url)]);
        let opened = || {
            let (mut bench, ..) = Bench::at_archive(Source::TextFiles, path, &lines);
            let act = bench.acts()[0].clone();
            let Act::Await(source, line) = &act else { panic!("a text that is not here: {act:?}") };
            let job = Job::Fetch(Order::Piece(*source, line.clone()));
            let steps = bench.choose(&act);
            let shown = whole(&bench.picture, Waveform::Gc16, true);
            assert_eq!(steps[1..3], [shown, Step::Work(job.clone())], "its page is there before it");
            (bench, job)
        };
        let new = "library/textfiles/2026-12-15-a-text.md";
        let file = format!("---\ntitle: A Text\nsource: textfiles\nurl: {url}\n---\n\nText.\n");
        let come = |bench: &mut Bench| {
            bench.listed(&[new.into(), PATH.into()]);
            bench.loaded(new, &file);
        };
        let (mut bench, job) = opened();
        come(&mut bench);
        assert_eq!(bench.worked(job.clone(), Ok(Made::Nothing), EVENING), [Step::Read(new.into())]);
        bench.loaded(new, &file);
        assert!(matches!(bench.view.screen, Screen::Article(_)), "the text takes its page's place");
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&Page::archive(Source::TextFiles)));

        let (mut bench, job) = opened();
        let why = bench.worked(job.clone(), Err("textfiles.com did not answer."), EVENING);
        assert!(matches!(why.as_slice(), [Step::Show(refresh)] if !refresh.is_full), "the page says why: {why:?}");
        assert!(bench.press_status().contains(&Step::Work(job.clone())), "and offers another try");
        bench.tap(LEFT);
        come(&mut bench);
        assert_eq!(bench.worked(job, Ok(Made::Nothing), EVENING), [], "what was left opens nothing");
        assert_eq!(bench.page(), Some(&Page::archive(Source::TextFiles)));

        let (mut bench, job) = opened();
        bench.press_power(EVENING, 0);
        come(&mut bench);
        assert_eq!(bench.worked(job, Ok(Made::Nothing), EVENING), [], "nor does it under the sleep screen");
        let woken = bench.press_power(EVENING, 0);
        assert_eq!(woken.last(), Some(&Step::Read(new.into())), "but when the Kindle wakes");
    }

    #[test]
    fn shelf_is_left_and_come_back_to_at_its_page() {
        let urls: Vec<String> = (0..150).map(|number| format!("https://tetw.org/{number}")).collect();
        let lines = shelf(EVENING, &urls.iter().map(|url| ("Piece", url.as_str())).collect::<Vec<_>>());
        let (mut bench, ..) = Bench::at_archive(Source::Typewriter, SHELF, &lines);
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
    fn shelf_that_leads_to_itself_is_shown_again() {
        let lines = shelf(EVENING, &[("Here", "https://tetw.org/menu")]);
        let (mut bench, ..) = Bench::at_archive(Source::Typewriter, SHELF, &lines);
        let here = bench.acts()[0].clone();
        assert_eq!(bench.choose(&here)[1], Step::Read(SHELF.into()));
        bench.loaded(SHELF, &lines);
        assert_eq!((bench.acts().len(), bench.view.rows().len()), (1, 1), "its rows are there to be tapped");
        bench.unread(SHELF);
        let shown = (bench.acts().len(), bench.status());
        assert_eq!(shown, (1, "List from 16:41".into()), "also when its file is not read once more");
        bench.tap(LEFT);
        bench.loaded(SHELF, &lines);
        assert_eq!(bench.page(), Some(&typewriter()), "and a step back leads to where it was opened");
    }

    #[test]
    fn live_list_is_followed_by_the_new_one() {
        // A page of threads, which open without being here, and above them a story that is still to come.
        let threads = |count: usize| {
            (0..count).map(|number| ("Why?".into(), format!("https://news.ycombinator.com/item?id={number}")))
        };
        let file = |fetched: i64, first: &[&str], count: usize| {
            let stories = first.iter().map(|name| (String::from(*name), format!("https://example.org/{name}")));
            let lines: Vec<(String, String)> = stories.chain(threads(count)).collect();
            shelf(fetched, &lines.iter().map(|(title, url)| (title.as_str(), url.as_str())).collect::<Vec<_>>())
        };
        let job = Job::Fetch(list(Source::HackerNews, true));
        let come = |bench: &mut Bench, lines: &str| {
            assert!(bench.feed(Happening::Told, EVENING, 0).contains(&Step::Read(NEWS.into())));
            bench.loaded(NEWS, lines);
            bench.listed(&[PATH.into()]);
        };
        let (mut bench, _, steps) = Bench::at_archive(Source::HackerNews, NEWS, &file(EVENING - 600, &["gone"], 1));
        assert_eq!(steps.last(), Some(&Step::Work(job.clone())), "what was kept is shown, and the list asked for");
        assert_eq!(bench.acts().len(), 1);
        come(&mut bench, &file(EVENING, &["b", "c"], 1));
        assert_eq!((bench.acts().len(), bench.status().as_str()), (1, "Fetching stories, 0 of 2"));
        bench.bring("b");
        assert_eq!((bench.acts().len(), bench.status().as_str()), (2, "Fetching stories, 0 of 2"));
        assert!(matches!(bench.acts(), [Act::Await(..), Act::Read(_)]), "a new story fills a page that has room");

        let (mut bench, ..) = Bench::at_archive(Source::HackerNews, NEWS, &file(EVENING - 600, &[], 30));
        come(&mut bench, &file(EVENING, &["b"], 30));
        bench.bring("b");
        assert_eq!((bench.acts().len(), bench.status().as_str()), (30, "1 new"), "where that is full it waits");
        bench.press_status();
        assert_eq!(bench.acts().len(), 31);
        assert!(matches!(bench.acts()[0], Act::Read(_)), "to be shown at its place in the new list");
        bench.worked(job.clone(), Err("news.ycombinator.com did not answer."), EVENING);
        assert_eq!((bench.acts().len(), bench.status().as_str()), (31, "news.ycombinator.com did not answer."));
        assert!(bench.press_status().contains(&Step::Work(job)), "and can be tried again");
        let lists = bench.tap(RIGHT);
        assert!(matches!(lists[2], Step::Show(_)), "its other lists are known without asking: {lists:?}");
        assert_eq!(bench.page().and_then(Page::shelf), Some("https://news.ycombinator.com/"));
    }

    #[test]
    fn article_opens_turns_and_is_left() {
        let (mut bench, file) = Bench::with_article("");
        let asked = bench.choose(&Act::Read(0));
        assert_eq!(asked[1..], [Step::Read(PATH.into()), Step::ReadSupply], "a tap on its line asks for the article");
        let opened = bench.loaded(PATH, &file);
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
        assert_eq!(bench.view.index.opened(Section::Magazines), [0], "which offers to go on with it");
    }

    #[test]
    fn lead_picture_heads_the_first_page() {
        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.choose(&Act::Read(0));
        let asked = bench.loaded(PATH, &file);
        assert_eq!(asked, [Step::Read(LEAD.into())], "an article that names an image is opened with its picture");
        let lead = png::encode(4, 2, &[0; 8]);
        let opened = bench.feed(Happening::Loaded { path: LEAD, bytes: Some(&lead) }, EVENING, 0);
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)]);
        let black = bench.picture.pixels().iter().filter(|pixel| **pixel == 0).count();
        assert!(black > 400 * 200, "the picture fills the column's width: {black} black pixels");
        bench.tap((900, 700));
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(bench.key(Key::Previous)[1], shown, "a turn to the picture's page drives it whole");

        let (mut bench, file) = Bench::with_article("image: 2026-12-14-a.jpg\n");
        bench.choose(&Act::Read(0));
        bench.loaded(PATH, &file);
        let opened = bench.loaded(LEAD, "");
        assert_eq!(opened, [whole(&bench.picture, Waveform::Gc16, true)], "without its picture's file it opens bare");
    }

    #[test]
    fn picture_within_a_text_is_shown_alike_each_time() {
        let figure = "library/aeon/2026-12-14-a.1.png";
        let (mut bench, file) = Bench::with_article("");
        let file = file.replacen("---\n\n", "---\n\n![](2026-12-14-a.1.png)\n\n", 1);
        bench.choose(&Act::Read(0));
        assert_eq!(bench.loaded(PATH, &file), [Step::Read(figure.into())], "its file is asked for with the text");
        bench.feed(Happening::Loaded { path: figure, bytes: Some(&png::encode(8, 4, &[0; 32])) }, EVENING, 0);
        let shown = bench.picture.clone();
        let black = shown.pixels().iter().filter(|pixel| **pixel == 0).count();
        assert!(black > 800 * 400, "as wide as the panel: {black} black pixels");
        bench.menu();
        bench.tap((500, 1000));
        assert!(bench.picture == shown, "after the menu lay over it");
        bench.key(Key::Next);
        bench.key(Key::Previous);
        assert!(bench.picture == shown, "after its page was left");
        bench.feed(Happening::FontsLoaded, EVENING, 0);
        assert!(bench.picture == shown, "and after the text was laid out anew");
    }

    #[test]
    fn sixth_turn_is_a_full_refresh() {
        let mut bench = Bench::reading();
        let shows: Vec<Step> = (0..6).map(|_| bench.tap((900, 700)).remove(1)).collect();
        let partial = whole(&bench.picture, Waveform::Reagl, false);
        assert_eq!(shows[..5], vec![partial; 5], "five turns leave their traces");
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
            assert!(matches!(&asked[1], Step::Write(path, file) if path == SETTINGS && file.contains(&size)));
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
    fn menu_fetches_and_stops_from_every_screen() {
        let mut bench = Bench::reading();
        let menu = bench.menu();
        let asked = bench.press(&menu.status);
        assert!(asked.contains(&FETCH) && bench.view.panel.is_some(), "two taps from a text: {asked:?}");
        let stopped = bench.press(&menu.status);
        assert!(stopped.contains(&Step::Stop(Order::Edition)), "and the same place stops it: {stopped:?}");
        bench.tap((500, 1000));
        assert_eq!(bench.feed(Happening::FetchAsked, EVENING, 0), [FETCH], "a text that is read does not change");
        let again = bench.feed(Happening::FetchAsked, EVENING, 0);
        assert_eq!(again, [Step::Log("the fetch runs already".into())]);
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
        bench.feed(Happening::FetchAsked, EVENING, 0);
        let job = Job::Brief(PATH.into());
        let asked = bench.press_status();
        assert!(matches!(asked[1], Step::Show(refresh) if !refresh.is_full), "the page says that it is written");
        assert_eq!(asked[2], Step::Work(job.clone()), "whatever else runs");
        assert!(bench.view.taps().status[0].is_empty(), "while it is written there is nothing to tap");
        let steps = bench.worked(job, Ok(Made::Nothing), EVENING);
        let [Step::Write(_, index), Step::Read(path)] = steps.as_slice() else { panic!("the brief's file: {steps:?}") };
        assert!(Index::parse(index).entries[0].has_brief, "the article is marked");
        assert_eq!(path, KEPT_BRIEF, "and its brief is read");
        let text = "## Thesis\n\nIt holds.\n\n## Points\n\n- One.\n- Two.\n";
        let article = whole(&bench.picture, Waveform::Gc16, true);
        let shown = bench.loaded(KEPT_BRIEF, text);
        assert_eq!(shown.first(), Some(&article), "the brief takes the page's place");
        assert_eq!(bench.key(Key::Next)[1], article, "a turn past the brief's last page goes back to the article");
        let again = bench.tap(RIGHT);
        assert_eq!(again[1], Step::Read(KEPT_BRIEF.into()), "a brief that is kept is read, not asked for again");
        bench.loaded(KEPT_BRIEF, text);
        assert_eq!(bench.tap(LEFT)[1], article, "as does the way back");
        bench.tap(RIGHT);
        bench.loaded(KEPT_BRIEF, text);
        let [hide, back] = bench.view.taps().actions;
        let hidden = bench.press(&hide);
        assert!(
            matches!(&hidden[1], Step::Write(_, index) if index.contains("\thidden\n")),
            "the brief's foot hides the article as the article's does: {hidden:?}"
        );
        assert!(matches!(hidden[2], Step::Show(refresh) if !refresh.is_full && refresh.area.top > 1448 - TARGET));
        assert_eq!(bench.press(&back)[1], article, "and its other word leads back to the article");
        assert!(reading_of(&mut bench.view.screen).is_some_and(|reading| reading.brief.is_none()));

        let mut offered = Bench::offered();
        let [hide, back] = offered.view.taps().actions;
        let hidden = offered.press(&hide);
        assert!(matches!(&hidden[1], Step::Write(_, index) if index.contains("\thidden\n")), "{hidden:?}");
        assert_eq!(offered.press(&back)[1], article, "the page that offers a brief has the same foot");
        assert!(reading_of(&mut offered.view.screen).is_some_and(|reading| reading.brief.is_none()));
    }

    #[test]
    fn brief_that_ends_under_the_settings_is_there_after_them() {
        for (outcome, is_written) in [(Ok(Made::Nothing), true), (Err("OpenAI answered 401."), false)] {
            let mut bench = Bench::offered();
            bench.press_status();
            bench.open_settings();
            let steps = bench.worked(Job::Brief(PATH.into()), outcome, EVENING);
            assert!(!steps.iter().any(|step| matches!(step, Step::Show(_) | Step::Read(_))), "{steps:?}");
            let left = bench.tap(LEFT);
            assert_eq!(left.contains(&Step::Read(KEPT_BRIEF.into())), is_written, "the brief, or why there is none");
            let Some(Act::Run(again)) = bench.view.offers.first() else { continue };
            assert_eq!((again, is_written), (&Job::Brief(PATH.into()), false));
        }
    }

    #[test]
    fn turn_past_an_articles_end_is_the_front_page() {
        let mut bench = Bench::new();
        bench.listed(&[PATH.into()]);
        let file = "---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 9\n---\n\nOne page of it.\n";
        bench.loaded(PATH, file);
        bench.choose(&Act::Read(0));
        bench.loaded(PATH, file);
        let past = bench.key(Key::Next);
        let Step::Write(path, index) = &past[1] else { panic!("the index is kept: {past:?}") };
        assert_eq!((path.as_str(), Index::parse(index).entries[0].progress), (library::INDEX, Progress::Read));
        assert_eq!(past[2], whole(&bench.picture, Waveform::Gc16, true), "past the last page lies the front page");
    }

    #[test]
    fn brief_that_fails_says_why() {
        let mut bench = Bench::offered();
        let job = Job::Brief(PATH.into());
        bench.press_status();
        let steps = bench.worked(job.clone(), Err("OpenAI answered 401."), EVENING);
        assert!(matches!(steps.as_slice(), [Step::Show(_)]), "the page says why there is none: {steps:?}");
        let again = bench.press_status();
        assert_eq!(again[2], Step::Work(job.clone()), "and offers another try");

        let mut asleep = Bench::offered();
        asleep.press_status();
        let slept = asleep.press_power(EVENING, 0);
        assert_eq!(slept.last(), Some(&Step::Log("sleep once the network is quiet".into())));
        asleep.worked(job, Ok(Made::Nothing), EVENING + 30);
        let steps = asleep.feed(Happening::Quiet, EVENING + 31, 0);
        assert_eq!(steps.last(), Some(&Step::Suspend), "once Wi-Fi is down too the Kindle sleeps");
    }

    #[test]
    fn kept_briefs_mark_their_articles() {
        let mut bench = Bench::new();
        bench.listed(&[KEPT_BRIEF.into(), PATH.into()]);
        let steps =
            bench.loaded(PATH, "---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 9\n---\n\nText.\n");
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
        let mut bench = Bench::with_library(60);
        bench.key(Key::Next);
        bench.press_power(EVENING, 0);
        let steps = bench.feed(Happening::Woke, MORNING - 1, 0);
        assert_eq!(
            steps,
            [Step::Log("edition due".into()), FETCH],
            "the alarm's wake, which the system's clock may tell a second early, fetches and shows nothing"
        );
        let tap = Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }));
        assert_eq!(bench.feed(Happening::Request(tap), MORNING, 0), [], "the sleep screen takes no tap");
        let came = bench.come_in(61);
        assert!(matches!(came.as_slice(), [Step::Write(path, _)] if path == library::INDEX), "nor shows what comes");
        let steps = bench.feed(FETCHED, MORNING + 40, 0);
        assert_eq!(steps, [Step::Read(edition::FEEDS.into()), Step::Read(edition::LAST.into())]);
        let edition = Edition { fetched: MORNING, kept: 1, ..Edition::default() }.write();
        bench.loaded(edition::LAST, &edition);
        let steps = bench.feed(Happening::Quiet, MORNING + 41, 0);
        let next = MORNING + 86_400;
        let slept = [Step::Log(format!("sleep, alarm {next}")), Step::Alarm(next), Step::Suspend];
        assert_eq!(steps, slept, "and the Kindle sleeps again, until the next edition");
        let woken = bench.feed(Happening::Woke, MORNING + 3600, 0);
        assert_eq!(woken.last(), Some(&Step::ReadSupply), "a wake after it finds the edition in and fetches nothing");
        let new = bench.labels().iter().position(|label| label.ends_with("-60.md")).expect("it is listed");
        assert!(bench.view.rows().iter().any(|(_, row)| *row == new), "and shows the page that holds it");
    }

    #[test]
    fn edition_comes_while_the_kindle_is_awake() {
        let mut bench = Bench::new();
        bench.feed(Happening::Started, EVENING, 0);
        let early = Now { wall: Stamp { seconds: MORNING - 5, micros: 0 }, up: 0 };
        assert_eq!(bench.view.tick_in(&early), 5 * MILLISECONDS, "its time comes before the idle time's end");
        bench.view.run(Job::Models);
        assert_eq!(bench.feed(Happening::Tick, MORNING, 1), [FETCH], "at its time it is fetched, whatever else runs");
        assert_eq!(bench.feed(Happening::Tick, MORNING, 2), [], "once");
    }

    #[test]
    fn missed_edition_is_fetched_at_the_next_wake() {
        let mut bench = Bench::new();
        bench.listed(&[]);
        bench.press_power(EVENING, 0);
        bench.feed(Happening::Woke, MORNING, 0);
        let woken = bench.press_power(MORNING + 5, 0);
        assert_eq!(woken[0], Step::Log("wake".into()), "the power key ends the wait under the sleep screen");
        bench.worked(EDITION, Err("No Wi-Fi network in reach."), MORNING + 40);
        let quiet = bench.feed(Happening::Quiet, MORNING + 41, 0);
        assert!(!quiet.contains(&Step::Suspend), "a fetch that ends while the reader reads sends nothing to sleep");
        let slept = bench.press_power(MORNING + 60, 0);
        assert_eq!(slept.last(), Some(&Step::Suspend));
        let woken = bench.feed(Happening::Woke, MORNING + 120, 0);
        assert_eq!(woken.last(), Some(&FETCH), "a fetch that reached no network leaves the edition due");
        let slept = bench.press_power(MORNING + 130, 0);
        let waits = Step::Log("sleep once the network is quiet".into());
        assert_eq!(slept.last(), Some(&waits), "a fetch that runs is waited for");
    }

    #[test]
    fn session_is_reached_by_what_comes_from_outside() {
        for reached in [power_key(EVENING, 1), Happening::Answered, Happening::FetchAsked, Happening::Leaving] {
            assert!(reached.is_from_outside(), "{reached:?}");
        }
        for own in [Happening::Tick, Happening::Woke, Happening::Told, FETCHED, Happening::Quiet] {
            assert!(!own.is_from_outside(), "{own:?}");
        }
    }

    #[test]
    fn work_that_was_asked_for_since_keeps_the_network() {
        let mut bench = Bench::offered();
        bench.feed(Happening::FetchAsked, EVENING, 0);
        bench.feed(FETCHED, EVENING, 0);
        bench.press_status();
        bench.feed(Happening::Quiet, EVENING, 0);
        let slept = bench.press_power(EVENING, 0);
        assert!(!slept.contains(&Step::Suspend), "the quiet that was told is that before the brief");
    }

    #[test]
    fn fetch_leaves_the_article_that_is_read() {
        let mut bench = Bench::reading();
        bench.tap((900, 700));
        let files = [String::from("library/aeon/2026-12-15-b.md"), String::from(PATH)];
        assert_eq!(bench.listed(&files), [Step::Read(files[0].clone())]);
        let newer = "---\ntitle: Newer\nsource: aeon\npublished: 2026-12-15\nwords: 9\n---\n\nText.\n";
        let steps = bench.loaded(&files[0], newer);
        let [Step::Write(path, index)] = steps.as_slice() else { panic!("an open article stays: {steps:?}") };
        let entries = Index::parse(index).entries;
        assert_eq!((path.as_str(), entries[0].progress), (library::INDEX, Progress::Unread), "the newer stands first");
        assert_ne!(entries[1].progress, Progress::Unread, "and the open one keeps its own progress behind it");
        let left = bench.tap(LEFT);
        assert!(!left.iter().any(|step| matches!(step, Step::Write(..))), "which is not written twice: {left:?}");
        assert_eq!(bench.status(), "1 new", "the page is as it was left");

        let (mut bench, _) = Bench::with_article("");
        assert_eq!(bench.listed(&[PATH.into()]), [], "a library that has not changed writes and repaints nothing");
        assert_eq!(bench.listed(&[]).len(), 2, "a front page whose article is gone is shown anew");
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
        let steps = bench.feed(Happening::Quiet, MORNING + 40, idle + 30);
        assert_eq!(steps.last(), Some(&Step::Suspend), "and tries to sleep again");
        bench.feed(Happening::Refused, MORNING + 40, 2 * idle);

        let woken = [Step::Log("wake".into()), Step::Light(power::BOOT_LIGHT), shown, Step::ReadSupply, FETCH];
        assert_eq!(bench.press_power(MORNING + 90, 2 * idle), woken, "the power key ends the doze");
    }

    #[test]
    fn fetch_asked_for_in_a_doze_is_waited_for() {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        let mut bench = Bench::new();
        bench.press_power(EVENING, 0);
        bench.feed(Happening::Refused, EVENING, 10);
        assert_eq!(bench.feed(Happening::FetchAsked, EVENING, 20), [FETCH], "the sleep screen stays");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle + 10), [], "no suspend is tried beside it");
        bench.feed(FETCHED, EVENING, idle + 20);
        assert_eq!(bench.feed(Happening::Quiet, EVENING, idle + 20).last(), Some(&Step::Suspend), "but after it");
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
    fn fetch_keeps_awake_and_a_list_does_not() {
        let idle = power::IDLE_SECONDS * MILLISECONDS;
        let mut bench = Bench::new();
        assert_eq!(bench.feed(Happening::FetchAsked, EVENING, 0), [FETCH], "a fetch is started");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle), [], "the idle time does not sleep a fetch");
        bench.feed(FETCHED, EVENING, idle + 5);
        bench.feed(Happening::Quiet, EVENING, idle + 5);
        assert_eq!(
            bench.feed(Happening::Tick, EVENING, 2 * idle + 5),
            [Step::ReadSupply],
            "once it has ended the idle time counts again"
        );
        let (mut bench, ..) = Bench::at_archive(Source::HackerNews, NEWS, "");
        let (slept, order) = (bench.press_power(EVENING, 0), list(Source::HackerNews, true));
        assert_eq!(slept[0], Step::Stop(order.clone()), "the power key gives an open list up");
        assert_eq!(bench.feed(Happening::Quiet, EVENING, 0), [], "the quiet that was told is that before the list");
        bench.worked(Job::Fetch(order), Ok(Made::Nothing), EVENING);
        assert_eq!(bench.feed(Happening::Quiet, EVENING, 0).last(), Some(&Step::Suspend));
    }

    #[test]
    fn settings_open_change_and_are_left() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Theme));
        let chosen = bench.choose(&Act::Theme(Theme::Terminal));
        assert!(matches!(&chosen[1], Step::Write(path, file) if path == SETTINGS && file.contains("terminal")));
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
        let asked = bench.press_status();
        assert_eq!(asked[2], Step::Work(Job::Scan), "the page says what it waits for, then the scan starts");
        assert!(bench.view.taps().status[0].is_empty(), "one scan at a time");
        let seen = Made::Networks(vec![Seen { ssid: "Cafe".into(), level: -50, is_keyed: true }]);
        bench.worked(Job::Scan, Ok(seen.clone()), EVENING);
        assert_eq!(bench.page(), Some(&Page::Seen), "what it saw takes the page's place");
        assert!(bench.press_status().contains(&Step::Work(Job::Scan)), "from which another can be asked for");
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
        let early = press(&mut bench, keyboard::Key::Enter);
        assert!(!early.iter().any(|step| matches!(step, Step::Work(_))), "nothing is joined beside a scan: {early:?}");
        bench.worked(Job::Scan, Ok(seen), EVENING);
        let joined = press(&mut bench, keyboard::Key::Enter);
        let job = Job::Join(Network { ssid: "Cafe".into(), passphrase: "opensesame".into() });
        assert_eq!(joined[2], Step::Work(job.clone()), "but after it, with what was typed");
        bench.worked(job.clone(), Err("The network did not take the Kindle in."), EVENING);
        let known = |bench: &Bench| bench.view.facts(EVENING).networks.len();
        assert_eq!((bench.page(), known(&bench)), (Some(&Page::Wifi), 1), "one that refuses is not known");
        assert_eq!(bench.status(), "The network did not take the Kindle in.");
        let kept = bench.worked(job, Ok(Made::Nothing), EVENING);
        let both = "Home\tcorrect horse\nCafe\topensesame\n";
        assert_eq!(kept[0], Step::Write(wpa::SECRETS.into(), both.into()), "one that took the Kindle in is");
        assert_eq!(bench.status(), "2 networks known");
        bench.choose(&Act::Open(Page::Known("Home".into())));
        let forgot = bench.choose(&Act::Forget("Home".into()));
        assert_eq!(forgot[1], Step::Write(wpa::SECRETS.into(), "Cafe\topensesame\n".into()), "a forgotten one is gone");
        let strange = b"Home\tcorrect horse\nCaf\xE9\topensesame\n";
        bench.feed(Happening::Loaded { path: wpa::SECRETS, bytes: Some(strange) }, EVENING, 0);
        assert_eq!(known(&bench), 2, "a byte that is no text does not cost the others");
    }

    #[test]
    fn models_are_listed_and_chosen() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Briefs));
        bench.choose(&Act::Run(Job::Models));
        let models = Made::Models(vec!["gpt-7-luna".into(), "gpt-6.1-terra".into()]);
        bench.worked(Job::Models, Ok(models.clone()), EVENING);
        let chosen = bench.choose(&Act::Model("gpt-7-luna".into()));
        assert!(matches!(&chosen[1], Step::Write(_, file) if file.contains("model gpt-7-luna\n")));
        bench.choose(&Act::Run(Job::Models));
        bench.tap(LEFT);
        assert_eq!(bench.worked(Job::Models, Ok(models), EVENING), [], "a page that was left is not shown again");
        assert_eq!(bench.page(), Some(&Page::Root));
    }

    #[test]
    fn sources_show_what_a_fetch_brought() {
        let mut bench = Bench::in_settings();
        bench.choose(&Act::Open(Page::Sources));
        assert!(bench.press_network().contains(&FETCH));
        bench.feed(FETCHED, EVENING, 0);
        let edition = Edition { fetched: EVENING, kept: 3, failed: 1, closed: 0 }.write();
        let shown = bench.loaded(edition::LAST, &edition);
        assert!(matches!(shown.as_slice(), [Step::Show(_)]), "its end shows the page with what it brought: {shown:?}");
        bench.press_network();
        bench.worked(EDITION, Err("No Wi-Fi network in reach."), EVENING);
        bench.loaded(edition::LAST, &edition);
        assert_eq!(bench.network(), "No Wi-Fi network in reach.", "the menu tells why it brought nothing");
        bench.choose(&Act::Browse(Filter { standing: Standing::Any, source: Some(Source::Aeon) }));
        assert_eq!(bench.status(), "0 articles, Aeon");
        bench.tap(LEFT);
        assert_eq!(bench.page(), Some(&Page::Sources), "a step back leads to the source");
        bench.tap(LEFT);
        bench.choose(&Act::Open(Page::Theme));
        assert_eq!(bench.loaded(edition::LAST, &edition), [], "a page that tells nothing of it stays");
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
        assert!(matches!(&set[3], Step::Write(path, file) if path == SETTINGS && file.contains("light 1023\n")));
        let dragged = bench.swipe((slider.left, slider.top + 50), (1071, panel.size.top + 20));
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
    fn menu_comes_and_goes_with_what_has_changed_below_it() {
        let mut bench = Bench::in_settings();
        for (percent, place) in [(99, TOP), (9, (500, 1300))] {
            let battery = format!("POWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_CAPACITY={percent}\n");
            assert_eq!(bench.feed(Happening::Supply { battery: &battery, cable: "0" }, EVENING, 0), []);
            let (before, open) = (bench.picture.clone(), bench.view.panel);
            let steps = bench.tap(place);
            let Step::Show(refresh) = &steps[1] else { panic!("the menu comes or goes: {steps:?}") };
            let (menu, changed) = (bench.view.panel.or(open), bench.picture.changed(&before));
            assert!(menu.is_some_and(|menu| menu.area.bottom() < changed.bottom()), "the battery's row lies below it");
            assert_eq!(refresh.area.join(&changed), refresh.area, "the panel shows all that is painted");
        }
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
