use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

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
    /// A file's text, as asked for; empty where it is not there.
    Loaded { path: &'a str, text: &'a str },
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
}

/// The interface: what is on the screen, and what each happening makes of it.
pub struct View {
    settings: Settings,
    look: Look,
    patterns: Patterns,
    index: Index,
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
}

impl View {
    pub fn new(setup: &Setup, width: i32) -> Self {
        let settings = Settings::parse(setup.settings);
        Self {
            look: themes::look(settings.theme, settings.size),
            settings,
            patterns: Patterns::parse(setup.patterns, setup.exceptions),
            index: Index::parse(setup.index),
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
                vec![Step::List, Step::ReadSupply]
            }
            Happening::Listed(files) => {
                self.index.keep(files);
                let missing = self.index.missing(files);
                self.awaiting = Awaiting::Entries(missing.len());
                match missing.is_empty() {
                    true => self.indexed(now, picture, fonts),
                    false => missing.into_iter().map(|path| Step::Read(path.into())).collect(),
                }
            }
            Happening::Loaded { path, text } => match core::mem::replace(&mut self.awaiting, Awaiting::Nothing) {
                Awaiting::Entries(left) => {
                    self.index.add(Entry::of_file(path, text).unwrap_or_else(|| Entry {
                        path: path.into(),
                        title: path.into(),
                        ..Entry::default()
                    }));
                    self.awaiting = Awaiting::Entries(left.saturating_sub(1));
                    if left > 1 { Vec::new() } else { self.indexed(now, picture, fonts) }
                }
                Awaiting::Article(at) => self.open(at, text, picture, fonts),
                Awaiting::Nothing => Vec::new(),
            },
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
                (Some(_), Some(alarm)) if now.wall.seconds >= alarm => self.wake(now, picture, fonts),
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
                self.wake(now, picture, fonts)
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
                Vec::new()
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

    /// The index is whole: keeps it and shows the front page.
    fn indexed(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.awaiting = Awaiting::Nothing;
        self.paint(now, picture, fonts);
        vec![Step::Write(library::INDEX.into(), self.index.write()), self.full(picture)]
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

    /// The step that shows a new screen: every pixel driven, which clears the traces of the pages before.
    fn full(&mut self, picture: &Picture) -> Step {
        self.turns = 0;
        Step::Show(Refresh { area: picture.area(), waveform: Waveform::Gc16, is_full: true })
    }

    /// The step that shows a page turn.
    fn turn(&mut self, picture: &Picture) -> Step {
        self.turns += 1;
        match self.turns >= FULL_EVERY {
            true => self.full(picture),
            false => Step::Show(Refresh { area: picture.area(), waveform: self.look.turn, is_full: false }),
        }
    }

    fn take(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        if self.dozing_from.is_some() {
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
                self.awaiting = Awaiting::Article(*entry);
                return vec![Step::Read(self.index.entries[*entry].path.clone())];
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

    /// Lays out the article whose file has come and shows it where the reader left it.
    fn open(&mut self, at: usize, file: &str, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let Some(entry) = self.index.entries.get(at) else { return Vec::new() };
        let body: String = library::split(file).map_or("", |(_, body)| body).into();
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        let layout = Layout::new(&mut canvas, entry, &body, Some(&self.patterns));
        let page = match entry.progress {
            Progress::Begun(position, _) => layout.page_of(position),
            Progress::Unread | Progress::Read => 0,
        };
        let painted = layout.paint(&mut canvas, page, false);
        self.screen = Screen::Article(Box::new(Reading { at, layout, page, has_bar: false, painted, body }));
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
        reading.layout = Layout::new(&mut canvas, &self.index.entries[reading.at], &reading.body, Some(&self.patterns));
        reading.page = reading.layout.page_of(position);
        reading.painted = reading.layout.paint(&mut canvas, reading.page, reading.has_bar);
        vec![Step::Write(session::SETTINGS.into(), self.settings.write()), self.full(picture)]
    }

    /// Shows the screen the Kindle went to sleep on, and tells whether the edition's time has come.
    fn wake(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.dozing_from = None;
        self.idle_from = now.up;
        self.tracker = Tracker::new(self.width);
        let is_edition_due = self.alarm.take().is_some_and(|alarm| now.wall.seconds >= alarm);
        self.paint(now, picture, fonts);
        let mut steps = vec![Step::Log("wake".into()), Step::Light(self.light), self.full(picture), Step::ReadSupply];
        if is_edition_due {
            steps.push(Step::Log("edition due".into()));
        }
        steps
    }

    /// Shows the sleep screen and suspends with the alarm set for the next edition.
    fn sleep(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let (hour, minute) = power::EDITION;
        let alarm = self.settings.zone().next(now.wall.seconds, hour, minute);
        self.alarm = Some(alarm);
        let mut canvas = Canvas { picture, fonts, look: &self.look };
        (self.look.art)(&mut canvas);
        let mut steps = self.kept();
        steps.extend([
            Step::Log(format!("sleep, alarm {alarm}")),
            self.full(picture),
            Step::Light(0),
            Step::Alarm(alarm),
            Step::Suspend,
        ]);
        steps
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

    struct Bench {
        view: View,
        picture: Picture,
        fonts: Fonts,
    }

    impl Bench {
        fn new() -> Self {
            let setup = Setup { settings: "", index: "", patterns: "", exceptions: "" };
            Self { view: View::new(&setup, 1072), picture: Picture::new(1072, 1448, WHITE), fonts: Fonts::default() }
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

        /// A library of one article of 300 paragraphs, more than ten pages, indexed and shown on the front page.
        fn with_article() -> (Self, String) {
            let mut bench = Self::new();
            let body: String = (0..300).map(|number| format!("Paragraph {number} of the piece.\n\n")).collect();
            let file = format!("---\ntitle: A Piece\nsource: aeon\npublished: 2026-12-14\nwords: 200\n---\n\n{body}");
            let files = [String::from(PATH)];
            assert_eq!(
                bench.feed(Happening::Listed(&files), EVENING, 0),
                [Step::Read(PATH.into())],
                "the article the index lacks"
            );
            let steps = bench.feed(Happening::Loaded { path: PATH, text: &file }, EVENING, 0);
            assert!(
                matches!(steps.as_slice(), [Step::Write(path, index), Step::Show(_)] if path == library::INDEX && index.contains("A Piece"))
            );
            (bench, file)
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
    }

    #[test]
    fn article_opens_turns_and_is_left() {
        let (mut bench, file) = Bench::with_article();
        assert_eq!(
            bench.tap(500, 200),
            [Step::Log("tap 500 200".into()), Step::Read(PATH.into()), Step::ReadSupply],
            "a tap on its line asks for the article"
        );
        let opened = bench.feed(Happening::Loaded { path: PATH, text: &file }, EVENING, 0);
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
    fn sixth_turn_is_a_full_refresh() {
        let (mut bench, file) = Bench::with_article();
        bench.tap(500, 200);
        bench.feed(Happening::Loaded { path: PATH, text: &file }, EVENING, 0);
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
        let (mut bench, file) = Bench::with_article();
        bench.tap(500, 200);
        bench.feed(Happening::Loaded { path: PATH, text: &file }, EVENING, 0);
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
            Step::Log(format!("sleep, alarm {MORNING}")),
            shown.clone(),
            Step::Light(0),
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
        let steps = bench.feed(Happening::Woke, MORNING, 0);
        assert_eq!(steps.last(), Some(&Step::Log("edition due".into())), "the alarm's wake brings the edition");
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
        assert_eq!(steps.last(), Some(&Step::Log("edition due".into())), "at the alarm's time it wakes by itself");

        bench.press_power(MORNING + 60, 2 * idle);
        bench.feed(Happening::Refused, MORNING + 60, 2 * idle);
        let woken = [Step::Log("wake".into()), Step::Light(power::BOOT_LIGHT), shown, Step::ReadSupply];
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
        assert_eq!(bench.feed(Happening::Fetched, EVENING, idle + 5), [], "the fetch ends");
        assert_eq!(
            bench.feed(Happening::Tick, EVENING, 2 * idle + 5),
            [Step::ReadSupply],
            "and the idle time counts again"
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
