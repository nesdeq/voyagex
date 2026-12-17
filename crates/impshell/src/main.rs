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

use voyagex_funcore::domain::job::Job;
use voyagex_funcore::domain::work::Made;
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
    /// The worker put something into the library.
    Told,
    /// A job of the worker's is over, with what it brought or why it failed.
    Worked(Job, Result<Made, String>),
    /// The worker has nothing left to do, and Wi-Fi is down.
    Quiet,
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
