mod app;
mod console;
mod display;
mod input;
mod net;
mod power;
mod storage;
mod sys;
mod wifi;
mod worker;

use std::process::ExitCode;
use std::sync::mpsc::Sender;

use voyagex_funcore::input::Input;
use voyagex_funcore::input::evdev::Event;
use voyagex_funcore::session::Ending;

/// What a thread hands the main loop.
enum Message {
    /// A record of the input device at this place among those that were opened.
    Event(usize, Event),
    /// The console was asked for an input to the interface, and waits until this end of its channel is let go of.
    Input(Input, Sender<()>),
    /// The console answered a request of its own.
    Request,
    /// The console was asked for a fetch.
    Fetch,
    /// The worker's fetch is over.
    Fetched,
    /// The worker's request for the brief of the article at this path is over, with this word.
    Briefed(String, String),
    /// The console was asked to end the session.
    End(Ending),
}

fn main() -> ExitCode {
    match app::run() {
        Ok(ending) => ExitCode::from(ending.status()),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
