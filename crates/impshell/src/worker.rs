use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use voyagex_funcore::domain::work::{Outcome, Step, Twice, Work};
use voyagex_funcore::net::http::Response;
use voyagex_funcore::net::wpa;
use voyagex_funcore::ui::job::Job;

use crate::net::{self, Client, Lost};
use crate::{Message, storage, sys, wifi};

/// Starts the thread that does a job's work on the network and tells the main loop of its end.
pub fn start(messages: Sender<Message>, job: Job, work: Box<dyn Work + Send>) -> io::Result<()> {
    thread::Builder::new().name("worker".into()).spawn(move || {
        let outcome = run(&mut Twice::new(work));
        let _ = messages.send(Message::Worked(job, outcome));
    })?;
    Ok(())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

/// Logs why a request brought no answer, and gives the work its outcome.
fn sent(answer: &Option<Result<Response, Lost>>) -> Outcome<'_> {
    match answer {
        Some(Ok(response)) => Outcome::Got(Some(response)),
        Some(Err(Lost::Unsent(error))) => {
            eprintln!("{error}");
            Outcome::Unsent
        }
        Some(Err(Lost::Unanswered(error))) => {
            eprintln!("{error}");
            Outcome::Got(None)
        }
        None => Outcome::Got(None),
    }
}

/// Logs the address a network gave, or why none did, and gives the work its outcome.
fn joined(address: io::Result<String>) -> Outcome<'static> {
    let address = sys::report(address);
    address.iter().for_each(|address| println!("joined as {address}"));
    Outcome::Joined(address.is_some())
}

/// Does the work's steps one after the other, each with the outcome of the one before, and returns what it ends with.
fn run(work: &mut dyn Work) -> Result<String, String> {
    let client = sys::report(Client::new());
    let mut steps = VecDeque::from(work.step(Outcome::Begun));
    while let Some(step) = steps.pop_front() {
        let next = match step {
            Step::Log(line) => {
                println!("{line}");
                Vec::new()
            }
            Step::Join => {
                let networks = storage::text(wpa::SECRETS).map(|secrets| wpa::networks(&secrets));
                work.step(joined(networks.and_then(|networks| wifi::join(&networks))))
            }
            Step::Try(network) => work.step(joined(wifi::join(&[network]))),
            Step::Scan => work.step(Outcome::Scanned(sys::report(wifi::scan()).as_deref())),
            Step::Clock => {
                let is_set = sys::report(net::set_clock()).is_some();
                work.step(Outcome::ClockSet { is_set, now: now() })
            }
            Step::Get { url, headers } => {
                let answer = client.as_ref().map(|client| client.send("GET", &url, &headers, None, net::STALL));
                work.step(sent(&answer))
            }
            Step::Post { url, headers, kind, body, patience } => {
                let patience = Duration::from_secs(patience);
                let answer =
                    client.as_ref().map(|client| client.send("POST", &url, &headers, Some((kind, &body)), patience));
                work.step(sent(&answer))
            }
            Step::Write { path, bytes } => {
                sys::report(storage::write(&path, &bytes));
                Vec::new()
            }
            Step::Leave => {
                wifi::leave();
                work.step(Outcome::Left { now: now() })
            }
            Step::Done(outcome) => return outcome,
        };
        steps.extend(next);
    }
    Ok(String::new())
}
