use core::mem;

use crate::domain::power;

/// The milliseconds of a second.
pub const MILLISECONDS: u64 = 1000;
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

/// How the Kindle rests under its sleep screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Rest {
    /// It does not: the screen is the reader's.
    #[default]
    Awake,
    /// It stays awake until the network is quiet.
    Delivering,
    /// It is suspended with this alarm set.
    Asleep { alarm: i64 },
    /// It stays awake since this moment, on the clock of `Now::up`, at which a suspend with this alarm was refused.
    Dozing { alarm: i64, from: u64 },
}

/// What a moment asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Nothing,
    /// The edition's time has come while the Kindle is awake.
    Edition,
    /// It has come under the sleep screen.
    Delivery,
    /// Another try to suspend.
    Suspend,
    /// The idle time has passed, and the Kindle sleeps unless it is on the cable.
    Sleep,
}

/// When the Kindle sleeps, and what ends its sleep.
#[derive(Default)]
pub struct Watch {
    rest: Rest,
    /// When the last input came, on the clock of `Now::up`.
    idle_from: u64,
    /// When the next edition's time comes while the Kindle is awake.
    edition_at: Option<i64>,
    /// Whether the idle time has passed and the supply is looked at for it.
    is_sleep_due: bool,
    woke: Option<Stamp>,
    /// Whether the power key is down by a press that counts.
    is_power_down: bool,
}

impl Watch {
    /// The screen is the reader's from now on, and the next edition comes at this second of UTC.
    pub fn wake(&mut self, now: &Now, edition: i64) {
        (self.rest, self.idle_from, self.edition_at) = (Rest::Awake, now.up, Some(edition));
    }

    /// Counts the idle time from now on.
    pub fn stir(&mut self, now: &Now) {
        self.idle_from = now.up;
    }

    /// Whether the sleep screen is shown.
    pub fn is_resting(&self) -> bool {
        self.rest != Rest::Awake
    }

    /// Whether the Kindle sleeps once the network is quiet.
    pub fn is_delivering(&self) -> bool {
        self.rest == Rest::Delivering
    }

    /// The Kindle stays awake under its sleep screen until the network is quiet.
    pub fn deliver(&mut self) {
        (self.rest, self.edition_at) = (Rest::Delivering, None);
    }

    /// The Kindle is to be suspended under its sleep screen with this alarm.
    pub fn suspend(&mut self, alarm: i64) {
        (self.rest, self.edition_at) = (Rest::Asleep { alarm }, None);
    }

    /// The suspend was refused: the Kindle dozes until the next try.
    pub fn refused(&mut self, now: &Now) {
        if let Rest::Asleep { alarm } | Rest::Dozing { alarm, .. } = self.rest {
            self.rest = Rest::Dozing { alarm, from: now.up };
        }
    }

    /// The suspend has ended; tells whether the alarm ended it.
    pub fn woken(&mut self, now: &Now) -> bool {
        self.woke = Some(now.wall);
        matches!(self.rest, Rest::Asleep { alarm } | Rest::Dozing { alarm, .. } if now.wall.seconds + ALARM_SLACK >= alarm)
    }

    /// The milliseconds from now after which a moment asks for something: the idle time's end or the edition's time, or while the Kindle dozes the alarm or the next try to sleep.
    pub fn tick_in(&self, now: &Now) -> u64 {
        let (from, at) = match self.rest {
            Rest::Dozing { alarm, from } => (from, Some(alarm)),
            _ => (self.idle_from, self.edition_at),
        };
        let idle = (from + power::IDLE_SECONDS * MILLISECONDS).saturating_sub(now.up);
        at.map_or(idle, |at| idle.min((at - now.wall.seconds).max(0) as u64 * MILLISECONDS))
    }

    /// What this moment asks for, where the edition after it comes at this second of UTC; what runs on the network keeps the Kindle awake.
    pub fn tick(&mut self, now: &Now, next_edition: i64, is_online: bool) -> Due {
        if self.tick_in(now) > 0 {
            return Due::Nothing;
        }
        if self.edition_at.is_some_and(|at| at <= now.wall.seconds) {
            self.edition_at = Some(next_edition);
            return Due::Edition;
        }
        match self.rest {
            Rest::Dozing { alarm, .. } if now.wall.seconds >= alarm => Due::Delivery,
            Rest::Dozing { .. } => Due::Suspend,
            _ if is_online => {
                self.stir(now);
                Due::Nothing
            }
            _ => {
                self.is_sleep_due = true;
                Due::Sleep
            }
        }
    }

