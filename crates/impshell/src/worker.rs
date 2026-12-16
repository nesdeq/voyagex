use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use voyagex_funcore::domain::edition::Order;
use voyagex_funcore::domain::job::{Errands, Job};
use voyagex_funcore::domain::work::{Outcome, Step};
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
        take(&mut errands, asked);
        run(&mut errands, client.as_ref(), asks, messages);
        if messages.send(Message::Quiet).is_err() {
            return;
        }
    }
}

/// Takes in what is asked for, a job with its files as they are now.
fn take(errands: &mut Errands, asked: Ask) {
    match asked {
        Ask::Do(job) => {
            let text = |path: &String| sys::report(storage::text(path)).unwrap_or_default();
            errands.ask(&job, &job.files().iter().map(text).collect::<Vec<_>>());
        }
        Ask::Stop(order) => errands.stop(&order),
    }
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

/// Does one step after the other until nothing is left to do; what is asked for meanwhile is taken in before the next is chosen.
fn run(errands: &mut Errands, client: Option<&Client>, asks: &Receiver<Ask>, messages: &Sender<Message>) {
    let mut steps = VecDeque::from(errands.step(Outcome::Begun));
    while let Some(step) = steps.pop_front() {
        let mut go_on = |outcome: Outcome| {
            asks.try_iter().for_each(|asked| take(errands, asked));
            errands.step(outcome)
        };
        let next = match step {
            Step::Log(line) => {
                println!("{line}");
                Vec::new()
            }
            Step::Join => {
                let networks = storage::text(wpa::SECRETS).map(|secrets| wpa::networks(&secrets));
                go_on(joined(networks.and_then(|networks| wifi::join(&networks))))
            }
            Step::Try(network) => go_on(joined(wifi::join(&[network]))),
            Step::Scan => go_on(Outcome::Scanned(sys::report(wifi::scan()).as_deref())),
            Step::Clock => {
                let is_set = sys::report(net::set_clock()).is_some();
                go_on(Outcome::ClockSet { is_set, now: now() })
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
