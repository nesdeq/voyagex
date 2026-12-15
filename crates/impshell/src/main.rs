mod console;
mod display;
mod input;
mod sys;

use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc;
use std::{fs, io};

use voyagex_funcore::gfx::WHITE;
use voyagex_funcore::gfx::face::{self, Fonts};
use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::input::evdev::Event;
use voyagex_funcore::session::{self, Ending, Proof};
use voyagex_funcore::ui::specimen;

use crate::display::Display;

const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";

/// What a thread hands the main loop.
enum Message {
    /// A record of the input device at this place among the names.
    Event(usize, Event),
    /// The console answered a request.
    Request,
    /// The console was asked to end the session.
    End(Ending),
}

fn main() -> ExitCode {
    match run() {
        Ok(ending) => ExitCode::from(ending.status()),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads every strike in the fonts directory.
fn load_fonts() -> Fonts {
    let directory = Path::new(session::HOME).join(session::FONTS);
    let mut fonts = Fonts::default();
    let entries = fs::read_dir(&directory).map_err(sys::at(&directory));
    for entry in entries.inspect_err(|error| eprintln!("{error}")).into_iter().flatten().flatten() {
        if let Some((face, em)) = face::parse_file_name(&entry.file_name().to_string_lossy()) {
            match fs::read(entry.path()) {
                Ok(file) => fonts.add(face, em, file),
                Err(error) => eprintln!("{}", sys::at(&entry.path())(error)),
            }
        }
    }
    fonts
}

/// Shows the specimen and returns once an input or the console ends the session.
fn run() -> io::Result<Ending> {
    let (sender, messages) = mpsc::channel();
    match console::start(sender.clone()) {
        Ok(()) => println!("console started"),
        Err(error) => eprintln!("{error}"),
    }
    let release = Path::new(KERNEL_RELEASE);
    println!("kernel {}", fs::read_to_string(release).map_err(sys::at(release))?.trim_end());
    let mut display = Display::open()?;
    let geometry = display.geometry();
    println!("{geometry}");
    let fonts = load_fonts();
    let mut picture = Picture::new(geometry.width as usize, geometry.height as usize, WHITE);
    let refresh = specimen::paint(&mut picture, &fonts);
    display.show(&picture, &refresh)?;
    println!("refresh done");
    match input::enable_page_keys() {
        Ok(()) => println!("page keys enabled"),
        Err(error) => eprintln!("{error}"),
    }
    let names = input::start(&sender)?;
    drop(sender);
    for name in &names {
        println!("input {name}");
    }
    let tries = Path::new(session::HOME).join(session::TRIES);
    let mut proof = Proof::default();
    for message in messages {
        if proof.give() {
            match fs::remove_file(&tries) {
                Ok(()) => println!("session reached"),
                // An earlier session of this boot has cleared the count.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => eprintln!("{}", sys::at(&tries)(error)),
            }
        }
        match message {
            Message::Event(device, event) => {
                println!("{} {event}", names[device]);
                if let Some(ending) = session::ending_of(&event) {
                    return Ok(ending);
                }
            }
            Message::Request => {}
            Message::End(ending) => return Ok(ending),
        }
    }
    Err(io::Error::new(io::ErrorKind::UnexpectedEof, "every input ended"))
}
