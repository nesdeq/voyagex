use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::Sender;
use std::thread;

use voyagex_funcore::domain::edition::{Fetch, Outcome, Step};

use crate::net::{self, Client};
use crate::{Message, sys, wifi};

/// Starts the thread that runs a fetch and tells the main loop once it is over.
pub fn start(messages: Sender<Message>) -> io::Result<()> {
    thread::Builder::new().name("worker".into()).spawn(move || {
        fetch();
        let _ = messages.send(Message::Fetched);
    })?;
    Ok(())
}

/// Does a fetch's steps one after the other, each with the outcome of the one before.
fn fetch() {
    let client = sys::report(Client::new());
    let mut fetch = Fetch::default();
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
            Step::Clock => fetch.step(Outcome::ClockSet(sys::report(net::set_clock()).is_some())),
            Step::Get(url) => {
                let response = client.as_ref().and_then(|client| sys::report(client.get(&url)));
                fetch.step(Outcome::Got(response.as_ref()))
            }
            Step::Leave => {
                wifi::leave();
                fetch.step(Outcome::Left)
            }
            Step::Done => return,
        };
        steps.extend(next);
    }
}
