use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use voyagex_funcore::domain::edition::{self, Fetch, Outcome, Step};
use voyagex_funcore::session;

use crate::net::{self, Client};
use crate::{Message, storage, sys, wifi};

/// Starts the thread that runs a fetch for a panel of a width and tells the main loop once it is over.
pub fn start(messages: Sender<Message>, width: usize) -> io::Result<()> {
    thread::Builder::new().name("worker".into()).spawn(move || {
        fetch(width);
        let _ = messages.send(Message::Fetched);
    })?;
    Ok(())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

/// Does a fetch's steps one after the other, each with the outcome of the one before.
fn fetch(width: usize) {
    let client = sys::report(Client::new());
    let text = |path: &str| sys::report(storage::text(path)).unwrap_or_default();
    let mut fetch = Fetch::new(&text(edition::FEEDS), &text(session::SETTINGS), width);
    let mut steps = VecDeque::from(fetch.step(Outcome::Begun));
    while let Some(step) = steps.pop_front() {
        let next = match step {
            Step::Log(line) => {
                println!("{line}");
                Vec::new()
            }
            Step::Join => {
                let address = sys::report(wifi::join());
                address.iter().for_each(|address| println!("fetch: joined as {address}"));
                fetch.step(Outcome::Joined(address.is_some()))
            }
            Step::Clock => {
                let is_set = sys::report(net::set_clock()).is_some();
                fetch.step(Outcome::ClockSet { is_set, now: now() })
            }
            Step::Get { url, headers } => {
                let response = client.as_ref().and_then(|client| sys::report(client.get(&url, &headers)));
                fetch.step(Outcome::Got(response.as_ref()))
            }
            Step::Write { path, bytes } => {
                sys::report(storage::write(&path, &bytes));
                Vec::new()
            }
            Step::Leave => {
                wifi::leave();
                fetch.step(Outcome::Left { now: now() })
            }
            Step::Done => return,
        };
        steps.extend(next);
    }
}
