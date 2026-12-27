use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use voyagex_funcore::domain::edition::Order;
use voyagex_funcore::domain::job::{Errands, Job};
use voyagex_funcore::domain::work::{NOT_READ, Outcome, Step};
use voyagex_funcore::net::http::Response;
use voyagex_funcore::net::wpa;

use crate::net::{self, Client, Lost};
use crate::{Message, storage, sys, wifi};

/// What the main loop asks of the worker.
pub enum Ask {
    Do(Job),
    Stop(Order),
}

/// Starts the thread that does the work on the network, for a panel of a width, and tells the main loop what comes of it.
pub fn start(messages: Sender<Message>, width: usize) -> io::Result<Sender<Ask>> {
    let (sender, asks) = mpsc::channel();
    thread::Builder::new().name("worker".into()).spawn(move || serve(&asks, &messages, width))?;
    Ok(sender)
}

/// Takes what is asked for until the main loop is gone, and does it.
fn serve(asks: &Receiver<Ask>, messages: &Sender<Message>, width: usize) {
    let client = sys::report(Client::new());
    let mut errands = Errands::new(width);
    while let Ok(asked) = asks.recv() {
        take(&mut errands, asked, messages);
        run(&mut errands, client.as_ref(), asks, messages);
        if messages.send(Message::Quiet).is_err() {
            return;
        }
    }
}

/// Takes in what is asked for, a job with its files as they are now; where one of them is not read the job is over.
fn take(errands: &mut Errands, asked: Ask, messages: &Sender<Message>) {
    match asked {
        Ask::Do(job) => {
            let texts = job.files().iter().map(|path| storage::text(path)).collect::<io::Result<Vec<_>>>();
            match sys::report(texts) {
                Some(texts) => errands.ask(&job, &texts),
                None => drop(messages.send(Message::Worked(job, Err(NOT_READ.into())))),
            }
        }
        Ask::Stop(order) => errands.stop(&order),
    }
}

/// Logs why a request brought no answer, and gives the work its outcome; none where it never reached its server.
fn sent(answer: &Option<Result<Response, Lost>>) -> Option<Outcome<'_>> {
    match answer {
        Some(Ok(response)) => Some(Outcome::Got(Some(response))),
        Some(Err(Lost::Unsent(error))) => {
            eprintln!("{error}");
            None
        }
        Some(Err(Lost::Unanswered(error))) => {
            eprintln!("{error}");
            Some(Outcome::Got(None))
        }
        None => Some(Outcome::Got(None)),
    }
}

/// Logs the address a network gave, or why none did, and gives the work its outcome.
fn joined(address: io::Result<String>) -> Option<Outcome<'static>> {
    let address = sys::report(address);
    address.iter().for_each(|address| println!("joined as {address}"));
    Some(Outcome::Joined(address.is_some()))
}

/// Does one step after the other until nothing is left to do; what is asked for meanwhile is taken in before the next is chosen.
fn run(errands: &mut Errands, client: Option<&Client>, asks: &Receiver<Ask>, messages: &Sender<Message>) {
    let mut steps = VecDeque::from(errands.step(Outcome::Begun));
    while let Some(step) = steps.pop_front() {
        let mut go_on = |outcome: Option<Outcome>| {
            asks.try_iter().for_each(|asked| take(errands, asked, messages));
            match outcome {
                Some(outcome) => errands.step(outcome),
                None => errands.unsent(),
            }
        };
        let next = match step {
            Step::Log(line) => {
                println!("{line}");
                Vec::new()
            }
            Step::Join => {
                let secrets = storage::text(wpa::SECRETS);
                go_on(joined(secrets.and_then(|secrets| wifi::join(&wpa::networks(&secrets)))))
            }
            Step::Try(network) => go_on(joined(wifi::join(&[network]))),
            Step::Scan => go_on(Some(Outcome::Scanned(sys::report(wifi::scan()).as_deref()))),
            Step::Clock => {
                let is_set = sys::report(net::set_clock()).is_some();
                go_on(Some(Outcome::ClockSet { is_set, now: sys::clock().0 }))
            }
            Step::Get { url, headers } => {
                let answer = client.map(|client| client.send("GET", &url, &headers, None, net::STALL));
                go_on(sent(&answer))
            }
            Step::Post { url, headers, kind, body, patience } => {
                let patience = Duration::from_secs(patience);
                let answer = client.map(|client| client.send("POST", &url, &headers, Some((kind, &body)), patience));
                go_on(sent(&answer))
            }
            Step::Write { path, bytes } => {
                sys::report(storage::write(&path, &bytes));
                Vec::new()
            }
            Step::Keep(files) => go_on(Some(Outcome::Kept(sys::report(storage::keep(&files)).is_some()))),
            Step::Leave => {
                wifi::leave();
                Vec::new()
            }
            Step::Tell => {
                let _ = messages.send(Message::Told);
                Vec::new()
            }
            Step::Over(job, outcome) => {
                let _ = messages.send(Message::Worked(job, outcome));
                Vec::new()
            }
        };
        steps.extend(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_whose_file_is_not_read_does_not_begin() {
        let (messages, told) = mpsc::channel();
        let mut errands = Errands::new(8);
        // No file has a zero in its name, so that to read this one fails on every system.
        let job = Job::Brief("\0".into());
        take(&mut errands, Ask::Do(job.clone()), &messages);
        assert!(matches!(told.try_recv(), Ok(Message::Worked(over, Err(why))) if over == job && why == NOT_READ));
        assert_eq!(errands.step(Outcome::Begun), [], "and asks nothing of the network");
        take(&mut errands, Ask::Do(Job::Models), &messages);
        assert!(told.try_recv().is_err() && !errands.step(Outcome::Begun).is_empty(), "one that is not there is empty");
    }
}
