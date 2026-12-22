use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;

use crate::domain::brief::{self, Request};
use crate::domain::edition::{self, Fetch, Order};
use crate::domain::networks::{Join, Scan};
use crate::domain::settings::SETTINGS;
use crate::domain::work::{Outcome, Step, Work};
use crate::domain::{archive, library};
use crate::net::wpa::Network;

const AGAIN: &str = "request not sent: sending it once more";

/// Work on the network the interface has run beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// Fetching into the library.
    Fetch(Order),
    /// The brief of the article at this path.
    Brief(String),
    /// The networks in reach.
    Scan,
    /// Whether this network takes the Kindle in.
    Join(Network),
    /// The models that write briefs.
    Models,
}

impl Job {
    /// The paths from the home of the files the work begins with, in the order `work` takes their texts.
    pub fn files(&self) -> Vec<String> {
        match self {
            Self::Fetch(order) => {
                let kept = [edition::FEEDS, SETTINGS, library::INDEX].map(String::from);
                kept.into_iter().chain(order.list().map(archive::path)).collect()
            }
            Self::Brief(path) => vec![brief::KEY.into(), SETTINGS.into(), path.clone()],
            Self::Scan | Self::Join(_) => Vec::new(),
            Self::Models => vec![brief::KEY.into()],
        }
    }

    /// The text of the list a fetch names, the last of its files; none where it names no list.
    fn list(texts: &[String]) -> &str {
        texts.get(3).map_or("", String::as_str)
    }

    /// Whether it is about the same thing as another, of which nothing is to be said any more once it runs.
    pub fn replaces(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Fetch(one), Self::Fetch(two)) if one.list().is_some() => one.list() == two.list(),
            (Self::Scan | Self::Join(_), Self::Scan | Self::Join(_)) => true,
            _ => self == other,
        }
    }

    /// The work, from the texts of its files, for a panel of a width.
    fn work(&self, texts: &[String], width: usize) -> Box<dyn Work + Send> {
        let text = |at: usize| texts.get(at).map_or("", String::as_str);
        match self {
            Self::Fetch(order) => {
                let mut fetch = Fetch::new(text(0), text(1), text(2), width);
                fetch.take(order, Self::list(texts));
                Box::new(fetch)
            }
            Self::Brief(path) => Box::new(Request::brief(text(0), text(1), text(2), path)),
            Self::Scan => Box::new(Scan),
            Self::Join(network) => Box::new(Join(network.clone())),
            Self::Models => Box::new(Request::models(text(0))),
        }
    }
}

/// How a piece of work stands.
enum Stand {
    New,
    /// It asks for this step, which waits for its turn.
    Asks(Box<Step>),
    /// The request it asked for was given up before its turn came.
    Void,
    /// The step it asked for is being done.
    Underway,
    Over,
}

struct Errand {
    work: Box<dyn Work + Send>,
    stand: Stand,
}

impl Errand {
    /// Hands the work an outcome and takes what it asks for next; the steps before that are to be done at once.
    fn give(&mut self, outcome: Outcome, steps: &mut Vec<Step>) {
        let mut given = self.work.step(outcome);
        self.stand = given.pop_if(|step| step.has_outcome()).map_or(Stand::Over, |step| Stand::Asks(Box::new(step)));
        steps.extend(given);
    }
}

/// All that is asked of the network: a state machine that does one step at a time of what was asked for last, and then goes on with what that came before. Wi-Fi stays up until nothing is left to do.
pub struct Errands {
    /// The width of the panel pictures are made ready for.
    width: usize,
    /// What is to be done, the first in turn last.
    errands: Vec<Errand>,
    is_joined: bool,
    /// The request that is out, where it was not sent before.
    sent: Option<Step>,
}

impl Errands {
    pub fn new(width: usize) -> Self {
        Self { width, errands: Vec::new(), is_joined: false, sent: None }
    }

    /// Takes in a job with the texts of its files. One that fetches joins the fetch that runs, which gives way to every other work.
    pub fn ask(&mut self, job: &Job, texts: &[String]) {
        let mut place = self.errands.len();
        if let Job::Fetch(order) = job {
            if self.errands.iter_mut().any(|errand| errand.work.take(order, Job::list(texts))) {
                return;
            }
            place = 0;
        }
        self.errands.insert(place, Errand { work: job.work(texts, self.width), stand: Stand::New });
    }

