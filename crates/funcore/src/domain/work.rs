use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::net::http::{Response, Url};
use crate::net::wpa::Network;

/// Why work that a reader waits for brought nothing.
pub const NO_NETWORK: &str = "No known Wi-Fi network took the Kindle in.";

/// What a piece of work on the network has the shell do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Print a line to the log.
    Log(String),
    /// Bring Wi-Fi up and join a known network; the outcome is `Joined`.
    Join,
    /// Bring Wi-Fi up and join this network and no other; the outcome is `Joined`.
    Try(Network),
    /// Bring Wi-Fi up and look for the networks in reach; the outcome is `Scanned`.
    Scan,
    /// Set the clocks by the time servers; the outcome is `ClockSet`.
    Clock,
    /// Get an address with these headers; the outcome is `Got`.
    Get { url: Url, headers: Vec<(String, String)> },
    /// Post a body of a kind to an address with these headers, and wait this many seconds for the answer to begin; the outcome is `Got`.
    Post { url: Url, headers: Vec<(String, String)>, kind: &'static str, body: Vec<u8>, patience: u64 },
    /// Write a file at this path from the home.
    Write { path: String, bytes: Vec<u8> },
    /// Take Wi-Fi down; the outcome is `Left`.
    Leave,
    /// The work is over: with what it brought the interface, or with why it failed.
    Done(Result<String, String>),
}

/// How the step before went.
#[derive(Clone, Copy, Debug)]
pub enum Outcome<'a> {
    /// Nothing was done yet.
    Begun,
    Joined(bool),
    /// The supplicant's list of the networks it saw, or none where Wi-Fi did not come up.
    Scanned(Option<&'a str>),
    /// Whether the clocks were set, and what they show: seconds of UTC.
    ClockSet {
        is_set: bool,
        now: i64,
    },
    /// The answer, or none where the request failed.
    Got(Option<&'a Response>),
    /// The request never reached its server: the connection failed before the request was sent whole.
    Unsent,
    /// Wi-Fi is down, at this second of UTC.
    Left {
        now: i64,
    },
}

/// Work on the network: a state machine that asks for one effect at a time.
pub trait Work {
    /// Takes how the last step went and gives the steps that follow, the last of them the one whose outcome comes next.
    fn step(&mut self, outcome: Outcome) -> Vec<Step>;
}

impl<W: Work + ?Sized> Work for Box<W> {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        (**self).step(outcome)
    }
}

const AGAIN: &str = "request not sent: sending it once more";

/// A piece of work whose requests are sent once more where they never reached their server, as the first after joining a network may not.
pub struct Twice<W> {
    work: W,
    /// The request whose outcome comes next, and whether it is its second sending.
    last: Option<Step>,
    is_again: bool,
}

impl<W> Twice<W> {
    pub fn new(work: W) -> Self {
        Self { work, last: None, is_again: false }
    }
}

impl<W: Work> Work for Twice<W> {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        let outcome = match (outcome, &self.last) {
            (Outcome::Unsent, Some(request)) if !core::mem::replace(&mut self.is_again, true) => {
                return Vec::from([Step::Log(AGAIN.into()), request.clone()]);
            }
            (Outcome::Unsent, _) => Outcome::Got(None),
            (outcome, _) => outcome,
        };
        let steps = self.work.step(outcome);
        let request = steps.iter().rev().find(|step| matches!(step, Step::Get { .. } | Step::Post { .. }));
        (self.last, self.is_again) = (request.cloned(), false);
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Work that gets one address after the other and tells what came of each.
    struct Gets(Vec<&'static str>);

    impl Work for Gets {
        fn step(&mut self, outcome: Outcome) -> Vec<Step> {
            let told = match outcome {
                Outcome::Got(Some(_)) => "answered",
                Outcome::Got(None) => "no answer",
                _ => "begun",
            };
            let next = self.0.pop().and_then(Url::parse).map(|url| Step::Get { url, headers: Vec::new() });
            [Step::Log(told.into())].into_iter().chain(next).collect()
        }
    }

    #[test]
    fn unsent_request_is_sent_once_more() {
        let mut work = Twice::new(Gets(Vec::from(["https://example.org/b", "https://example.org/a"])));
        let first = work.step(Outcome::Begun);
        let get = |path: &str| Step::Get { url: Url::parse(path).expect("an address"), headers: Vec::new() };
        assert_eq!(first, [Step::Log("begun".into()), get("https://example.org/a")]);
        let again = |path: &str| [Step::Log(AGAIN.into()), get(path)];
        assert_eq!(work.step(Outcome::Unsent), again("https://example.org/a"), "the same request again");
        let given_up = work.step(Outcome::Unsent);
        assert_eq!(
            given_up,
            [Step::Log("no answer".into()), get("https://example.org/b")],
            "a second failure is the work's to take, and it goes on"
        );
        assert_eq!(
            work.step(Outcome::Unsent),
            again("https://example.org/b"),
            "the next request has its own second try"
        );
        let response = Response { status: 200, headers: Vec::new(), body: Vec::new() };
        assert_eq!(work.step(Outcome::Got(Some(&response))), [Step::Log("answered".into())]);
        assert_eq!(work.step(Outcome::Unsent), [Step::Log("no answer".into())], "with no request out, nothing is sent");
    }
}
