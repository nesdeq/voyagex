use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::domain::sources::Source;
use crate::net::http::{Response, Url};

/// How many times an address may send a request on to another: what RFC 2068 advised clients to follow.
const MOST_REDIRECTS: usize = 5;

/// What a fetch has the shell do next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Print a line to the log.
    Log(String),
    /// Bring Wi-Fi up and join a known network; the outcome is `Joined`.
    Join,
    /// Set the clocks by the time servers; the outcome is `ClockSet`.
    Clock,
    /// Get an address; the outcome is `Got`.
    Get(Url),
    /// Take Wi-Fi down; the outcome is `Left`.
    Leave,
    /// The fetch is over.
    Done,
}

/// How the step before went.
#[derive(Clone, Copy, Debug)]
pub enum Outcome<'a> {
    /// Nothing was done yet.
    Begun,
    Joined(bool),
    ClockSet(bool),
    /// The answer, or none where the request failed.
    Got(Option<&'a Response>),
    Left,
}

/// An edition's fetch: a state machine that asks for one effect at a time.
pub struct Fetch {
    /// The addresses that are still to be got.
    waiting: VecDeque<Url>,
    /// The address that is being got, and how often it was sent on.
    getting: Option<(Url, usize)>,
}

impl Default for Fetch {
    fn default() -> Self {
        let feeds = Source::ALL.into_iter().flat_map(|source| source.feeds().iter().copied());
        Self { waiting: feeds.filter_map(Url::parse).collect(), getting: None }
    }
}

impl Fetch {
    /// Takes how the last step went and gives the steps that follow, the last of them the one whose outcome comes next.
    pub fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Begun => vec![Step::Log("fetch begins".into()), Step::Join],
            Outcome::Joined(false) => vec![Step::Log("fetch: no network".into()), Step::Leave],
            Outcome::Joined(true) => vec![Step::Clock],
            Outcome::ClockSet(is_set) => {
                let mut steps = vec![Step::Log(format!("fetch: clock {}", if is_set { "set" } else { "not set" }))];
                steps.push(self.next());
                steps
            }
            Outcome::Got(response) => {
                let Some((url, hops)) = self.getting.take() else { return vec![self.next()] };
                let onward = response
                    .and_then(|response| response.redirect(&url))
                    .filter(|to| to.is_secure && hops < MOST_REDIRECTS);
                if let Some(to) = onward {
                    self.getting = Some((to.clone(), hops + 1));
                    return vec![Step::Get(to)];
                }
                let told = match response {
                    Some(response) => format!("fetch: {url} {} {} bytes", response.status, response.body.len()),
                    None => format!("fetch: {url} failed"),
                };
                vec![Step::Log(told), self.next()]
            }
            Outcome::Left => vec![Step::Log("fetch ends".into()), Step::Done],
        }
    }

    /// The step that gets the next address, or leaves once none waits.
    fn next(&mut self) -> Step {
        match self.waiting.pop_front() {
            Some(url) => {
                self.getting = Some((url.clone(), 0));
                Step::Get(url)
            }
            None => Step::Leave,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(text: &str) -> Response {
        Response::parse(text.as_bytes()).expect("a response")
    }

    #[test]
    fn fetch_walks_the_feeds() {
        let mut fetch = Fetch::default();
        assert_eq!(fetch.step(Outcome::Begun), [Step::Log("fetch begins".into()), Step::Join], "first the network");
        assert_eq!(fetch.step(Outcome::Joined(true)), [Step::Clock], "then the clock");
        let first = Url::parse(Source::Nyt.feeds()[0]).expect("an address");
        let steps = fetch.step(Outcome::ClockSet(true));
        assert_eq!(steps, [Step::Log("fetch: clock set".into()), Step::Get(first.clone())], "then the first feed");
        let moved = response("HTTP/1.1 301 Moved\r\nLocation: /elsewhere.xml\r\n\r\n");
        let elsewhere = first.join("/elsewhere.xml").expect("an address");
        assert_eq!(
            fetch.step(Outcome::Got(Some(&moved))),
            [Step::Get(elsewhere.clone())],
            "a feed that moved is followed"
        );
        let found = response("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n<rss>");
        let steps = fetch.step(Outcome::Got(Some(&found)));
        assert_eq!(steps[0], Step::Log(format!("fetch: {elsewhere} 200 5 bytes")), "what the feed answered");
        assert!(matches!(&steps[1], Step::Get(url) if url.to_string() == Source::Nyt.feeds()[1]), "then the next feed");
        let mut last = Vec::new();
        for _ in 0..8 {
            last = fetch.step(Outcome::Got(None));
        }
        assert_eq!(last.last(), Some(&Step::Leave), "after the last feed the network is left");
        assert_eq!(fetch.step(Outcome::Left), [Step::Log("fetch ends".into()), Step::Done]);
    }

    #[test]
    fn no_network_ends_the_fetch() {
        let mut fetch = Fetch::default();
        fetch.step(Outcome::Begun);
        assert_eq!(fetch.step(Outcome::Joined(false)), [Step::Log("fetch: no network".into()), Step::Leave]);
    }

    #[test]
    fn redirects_end() {
        let mut fetch = Fetch::default();
        fetch.step(Outcome::ClockSet(false));
        let moved = response("HTTP/1.1 302 Found\r\nLocation: /again\r\n\r\n");
        let hops =
            (0..10).take_while(|_| matches!(fetch.step(Outcome::Got(Some(&moved))).as_slice(), [Step::Get(_)])).count();
        assert_eq!(hops, MOST_REDIRECTS, "an address that sends on forever is given up");
        let plain = response("HTTP/1.1 301 Moved\r\nLocation: http://example.org/feed\r\n\r\n");
        assert!(
            matches!(fetch.step(Outcome::Got(Some(&plain))).as_slice(), [Step::Log(_), _]),
            "nothing is followed out of HTTPS"
        );
    }
}
