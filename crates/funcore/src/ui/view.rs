use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::codec::png;
use crate::domain::edition::{self, Edition};
use crate::domain::library::{self, Entry, Index, Progress};
use crate::domain::power::{self, Supply};
use crate::domain::settings::{SIZES, Settings};
use crate::gfx::face::Fonts;
use crate::gfx::picture::Picture;
use crate::gfx::{Refresh, Waveform};
use crate::input::evdev::Event;
use crate::input::keys::{Key, Stroke};
use crate::input::touch::{Gesture, Point, Tracker, Way};
use crate::input::{Device, Input};
use crate::session::{self, Ending};
use crate::text::hyphen::Patterns;
use crate::ui::elements::Canvas;
use crate::ui::look::Look;
use crate::ui::screens::article::{Button, Layout, Painted};
use crate::ui::screens::front::{self, Front};
use crate::ui::{notice, themes};

const MILLISECONDS: u64 = 1000;
/// The partial page turns after which a full refresh clears their traces: KOReader's default.
const FULL_EVERY: u32 = 6;
/// The field of an article's front matter that names its lead image.
const IMAGE: &str = "image";
/// A wake this many seconds before the alarm's time is the alarm's: the clock that wakes the Kindle and the system's count whole seconds and stand up to one apart (measured: a wake in the second before).
const ALARM_SLACK: i64 = 1;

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
    /// The fetch the interface started is over.
    Fetched,
    /// The battery's and the charger's files, as asked for.
    Supply { battery: &'a str, cable: &'a str },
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
    /// Start a fetch beside the interface; `Fetched` tells its end.
    Fetch,
    End(Ending),
}

/// An article being read.
struct Reading {
    /// The article's place in the index.
    at: usize,
    layout: Layout,
    page: usize,
    has_bar: bool,
    painted: Painted,
    body: String,
    /// The lead picture as it is kept, for the layout of another text size.
    lead: Option<Picture>,
}

enum Screen {
    Front,
    Article(Box<Reading>),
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
}