    /// Gives up what is still to come of an order, and the request for it that waits for its turn or would be sent once more.
    pub fn stop(&mut self, order: &Order) {
        for errand in &mut self.errands {
            match (errand.work.stop(order), &errand.stand) {
                (true, Stand::Asks(_)) => errand.stand = Stand::Void,
                (true, _) => self.sent = None,
                (false, _) => {}
            }
        }
    }

    /// Takes that the request which is out never reached its server, as the first after joining a network may not: it is sent once more, and then counts as not answered.
    pub fn unsent(&mut self) -> Vec<Step> {
        match self.sent.take() {
            Some(request) => vec![Step::Log(AGAIN.into()), request],
            None => self.step(Outcome::Got(None)),
        }
    }

    /// Takes how the last step went and gives the steps that follow, the last of them with an outcome unless nothing is left to do.
    pub fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        self.sent = None;
        let mut steps = Vec::new();
        if let Outcome::Joined(is_joined) = outcome {
            self.is_joined = is_joined;
        }
        if matches!(outcome, Outcome::Joined(false) | Outcome::Scanned(_)) {
            steps.push(Step::Leave);
        }
        // Without a network everything that waits for one is told so.
        let is_lost = matches!(outcome, Outcome::Joined(false))
            && !self.errands.iter().any(|errand| matches!(errand.stand, Stand::Underway));
        for errand in &mut self.errands {
            let is_meant = match &errand.stand {
                Stand::Underway => true,
                Stand::Asks(step) => is_lost && !matches!(**step, Step::Try(_) | Step::Scan),
                Stand::Void => is_lost,
                Stand::New | Stand::Over => false,
            };
            if is_meant {
                errand.give(outcome, &mut steps);
            }
        }
        loop {
            self.errands.retain(|errand| !matches!(errand.stand, Stand::Over));
            // What has come is written before anything else is asked for.
            let is_keeping =
                |errand: &Errand| matches!(&errand.stand, Stand::Asks(step) if matches!(**step, Step::Keep(_)));
            let at = self.errands.iter().position(is_keeping).unwrap_or(self.errands.len().saturating_sub(1));
            let Some(errand) = self.errands.get_mut(at) else {
                if mem::take(&mut self.is_joined) {
                    steps.push(Step::Leave);
                }
                return steps;
            };
            let step = match mem::replace(&mut errand.stand, Stand::Underway) {
                Stand::Asks(step) if *step == Step::Join && self.is_joined => {
                    errand.give(Outcome::Joined(true), &mut steps);
                    continue;
                }
                Stand::Asks(step) => *step,
                Stand::Void => {
                    errand.give(Outcome::Got(None), &mut steps);
                    continue;
                }
                _ => {
                    errand.give(Outcome::Begun, &mut steps);
                    continue;
                }
            };
            let is_alone = matches!(step, Step::Try(_) | Step::Scan);
            if is_alone && mem::take(&mut self.is_joined) {
                steps.push(Step::Leave);
            }
            if !is_alone && !self.is_joined {
                errand.stand = Stand::Asks(Box::new(step));
                steps.push(Step::Join);
                return steps;
            }
            self.sent = matches!(step, Step::Get { .. } | Step::Post { .. }).then(|| step.clone());
            steps.push(step);
            return steps;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::archive::{Line, Shelf};
    use crate::domain::sources::Source;
    use crate::domain::work::{Made, NO_NETWORK};
    use crate::net::http::Response;

    const PATH: &str = "library/aeon/a.md";

    fn cafe() -> Network {
        Network { ssid: "Cafe".into(), passphrase: String::new() }
    }

    /// The order for a text of an archive.
    fn piece(name: &str) -> Order {
        let url = format!("http://textfiles.com/stories/{name}");
        Order::Piece(Source::TextFiles, Line { title: name.into(), url, ..Line::default() })
    }

    /// Asks for a job whose files hold nothing but an OpenAI key.
    fn ask(errands: &mut Errands, job: &Job) {
        let text = |path: &String| String::from(if path == brief::KEY { "sk-test" } else { "" });
        errands.ask(job, &job.files().iter().map(text).collect::<Vec<_>>());
    }

    /// Joined to a network with the clocks set where the step before asks for that, the step that is asked for next.
    fn settled(errands: &mut Errands, mut steps: Vec<Step>) -> Vec<Step> {
        while let Some(step @ (Step::Join | Step::Clock)) = steps.last() {
            let outcome = match step {
                Step::Join => Outcome::Joined(true),
                _ => Outcome::ClockSet { is_set: true, now: 1_797_352_861 },
            };
            steps = errands.step(outcome);
        }
        steps
    }

    fn address(steps: &[Step]) -> String {
        let Some(Step::Get { url, .. } | Step::Post { url, .. }) = steps.last() else { panic!("a request: {steps:?}") };
        url.to_string()
    }

    fn answer(body: &str) -> Response {
        Response { status: 200, headers: Vec::new(), body: body.into() }
    }

    /// What follows the answer that holds a text, once the text is written.
    fn come(errands: &mut Errands, text: &str) -> Vec<Step> {
        let steps = errands.step(Outcome::Got(Some(&answer(text))));
        assert!(matches!(steps.last(), Some(Step::Keep(_))), "it is written before anything else is done: {steps:?}");
        errands.step(Outcome::Kept(true))
    }

    fn overs(steps: &[Step]) -> Vec<(&Job, &Result<Made, String>)> {
        steps
            .iter()
            .filter_map(|step| if let Step::Over(job, made) = step { Some((job, made)) } else { None })
            .collect()
    }

    #[test]
    fn work_begins_with_its_files() {
        let kept = vec!["state/feeds", "state/settings", "state/index"];
        let list = |url: &str| Order::List { url: url.into(), is_new: true };
        for (job, files, asked) in [
            (Job::Fetch(Order::Edition), kept.clone(), Step::Join),
            (Job::Fetch(piece("a.txt")), kept.clone(), Step::Join),
            (
                Job::Fetch(list("https://tetw.org/menu")),
                [kept, vec!["state/archive/tetw-org-menu"]].concat(),
                Step::Join,
            ),
            (Job::Brief(PATH.into()), vec!["secrets/openai", "state/settings", PATH], Step::Join),
            (Job::Scan, vec![], Step::Scan),
            (Job::Join(cafe()), vec![], Step::Try(cafe())),
            (Job::Models, vec!["secrets/openai"], Step::Join),
        ] {
            assert_eq!(job.files(), files);
            let mut errands = Errands::new(8);
            ask(&mut errands, &job);
            assert_eq!(errands.step(Outcome::Begun).last(), Some(&asked), "what {job:?} asks of Wi-Fi first");
        }
    }

    #[test]
    fn what_is_asked_for_last_goes_first() {
        let mut errands = Errands::new(8);
        ask(&mut errands, &Job::Fetch(Order::Edition));
        let steps = errands.step(Outcome::Begun);
        let steps = settled(&mut errands, steps);
        assert_eq!(address(&steps), "https://www.quantamagazine.org/feed/");
        ask(&mut errands, &Job::Fetch(piece("a.txt")));
        ask(&mut errands, &Job::Models);
        let empty = answer("<rss></rss>");
        let steps = errands.step(Outcome::Got(Some(&empty)));
        assert_eq!(address(&steps), "https://api.openai.com/v1/models", "once the request that was out is answered");
        let models = answer("{\"data\": [{\"id\": \"gpt-7-luna\"}]}");
        let steps = errands.step(Outcome::Got(Some(&models)));
        assert_eq!(overs(&steps), [(&Job::Models, &Ok(Made::Models(vec!["gpt-7-luna".into()])))]);
        assert_eq!(address(&steps), "http://textfiles.com/stories/a.txt", "then the text, before the other feeds");
        let steps = come(&mut errands, "It was late.");
        assert_eq!(overs(&steps).len(), 1);
        assert_eq!(address(&steps), "https://nautil.us/feed/", "and the edition goes on, over the same network");
        errands.stop(&Order::Edition);
        let steps = errands.step(Outcome::Got(Some(&empty)));
        assert_eq!(overs(&steps), [(&Job::Fetch(Order::Edition), &Ok(Made::Nothing))], "until it is stopped");
        assert_eq!(steps.last(), Some(&Step::Leave), "and nothing is left to do");
        ask(&mut errands, &Job::Scan);
        assert_eq!(
            errands.step(Outcome::Begun),
            [Step::Log("scan begins".into()), Step::Scan],
            "later work begins anew"
        );
    }

    #[test]
    fn scan_has_wifi_alone_and_the_fetch_joins_again() {
        let mut errands = Errands::new(8);
        ask(&mut errands, &Job::Fetch(piece("a.txt")));
        let steps = errands.step(Outcome::Begun);
        let steps = settled(&mut errands, steps);
        assert_eq!(address(&steps), "http://textfiles.com/stories/a.txt");
        ask(&mut errands, &Job::Scan);
        ask(&mut errands, &Job::Fetch(piece("b.txt")));
        let steps = come(&mut errands, "It was late.");
        assert_eq!(steps[steps.len() - 2..], [Step::Leave, Step::Scan]);
        let steps = errands.step(Outcome::Scanned(None));
        assert_eq!((&steps[0], steps.last()), (&Step::Leave, Some(&Step::Join)));
        let again = errands.step(Outcome::Joined(true));
        assert_eq!(address(&again), "http://textfiles.com/stories/b.txt", "where it was");
        assert_eq!(come(&mut errands, "It was early.").last(), Some(&Step::Leave));
    }

    #[test]
    fn without_a_network_everything_says_so() {
        let mut errands = Errands::new(8);
        ask(&mut errands, &Job::Fetch(Order::Edition));
        assert_eq!(errands.step(Outcome::Begun).last(), Some(&Step::Join));
        ask(&mut errands, &Job::Fetch(piece("a.txt")));
        let steps = errands.step(Outcome::Joined(false));
        let no = Err(NO_NETWORK.to_string());
        assert_eq!(overs(&steps), [(&Job::Fetch(Order::Edition), &no), (&Job::Fetch(piece("a.txt")), &no)]);
        assert_eq!(steps.iter().filter(|step| **step == Step::Leave).count(), 1, "and Wi-Fi goes down once");
    }

    #[test]
    fn unsent_request_is_sent_once_more() {
        let mut errands = Errands::new(8);
        ["b.txt", "a.txt"].iter().for_each(|name| ask(&mut errands, &Job::Fetch(piece(name))));
        let steps = errands.step(Outcome::Begun);
        let first = settled(&mut errands, steps);
        let again = errands.unsent();
        assert_eq!(again, [Step::Log(AGAIN.into()), first.last().expect("a request").clone()], "the same request");
        let steps = errands.unsent();
        assert_eq!(overs(&steps)[0].1, &Err("textfiles.com did not answer.".into()), "a second failure is told");
        assert_eq!(address(&steps), "http://textfiles.com/stories/b.txt");
        assert_eq!(address(&errands.unsent()), "http://textfiles.com/stories/b.txt", "each has its own");
    }

    #[test]
    fn request_that_was_given_up_is_not_sent() {
        let is_request = |step: &Step| matches!(step, Step::Get { .. });
        let ended = |steps: &[Step], names: &[&str]| {
            overs(steps).into_iter().map(|(job, _)| job.clone()).eq(names.iter().map(|name| Job::Fetch(piece(name))))
        };
        let mut errands = Errands::new(8);
        ask(&mut errands, &Job::Fetch(piece("a.txt")));
        let steps = errands.step(Outcome::Begun);
        settled(&mut errands, steps);
        errands.stop(&piece("a.txt"));
        let steps = errands.unsent();
        assert!(!steps.iter().any(is_request) && ended(&steps, &["a.txt"]), "once more: {steps:?}");

        ask(&mut errands, &Job::Fetch(piece("b.txt")));
        let steps = errands.step(Outcome::Begun);
        settled(&mut errands, steps);
        ask(&mut errands, &Job::Scan);
        ask(&mut errands, &Job::Fetch(piece("c.txt")));
        assert_eq!(come(&mut errands, "It was late.").last(), Some(&Step::Scan));
        assert_eq!(errands.step(Outcome::Scanned(None)).last(), Some(&Step::Join), "for the request that waits");
        errands.stop(&piece("c.txt"));
        let steps = errands.step(Outcome::Joined(true));
        assert!(!steps.iter().any(is_request) && ended(&steps, &["c.txt", "b.txt"]), "at all: {steps:?}");
        assert_eq!(steps.last(), Some(&Step::Leave));
    }

    #[test]
    fn kept_list_is_gone_on_with() {
        let line =
            |name: &str| Line { title: name.into(), url: format!("https://example.org/{name}"), ..Line::default() };
        let shelf = Shelf { fetched: 1, lines: vec![line("a"), line("b")] };
        let list = Job::Fetch(Order::List { url: "https://tetw.org/menu".into(), is_new: false });
        let feeds = "feed https://tetw.org/menu\nguid https://example.org/a\n";
        let mut errands = Errands::new(8);
        errands.ask(&list, &[feeds.into(), String::new(), String::new(), shelf.write()]);
        let steps = errands.step(Outcome::Begun);
        let steps = settled(&mut errands, steps);
        assert_eq!(address(&steps), "https://example.org/b", "at the first story that is not dealt with");
    }
}
