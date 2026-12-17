use alloc::collections::BTreeMap;

use crate::gfx::Rect;
use crate::input::evdev::Event;

const EV_SYN: u16 = 0x00;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0;
const ABS_MT_SLOT: u16 = 0x2F;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;

/// A touch that ends this near to where it began is a tap: 9 mm at 300 pixels an inch.
const TAP_REACH: i64 = 106;
/// A tap that begins or ends this near to the panel's left or right edge is a squeeze of a page key, whose touch begins up to 36 pixels from it (measured).
const EDGE: i32 = 36;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub fn is_in(&self, area: &Rect) -> bool {
        (area.left..area.right()).contains(&self.x) && (area.top..area.bottom()).contains(&self.y)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// What one finger did between touching the panel and leaving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Tap(Point),
    Swipe { from: Point, to: Point },
}

impl Gesture {
    /// The gesture of a touch that began and ended at these points.
    pub fn between(from: Point, to: Point) -> Self {
        let (across, down) = (i64::from(to.x - from.x), i64::from(to.y - from.y));
        match across * across + down * down <= TAP_REACH * TAP_REACH {
            true => Self::Tap(from),
            false => Self::Swipe { from, to },
        }
    }

    /// Where a swipe went, along the axis it travelled most.
    pub fn way(&self) -> Option<Way> {
        let Self::Swipe { from, to } = self else { return None };
        let (across, down) = (to.x - from.x, to.y - from.y);
        Some(match (across.abs() >= down.abs(), across > 0, down > 0) {
            (true, true, _) => Way::Right,
            (true, false, _) => Way::Left,
            (false, _, true) => Way::Down,
            (false, _, false) => Way::Up,
        })
    }
}

/// A finger on the panel.
#[derive(Clone, Copy)]
struct Contact {
    slot: i32,
    /// Where it touched down, once its first report is whole.
    from: Option<Point>,
    is_lifted: bool,
    /// Whether a page key was down while it touched.
    is_squeeze: bool,
}

/// Follows the first finger of the panel's multi-touch protocol B from its records to its gesture.
pub struct Tracker {
    width: i32,
    slot: i32,
    /// Where each slot was last: the kernel sends a coordinate only where it is another than the slot's last, also for a new finger.
    places: BTreeMap<i32, Point>,
    contact: Option<Contact>,
    is_squeezed: bool,
}

impl Tracker {
    pub fn new(width: i32) -> Self {
        Self { width, slot: 0, places: BTreeMap::new(), contact: None, is_squeezed: false }
    }

    /// Lets go of the finger and of the key that were down when the Kindle went to sleep.
    pub fn let_go(&mut self) {
        (self.contact, self.is_squeezed) = (None, false);
    }

    /// Takes that a page key went down or came up: what a finger does meanwhile is the squeeze's and no gesture.
    pub fn squeeze(&mut self, is_down: bool) {
        self.is_squeezed = is_down;
        if let Some(contact) = &mut self.contact {
            contact.is_squeeze |= is_down;
        }
    }