    /// Whether the supply that has come was looked at for a sleep that is due.
    pub fn ends_idle(&mut self) -> bool {
        mem::take(&mut self.is_sleep_due)
    }

    /// Takes a press of the power key; tells whether it counts, as the one that woke the Kindle does not.
    pub fn press(&mut self, at: Stamp) -> bool {
        self.is_power_down = self.woke.is_none_or(|woke| at > woke);
        self.is_power_down
    }

    /// Whether the power key, let go, ends a press that counts: it acts then, so that its release does not come as an interrupt while the Kindle suspends.
    pub fn release(&mut self) -> bool {
        mem::take(&mut self.is_power_down)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: u64 = power::IDLE_SECONDS * MILLISECONDS;
    const EDITION: i64 = 10_000;
    const NEXT: i64 = EDITION + 86_400;

    fn now(seconds: i64, up: u64) -> Now {
        Now { wall: Stamp { seconds, micros: 0 }, up }
    }

    fn awake() -> Watch {
        let mut watch = Watch::default();
        watch.wake(&now(0, 0), EDITION);
        watch
    }

    #[test]
    fn idle_time_ends_in_sleep_but_not_beside_work() {
        let mut watch = awake();
        assert_eq!(watch.tick_in(&now(0, 1000)), IDLE - 1000);
        assert_eq!(watch.tick(&now(0, IDLE - 1), NEXT, false), Due::Nothing, "before its time");
        assert_eq!((watch.tick(&now(0, IDLE), NEXT, true), watch.tick_in(&now(0, IDLE))), (Due::Nothing, IDLE));
        assert_eq!(watch.tick(&now(0, 2 * IDLE), NEXT, false), Due::Sleep);
        assert_eq!((watch.ends_idle(), watch.ends_idle()), (true, false), "the supply decides it once");
    }

    #[test]
    fn edition_comes_once_at_its_time() {
        let mut watch = awake();
        assert_eq!(watch.tick_in(&now(EDITION - 5, 0)), 5 * MILLISECONDS);
        assert_eq!(watch.tick(&now(EDITION, 1), NEXT, true), Due::Edition, "whatever runs");
        assert_eq!(watch.tick(&now(EDITION, 2), NEXT, false), Due::Nothing);
    }

    #[test]
    fn alarm_is_told_from_another_wake() {
        let mut watch = awake();
        watch.suspend(EDITION);
        assert!(watch.is_resting() && !watch.woken(&now(EDITION - 2, 0)));
        assert!(watch.woken(&now(EDITION - 1, 0)), "which may come in the second before");
        watch.deliver();
        assert!(watch.is_delivering() && !watch.woken(&now(EDITION, 0)), "no alarm is set while something comes");
    }

    #[test]
    fn refused_suspend_is_tried_again_until_the_alarm() {
        let mut watch = awake();
        watch.suspend(EDITION);
        watch.refused(&now(0, 10));
        assert_eq!(watch.tick_in(&now(0, 20)), IDLE - 10);
        assert_eq!(watch.tick(&now(0, IDLE + 10), NEXT, false), Due::Suspend);
        assert_eq!(watch.tick(&now(EDITION, 20), NEXT, false), Due::Delivery);
        watch.wake(&now(EDITION, 30), NEXT);
        assert!(!watch.is_resting());
    }

    #[test]
    fn press_that_woke_the_kindle_does_not_count() {
        let mut watch = awake();
        assert!(watch.press(now(5, 0).wall) && watch.release() && !watch.release(), "it acts as it is let go, once");
        watch.suspend(EDITION);
        watch.woken(&now(60, 0));
        assert!(!watch.press(now(59, 0).wall) && !watch.release());
        assert!(watch.press(now(61, 0).wall) && watch.release());
    }
}