/// The interface: what is on the screen, and what each happening makes of it.
pub struct View {
    settings: Settings,
    look: Look,
    patterns: Patterns,
    index: Index,
    edition: Edition,
    screen: Screen,
    /// The front page's page, what it last painted, and the article that was last opened.
    list_page: usize,
    front: Option<Front>,
    current: Option<usize>,
    awaiting: Awaiting,
    is_fetching: bool,
    /// The partial page turns since the last full refresh.
    turns: u32,
    width: i32,
    tracker: Tracker,
    light: u16,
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
    /// Whether the Kindle keeps its sleep screen awake until the fetch that runs is over.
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
            edition: Edition::parse(setup.edition),
            screen: Screen::Front,
            list_page: 0,
            front: None,
            current: None,
            awaiting: Awaiting::Nothing,
            is_fetching: false,
            turns: 0,
            width,
            tracker: Tracker::new(width),
            light: power::BOOT_LIGHT,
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
                let mut steps = vec![Step::List, Step::ReadSupply];
                steps.extend(self.due(now));
                steps
            }
            Happening::Listed(files) => {
                let known = self.index.entries.len();
                self.reindex(|index| index.keep(files));
                let is_changed = self.index.entries.len() != known;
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
                    Some(Stroke::Pressed(key)) => self.take(Input::Key(key), now, picture, fonts),
                    Some(Stroke::Released(_)) | None => Vec::new(),
                }
            }
            Happening::Request(input) => self.take(input, now, picture, fonts),
            Happening::Tick if self.tick_in(now) > 0 => Vec::new(),
            Happening::Tick => match (self.dozing_from, self.alarm) {
                (Some(_), Some(alarm)) if now.wall.seconds >= alarm => self.deliver(),
                (Some(_), _) => vec![Step::Suspend],
                // A fetch keeps the Kindle awake.
                (None, _) if self.is_fetching => {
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
            Happening::FetchAsked if self.is_fetching => vec![Step::Log("a fetch runs already".into())],
            Happening::FetchAsked => {
                self.is_fetching = true;
                vec![Step::Fetch]
            }
            Happening::Fetched => {
                (self.is_fetching, self.idle_from) = (false, now.up);
                vec![Step::Read(edition::LAST.into()), Step::List]
            }
            Happening::Supply { battery, cable } => {
                let is_sleep_due = core::mem::take(&mut self.is_sleep_due);
                match Supply::parse(battery, cable) {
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
        match (&mut self.screen, place(&self.index, open)) {
            (Screen::Article(reading), Some(at)) => reading.at = at,
            (screen, _) => *screen = Screen::Front,
        }
    }

    /// The index is whole: keeps it, and shows the front page where that is the screen and it has changed.
    fn indexed(&mut self, is_changed: bool, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.awaiting = Awaiting::Nothing;
        let mut steps = vec![Step::Write(library::INDEX.into(), self.index.write())];
        let is_shown = matches!(self.screen, Screen::Front) && self.dozing_from.is_none();
        if core::mem::take(&mut self.is_delivering) {
            steps.extend(self.rest(now));
        } else if is_shown && (is_changed || self.front.is_none()) {
            self.paint(now, picture, fonts);
            steps.push(self.full(picture));
        }
        steps
    }

    /// The step that starts a fetch where the edition's time has come since the last one and none runs.
    fn due(&mut self, now: &Now) -> Option<Step> {
        let is_due = self.edition.is_due(&self.settings.zone(), now.wall.seconds, power::EDITION);
        (is_due && !core::mem::replace(&mut self.is_fetching, true)).then_some(Step::Fetch)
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
            Screen::Article(reading) => {
                reading.painted = reading.layout.paint(&mut canvas, reading.page, reading.has_bar)
            }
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
        let has_picture = matches!(&self.screen, Screen::Article(reading) if reading.painted.has_picture);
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
        steps.extend(match &self.screen {
            Screen::Front => self.on_front(input, now, picture, fonts),
            Screen::Article(_) => self.on_article(input, now, picture, fonts),
        });
        steps.push(Step::ReadSupply);
        steps
    }

    fn on_front(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let pages = self.front.as_ref().map_or(1, |front| front.pages);
        let page = match input {
            Input::Gesture(Gesture::Tap(at)) => {
                let rows = self.front.iter().flat_map(|front| &front.rows);
                let Some((_, entry)) = rows.into_iter().find(|(area, _)| contains(area, at)) else { return Vec::new() };
                let Some(path) = self.index.entries.get(*entry).map(|entry| entry.path.clone()) else {
                    return Vec::new();
                };
                self.awaiting = Awaiting::Article(*entry);
                return vec![Step::Read(path)];
            }
            Input::Key(Key::Next) => self.list_page + 1,
            Input::Key(Key::Previous) => self.list_page.saturating_sub(1),
            Input::Gesture(swipe) if swipe.way() == Some(Way::Left) => self.list_page + 1,
            Input::Gesture(swipe) if swipe.way() == Some(Way::Right) => self.list_page.saturating_sub(1),
            _ => return Vec::new(),
        };
        if page >= pages || page == self.list_page {
            return Vec::new();
        }
        self.list_page = page;
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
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
        let layout = Layout::new(&mut canvas, entry, &body, Some(&self.patterns), lead.as_ref());
        let page = match entry.progress {
            Progress::Begun(position, _) => layout.page_of(position),
            Progress::Unread | Progress::Read => 0,
        };
        let painted = layout.paint(&mut canvas, page, false);
        self.screen = Screen::Article(Box::new(Reading { at, layout, page, has_bar: false, painted, body, lead }));
        self.current = Some(at);
        self.arrived();
        vec![self.full(picture)]
    }

    /// Notes how far the article is read: begun at its page, or read once its last page has shown.
    fn arrived(&mut self) {
        let Screen::Article(reading) = &self.screen else { return };
        let (pages, entry) = (reading.layout.pages(), &mut self.index.entries[reading.at]);
        if reading.page + 1 >= pages {
            entry.progress = Progress::Read;
        } else if entry.progress != Progress::Read {
            let far = (reading.page * 100 / pages) as u8;
            entry.progress = Progress::Begun(reading.layout.position_of(reading.page), far);
        }
    }

    /// The step that keeps the index where an article is open, whose progress it holds.
    fn kept(&self) -> Vec<Step> {
        match self.screen {
            Screen::Article(_) => vec![Step::Write(library::INDEX.into(), self.index.write())],
            Screen::Front => Vec::new(),
        }
    }

    fn on_article(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Screen::Article(reading) = &mut self.screen else { return Vec::new() };
        let pages = reading.layout.pages();
        let button =
            |at: Point| reading.painted.buttons.iter().find(|(area, _)| contains(area, at)).map(|(_, button)| *button);
        let is_closed = |at: Point| reading.painted.close.as_ref().is_some_and(|area| contains(area, at));
        let page = match input {
            Input::Gesture(Gesture::Tap(at)) if reading.has_bar => match button(at) {
                Some(Button::Back) => return self.leave(now, picture, fonts),
                Some(Button::Size) => return self.resize(picture, fonts),
                None => {
                    reading.has_bar = false;
                    reading.page
                }
            },
            Input::Gesture(Gesture::Tap(at)) if is_closed(at) => return self.leave(now, picture, fonts),
            Input::Gesture(Gesture::Tap(at)) if at.y < reading.painted.top => {
                reading.has_bar = true;
                reading.page
            }
            Input::Gesture(Gesture::Tap(at)) if at.x < self.width / 3 => reading.page.saturating_sub(1),
            Input::Gesture(Gesture::Tap(_)) | Input::Key(Key::Next) => reading.page + 1,
            Input::Key(Key::Previous) => reading.page.saturating_sub(1),
            Input::Gesture(swipe) => match swipe.way() {
                Some(Way::Left) => reading.page + 1,
                Some(Way::Right) => reading.page.saturating_sub(1),
                Some(Way::Up) => return self.leave(now, picture, fonts),
                _ => return Vec::new(),
            },
            Input::Key(Key::Power) => return Vec::new(),
        };
        let is_turn = page != reading.page;
        if page >= pages || (!is_turn && !matches!(input, Input::Gesture(Gesture::Tap(_)))) {
            return Vec::new();
        }
        reading.has_bar &= !is_turn;
        reading.page = page;
        self.arrived();
        self.paint(now, picture, fonts);
        vec![self.turn(picture)]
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
        let position = reading.layout.position_of(reading.page);
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let entry = &self.index.entries[reading.at];
        reading.layout = Layout::new(&mut canvas, entry, &reading.body, Some(&self.patterns), reading.lead.as_ref());
        reading.page = reading.layout.page_of(position);
        reading.painted = reading.layout.paint(&mut canvas, reading.page, reading.has_bar);
        vec![Step::Write(session::SETTINGS.into(), self.settings.write()), self.full(picture)]
    }

    /// Shows the screen the Kindle went to sleep on, and fetches where the edition's time has passed without a fetch.
    fn wake(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        (self.dozing_from, self.is_delivering, self.alarm) = (None, false, None);
        self.idle_from = now.up;
        self.tracker = Tracker::new(self.width);
        self.paint(now, picture, fonts);
        let mut steps = vec![Step::Log("wake".into()), Step::Light(self.light), self.full(picture), Step::ReadSupply];
        steps.extend(self.due(now));
        steps
    }

    /// The edition's time has come under the sleep screen: the screen stays, and the fetch's end sends the Kindle back to sleep.
    fn deliver(&mut self) -> Vec<Step> {
        (self.dozing_from, self.is_delivering, self.alarm) = (None, true, None);
        let mut steps = vec![Step::Log("edition due".into())];
        steps.extend((!core::mem::replace(&mut self.is_fetching, true)).then_some(Step::Fetch));
        steps
    }

    /// Shows the sleep screen and puts the Kindle to rest.
    fn sleep(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        (self.look.art)(&mut canvas);
        let mut steps = self.kept();
        steps.extend([self.full(picture), Step::Light(0)]);
        steps.extend(self.rest(now));
        steps
    }

    /// The steps that suspend the Kindle under its sleep screen with the alarm set for the next edition; a fetch that runs is waited for.
    fn rest(&mut self, now: &Now) -> Vec<Step> {
        if self.is_fetching {
            self.is_delivering = true;
            return vec![Step::Log("sleep after the fetch".into())];
        }
        let (hour, minute) = power::EDITION;
        let alarm = self.settings.zone().next(now.wall.seconds, hour, minute);
        self.alarm = Some(alarm);
        vec![Step::Log(format!("sleep, alarm {alarm}")), Step::Alarm(alarm), Step::Suspend]
    }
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

        fn tap(&mut self, x: i32, y: i32) -> Vec<Step> {
            self.feed(Happening::Request(Input::Gesture(Gesture::Tap(Point { x, y }))), EVENING, 0)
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
            [Step::List, Step::ReadSupply],
            "the library is asked for"
        );
        let steps = bench.feed(Happening::Listed(&[]), EVENING, 0);
        let shown = whole(&bench.picture, Waveform::Gc16, true);
        assert_eq!(
            steps,
            [Step::Write(library::INDEX.into(), String::new()), shown],
            "an empty library shows an empty front page"
        );
        let mut late = Bench::fetched(EVENING - 86_400);
        assert_eq!(
            late.feed(Happening::Started, EVENING, 0),
            [Step::List, Step::ReadSupply, Step::Fetch],
            "an edition that is due is fetched"
        );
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
    fn bar_goes_back_and_changes_the_size() {
        let mut bench = Bench::reading();
        assert_eq!(bench.tap(500, 40).len(), 3, "a tap in the top band shows the bar");
        let sized = bench.tap(600, 60);
        assert!(
            matches!(&sized[1], Step::Write(path, settings) if path == session::SETTINGS && settings.contains("size 2")),
            "the second button sets the next size and keeps it"
        );
        let back = bench.tap(200, 60);
        assert!(matches!(&back[1], Step::Write(path, _) if path == library::INDEX), "the first goes back");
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
            [Step::Log("edition due".into()), Step::Fetch],
            "the alarm's wake, which the system's clock may tell a second early, fetches and shows nothing"
        );
        let tap = Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }));
        assert_eq!(bench.feed(Happening::Request(tap), MORNING, 0), [], "the sleep screen takes no tap");
        let steps = bench.feed(Happening::Fetched, MORNING + 40, 0);
        assert_eq!(steps, [Step::Read(edition::LAST.into()), Step::List], "the fetch's end asks what it brought");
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
        bench.feed(Happening::Fetched, MORNING + 40, 0);
        let last = Edition { fetched: EVENING, ..Edition::default() }.write();
        bench.feed(Happening::Loaded { path: edition::LAST, bytes: last.as_bytes() }, MORNING + 40, 0);
        let steps = bench.feed(Happening::Listed(&[]), MORNING + 40, 0);
        assert_eq!(steps.len(), 1, "a fetch that ends while the reader reads sends nothing to sleep");
        let slept = bench.press_power(MORNING + 60, 0);
        assert_eq!(slept.last(), Some(&Step::Suspend));
        let woken = bench.feed(Happening::Woke, MORNING + 120, 0);
        assert_eq!(woken.last(), Some(&Step::Fetch), "a fetch that reached no network leaves the edition due");
        let slept = bench.press_power(MORNING + 130, 0);
        assert_eq!(slept.last(), Some(&Step::Log("sleep after the fetch".into())), "a fetch that runs is waited for");
    }

    #[test]
    fn fetch_brings_articles_to_the_front_page() {
        let mut bench = Bench::reading();
        bench.tap(900, 700);
        bench.feed(Happening::Fetched, EVENING, 0);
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
        bench.feed(Happening::Fetched, EVENING, 0);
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
        assert_eq!(steps, [Step::Log("edition due".into()), Step::Fetch], "at the alarm's time it fetches by itself");
        bench.feed(Happening::Fetched, MORNING + 40, idle + 30);
        let steps = bench.feed(Happening::Listed(&[]), MORNING + 40, idle + 30);
        assert_eq!(steps.last(), Some(&Step::Suspend), "and tries to sleep again");
        bench.feed(Happening::Refused, MORNING + 40, 2 * idle);

        let woken = [Step::Log("wake".into()), Step::Light(power::BOOT_LIGHT), shown, Step::ReadSupply, Step::Fetch];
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
        assert_eq!(bench.feed(Happening::FetchAsked, EVENING, 0), [Step::Fetch], "a fetch is started");
        let again = bench.feed(Happening::FetchAsked, EVENING, 1);
        assert_eq!(again, [Step::Log("a fetch runs already".into())], "a second is not, while the first runs");
        assert_eq!(bench.feed(Happening::Tick, EVENING, idle), [], "the idle time does not sleep a fetch");
        bench.feed(Happening::Fetched, EVENING, idle + 5);
        assert_eq!(
            bench.feed(Happening::Tick, EVENING, 2 * idle + 5),
            [Step::ReadSupply],
            "once it has ended the idle time counts again"
        );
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