    /// Takes the panel's next record, and gives the gesture a finger ends with it.
    pub fn feed(&mut self, event: &Event) -> Option<Gesture> {
        let slot = self.slot;
        match (event.kind, event.code, &mut self.contact) {
            (EV_ABS, ABS_MT_SLOT, _) => self.slot = event.value,
            (EV_ABS, ABS_MT_TRACKING_ID, contact @ None) if event.value >= 0 => {
                *contact = Some(Contact { slot, from: None, is_lifted: false, is_squeeze: self.is_squeezed });
            }
            (EV_ABS, ABS_MT_TRACKING_ID, Some(contact)) if event.value < 0 && contact.slot == slot => {
                contact.is_lifted = true;
            }
            (EV_ABS, ABS_MT_POSITION_X, _) => self.places.entry(slot).or_default().x = event.value,
            (EV_ABS, ABS_MT_POSITION_Y, _) => self.places.entry(slot).or_default().y = event.value,
            (EV_SYN, SYN_REPORT, Some(contact)) => {
                let to = self.places.get(&contact.slot).copied().unwrap_or_default();
                let from = *contact.from.get_or_insert(to);
                if contact.is_lifted {
                    let is_squeeze = contact.is_squeeze;
                    self.contact = None;
                    let gesture = Gesture::between(from, to);
                    let is_at_edge = |point: Point| point.x < EDGE || point.x >= self.width - EDGE;
                    let is_pressed = matches!(gesture, Gesture::Tap(_)) && (is_at_edge(from) || is_at_edge(to));
                    return (!is_squeeze && !is_pressed).then_some(gesture);
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: i32 = 1072;

    fn event(kind: u16, code: u16, value: i32) -> Event {
        Event { seconds: 0, micros: 0, kind, code, value }
    }

    fn report() -> Event {
        event(EV_SYN, SYN_REPORT, 0)
    }

    /// The records of a finger that touches down at the first point, passes the others and lifts.
    fn touch(path: &[(i32, i32)]) -> Vec<Event> {
        let mut events = vec![event(EV_ABS, ABS_MT_TRACKING_ID, 0)];
        for (x, y) in path {
            events.extend([event(EV_ABS, ABS_MT_POSITION_X, *x), event(EV_ABS, ABS_MT_POSITION_Y, *y), report()]);
        }
        events.extend([event(EV_ABS, ABS_MT_TRACKING_ID, -1), report()]);
        events
    }

    fn gestures(events: &[Event]) -> Vec<Gesture> {
        let mut tracker = Tracker::new(WIDTH);
        events.iter().filter_map(|event| tracker.feed(event)).collect()
    }

    #[test]
    fn tap_where_it_began() {
        let tap = gestures(&touch(&[(834, 1111), (829, 1120)]));
        assert_eq!(
            tap,
            [Gesture::Tap(Point { x: 834, y: 1111 })],
            "a finger that drifts a few pixels taps where it landed"
        );
    }

    #[test]
    fn swipe_along_its_longer_axis() {
        let swipes = gestures(&touch(&[(601, 1034), (650, 531), (604, 1368)]));
        let swipe = Gesture::Swipe { from: Point { x: 601, y: 1034 }, to: Point { x: 604, y: 1368 } };
        assert_eq!(swipes, [swipe], "only where it began and ended count");
        assert_eq!(swipe.way(), Some(Way::Down), "334 pixels down, 3 across");
        let way = |x, y| Gesture::between(Point { x: 500, y: 500 }, Point { x, y }).way();
        assert_eq!([way(100, 600), way(900, 400), way(450, 100)], [Some(Way::Left), Some(Way::Right), Some(Way::Up)]);
        assert_eq!(way(500, 606), None, "106 pixels is still a tap");
        assert_eq!(way(500, 607), Some(Way::Down), "107 is a swipe");
    }

    #[test]
    fn squeezes_dropped() {
        assert_eq!(gestures(&touch(&[(35, 879), (3, 880), (1, 859)])), [], "a squeeze of a left page key, as measured");
        assert_eq!(gestures(&touch(&[(1052, 902), (1071, 931)])), [], "and of a right one");
        assert_eq!(gestures(&touch(&[(1060, 937), (1050, 940)])), [], "and one that slides off the edge, as logged");
        let swipe = gestures(&touch(&[(600, 700), (1071, 700)]));
        assert_eq!(swipe.len(), 1, "a swipe that runs off the edge is no squeeze");
    }

    #[test]
    fn coordinate_that_stays_is_not_sent_again() {
        let first = touch(&[(886, 1447)]);
        let mut second = touch(&[(880, 1447), (878, 1445)]);
        second.remove(2);
        let mut tracker = Tracker::new(WIDTH);
        let mut made = |events: &[Event]| events.iter().find_map(|event| tracker.feed(event));
        assert_eq!(made(&first), Some(Gesture::Tap(Point { x: 886, y: 1447 })));
        let tap = Some(Gesture::Tap(Point { x: 880, y: 1447 }));
        assert_eq!(made(&second), tap, "a second finger at the same height is where the first was");
        second.iter().take(3).for_each(|event| assert_eq!(tracker.feed(event), None));
        tracker.let_go();
        let after = second.iter().find_map(|event| tracker.feed(event));
        assert_eq!(after, Some(Gesture::Tap(Point { x: 880, y: 1445 })), "also after a sleep that a finger went into");
    }

    #[test]
    fn touches_under_a_page_key_dropped() {
        let events = touch(&[(117, 883)]);
        let mut tracker = Tracker::new(WIDTH);
        let mut touched = |squeezes: [(usize, bool); 2]| {
            let mut made = Vec::new();
            for (at, event) in events.iter().enumerate() {
                squeezes.iter().filter(|(when, _)| *when == at).for_each(|(_, is_down)| tracker.squeeze(*is_down));
                made.extend(tracker.feed(event));
            }
            made
        };
        assert_eq!(touched([(4, true), (4, false)]), [], "the key goes down and up while the finger rests");
        assert_eq!(touched([(0, true), (2, false)]), [], "the finger comes while the key is down");
        assert_eq!(touched([(4, true), (9, false)]), [], "the finger leaves while the key is down");
        tracker.squeeze(false);
        let tap = events.iter().filter_map(|event| tracker.feed(event)).collect::<Vec<_>>();
        assert_eq!(tap, [Gesture::Tap(Point { x: 117, y: 883 })], "with no key down the same touch is a tap");
    }

    #[test]
    fn second_finger_ignored() {
        let mut events = vec![
            event(EV_ABS, ABS_MT_TRACKING_ID, 5),
            event(EV_ABS, ABS_MT_POSITION_X, 300),
            event(EV_ABS, ABS_MT_POSITION_Y, 400),
            report(),
            event(EV_ABS, ABS_MT_SLOT, 1),
            event(EV_ABS, ABS_MT_TRACKING_ID, 6),
            event(EV_ABS, ABS_MT_POSITION_X, 900),
            event(EV_ABS, ABS_MT_POSITION_Y, 1200),
            report(),
            event(EV_ABS, ABS_MT_TRACKING_ID, -1),
            report(),
        ];
        assert_eq!(gestures(&events), [], "the second finger leaves, the first still rests");
        events.extend([event(EV_ABS, ABS_MT_SLOT, 0), event(EV_ABS, ABS_MT_TRACKING_ID, -1), report()]);
        assert_eq!(
            gestures(&events),
            [Gesture::Tap(Point { x: 300, y: 400 })],
            "the first finger's tap, untouched by the second"
        );
    }
}
