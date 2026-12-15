use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::base::time::Zone;
use crate::domain::power::{self, Supply};
use crate::gfx::Refresh;
use crate::gfx::face::Fonts;
use crate::gfx::picture::Picture;
use crate::input::evdev::Event;
use crate::input::keys::{Key, Stroke};
use crate::input::touch::Tracker;
use crate::input::{Device, Input};
use crate::session::Ending;
use crate::ui::{notice, specimen};

const MILLISECONDS: u64 = 1000;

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
    /// The battery's and the charger's files, as asked for.
    Supply { battery: &'a str, cable: &'a str },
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
    End(Ending),
}

/// The interface: what is on the screen, and what each happening makes of it.
pub struct View {
    zone: Zone,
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
    pub fn new(zone: Zone, width: i32) -> Self {
        let tracker = Tracker::new(width);
        Self {
            zone,
            width,
            tracker,
            light: power::BOOT_LIGHT,
            idle_from: 0,
            is_sleep_due: false,
            woke: None,
            is_power_down: false,
            alarm: None,
            dozing_from: None,
        }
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
                vec![Step::Show(specimen::paint(picture, fonts)), Step::ReadSupply]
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
                (Some(_), Some(alarm)) if now.wall.seconds >= alarm => self.wake(now, picture, fonts),
                (Some(_), _) => vec![Step::Suspend],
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
            Happening::Supply { battery, cable } => {
                let is_sleep_due = core::mem::take(&mut self.is_sleep_due);
                match Supply::parse(battery, cable) {
                    Some(supply) if supply.is_spent() => {
                        let shown = notice::paint(picture, fonts, &["The battery is empty.", "Charge the Kindle."]);
                        vec![Step::Log("battery spent".into()), Step::Show(shown), Step::End(Ending::Poweroff)]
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

    fn take(&mut self, input: Input, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        match (input, self.dozing_from) {
            (Input::Key(Key::Power), Some(_)) => self.wake(now, picture, fonts),
            (_, Some(_)) => Vec::new(),
            (Input::Key(Key::Power), None) => self.sleep(now, picture, fonts),
            (input, None) => {
                self.idle_from = now.up;
                vec![Step::Log(format!("{input}")), Step::ReadSupply]
            }
        }
    }

    /// Shows the screen the Kindle went to sleep on, and tells whether the edition's time has come.
    fn wake(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        self.dozing_from = None;
        self.idle_from = now.up;
        self.tracker = Tracker::new(self.width);
        let is_edition_due = self.alarm.take().is_some_and(|alarm| now.wall.seconds >= alarm);
        let shown = Step::Show(specimen::paint(picture, fonts));
        let mut steps = vec![Step::Log("wake".into()), Step::Light(self.light), shown, Step::ReadSupply];
        if is_edition_due {
            steps.push(Step::Log("edition due".into()));
        }
        steps
    }

    /// Shows the sleep screen and suspends with the alarm set for the next edition.
    fn sleep(&mut self, now: &Now, picture: &mut Picture, fonts: &Fonts) -> Vec<Step> {
        let (hour, minute) = power::EDITION;
        let alarm = self.zone.next(now.wall.seconds, hour, minute);
        self.alarm = Some(alarm);
        vec![
            Step::Log(format!("sleep, alarm {alarm}")),
            Step::Show(notice::paint(picture, fonts, &["voyagex", "asleep"])),
            Step::Light(0),
            Step::Alarm(alarm),
            Step::Suspend,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{WHITE, Waveform};
    use crate::input::touch::{Gesture, Point};

    const BATTERY: &str = "POWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_CAPACITY=99\n";
    /// 2026-12-15 16:41:01 UTC.
    const EVENING: i64 = 1_797_352_861;
    /// 06:30 UTC of the day after.
    const MORNING: i64 = 1_797_402_600;

    struct Bench {
        view: View,
        picture: Picture,
        fonts: Fonts,
    }

    impl Bench {
        fn new() -> Self {
            Self { view: View::new(Zone::UTC, 1072), picture: Picture::new(8, 8, WHITE), fonts: Fonts::default() }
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
    }

    fn whole(picture: &Picture) -> Refresh {
        Refresh { area: picture.area(), waveform: Waveform::Gc16, is_full: true }
    }

    fn power_key(seconds: i64, value: i32) -> Happening<'static> {
        Happening::Event(Device::Keys, Event { seconds: seconds as u32, micros: 0, kind: 1, code: 116, value })
    }

    #[test]
    fn inputs_are_logged() {
        let mut bench = Bench::new();
        let shown = Step::Show(whole(&bench.picture));
        assert_eq!(bench.feed(Happening::Started, EVENING, 0), [shown, Step::ReadSupply], "the first screen");
        let tap = Input::Gesture(Gesture::Tap(Point { x: 500, y: 700 }));
        let steps = bench.feed(Happening::Request(tap), EVENING, 5);
        assert_eq!(steps, [Step::Log("tap 500 700".into()), Step::ReadSupply], "an input, then a look at the battery");
    }

    #[test]
    fn power_key_sleeps_until_the_edition() {
        let mut bench = Bench::new();
        let shown = Step::Show(whole(&bench.picture));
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
        let shown = Step::Show(whole(&bench.picture));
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
