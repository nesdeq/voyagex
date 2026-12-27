use alloc::string::String;
use alloc::vec::Vec;

use crate::domain::edition::Order;
use crate::domain::job::Job;
use crate::net::http::{Response, Url};
use crate::net::wpa::{Network, Seen};

/// Why work that a reader waits for brought nothing: no network, nobody left who does it, a file that it begins with not read, or no place for what came.
pub const NO_NETWORK: &str = "No known Wi-Fi network in reach.";
pub const NO_WORKER: &str = "The Kindle\u{2019}s work on the network has ended. Restart it.";
pub const NOT_READ: &str = "The storage was not read.";
pub const NOT_KEPT: &str = "What came is not kept: the storage may be full.";

/// What a job hands the interface beside the files it wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Nothing,
    /// The networks in reach.
    Networks(Vec<Seen>),
    /// The ids of the models that write briefs.
    Models(Vec<String>),
}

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
    /// Write files at these paths from the home, all of them or none; the outcome is `Kept`.
    Keep(Vec<(String, Vec<u8>)>),
    /// Tell the interface that the library has changed.
    Tell,
    /// Take Wi-Fi down.
    Leave,
    /// Tell the interface that a job is over: with what it brought, or with why it failed.
    Over(Job, Result<Made, String>),
}

impl Step {
    /// Whether the shell answers it with an outcome.
    pub fn has_outcome(&self) -> bool {
        !matches!(self, Self::Log(_) | Self::Write { .. } | Self::Tell | Self::Leave | Self::Over(..))
    }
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
    /// Whether the files were written.
    Kept(bool),
}

/// Work on the network: a state machine that asks for one effect at a time, and is over once it asks for none.
pub trait Work {
    /// Takes how the last step went and gives the steps that follow, of which the last alone may have an outcome.
    fn step(&mut self, outcome: Outcome) -> Vec<Step>;

    /// Takes an order into the work, with the index as it is now and the file of the list it names; false where it is none that fetches.
    fn take(&mut self, _order: &Order, _index: &str, _list: &str) -> bool {
        false
    }

    /// Gives up what is still to come of an order, and tells whether the step it asked for last was for that.
    fn stop(&mut self, _order: &Order) -> bool {
        false
    }
}
