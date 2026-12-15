use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use voyagex_funcore::domain::power::GOVERNOR;
use voyagex_funcore::domain::settings::Settings;
use voyagex_funcore::gfx::WHITE;
use voyagex_funcore::gfx::face::{self, Fonts};
use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::input::Device;
use voyagex_funcore::session::{self, Ending, Proof};
use voyagex_funcore::ui::view::{Happening, Now, Stamp, Step, View};

use crate::display::Display;
use crate::{Message, console, input, power, sys};

const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";

/// The interface with what its steps act on.
struct App {
    view: View,
    picture: Picture,
    fonts: Fonts,
    display: Display,
    started: Instant,
}

impl App {
    fn now(&self) -> Now {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Now {
            wall: Stamp { seconds: wall.as_secs() as i64, micros: wall.subsec_micros() },
            up: self.started.elapsed().as_millis() as u64,
        }
    }

    /// Tells the interface what happened and does what it asks for; returns the ending it asks for.
    fn feed(&mut self, happening: Happening) -> io::Result<Option<Ending>> {
        let mut steps = VecDeque::from(self.view.feed(happening, &self.now(), &mut self.picture, &self.fonts));
        while let Some(step) = steps.pop_front() {
            let outcome = match step {
                Step::Log(line) => {
                    println!("{line}");
                    None
                }
                Step::Show(refresh) => {
                    self.display.show(&self.picture, &refresh)?;
                    None
                }
                Step::Light(level) => {
                    report(power::set_light(level));
                    None
                }
                Step::Alarm(utc) => {
                    report(power::set_alarm(utc));
                    None
                }
                Step::Suspend => Some(match report(power::suspend()) {
                    Some(()) => Happening::Woke,
                    None => Happening::Refused,
                }),
                Step::ReadSupply => {
                    let (battery, cable) = report(power::supply()).unwrap_or_default();
                    let read = Happening::Supply { battery: &battery, cable: &cable };
                    steps.extend(self.view.feed(read, &self.now(), &mut self.picture, &self.fonts));
                    None
                }
                Step::End(ending) => return Ok(Some(ending)),
            };
            if let Some(outcome) = outcome {
                steps.extend(self.view.feed(outcome, &self.now(), &mut self.picture, &self.fonts));
            }
        }
        Ok(None)
    }
}

/// Logs the error of an effect the session goes on without.
fn report<T>(outcome: io::Result<T>) -> Option<T> {
    outcome.inspect_err(|error| eprintln!("{error}")).ok()
}

/// Reads every strike in the fonts directory.
fn load_fonts() -> Fonts {
    let directory = Path::new(session::HOME).join(session::FONTS);
    let mut fonts = Fonts::default();
    let entries = fs::read_dir(&directory).map_err(sys::at(&directory));
    for entry in report(entries).into_iter().flatten().flatten() {
        if let Some((face, em)) = face::parse_file_name(&entry.file_name().to_string_lossy())
            && let Some(file) = report(fs::read(entry.path()).map_err(sys::at(&entry.path())))
        {
            fonts.add(face, em, file);
        }
    }
    fonts
}

/// The settings file's text; a file that is not there yet is an empty one.
fn load_settings() -> String {
    let path = Path::new(session::HOME).join(session::SETTINGS);
    match fs::read_to_string(&path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => report(Err(sys::at(&path)(error))).unwrap_or_default(),
        read => read.unwrap_or_default(),
    }
}

/// Runs the interface until it or the console ends the session.
pub fn run() -> io::Result<Ending> {
    let (sender, messages) = mpsc::channel();
    match console::start(sender.clone()) {
        Ok(()) => println!("console started"),
        Err(error) => eprintln!("{error}"),
    }
    let release = Path::new(KERNEL_RELEASE);
    println!("kernel {}", fs::read_to_string(release).map_err(sys::at(release))?.trim_end());
    report(power::set_governor(GOVERNOR));
    let display = Display::open()?;
    let geometry = display.geometry();
    println!("{geometry}");
    let mut app = App {
        view: View::new(Settings::parse(&load_settings()).zone, geometry.width as i32),
        picture: Picture::new(geometry.width as usize, geometry.height as usize, WHITE),
        fonts: load_fonts(),
        display,
        started: Instant::now(),
    };
    if let Some(ending) = app.feed(Happening::Started)? {
        return Ok(ending);
    }
    match input::enable_page_keys() {
        Ok(()) => println!("page keys enabled"),
        Err(error) => eprintln!("{error}"),
    }
    let devices = input::start(&sender)?;
    drop(sender);
    for (node, name) in &devices {
        println!("input {} {name}", node.display());
    }
    let kinds: Vec<Option<Device>> = devices.iter().map(|(_, name)| Device::of_name(name)).collect();
    let tries = Path::new(session::HOME).join(session::TRIES);
    let mut proof = Proof::default();
    loop {
        let message = match messages.recv_timeout(Duration::from_millis(app.view.tick_in(&app.now()))) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "every input ended"));
            }
        };
        if message.is_some() && proof.give() {
            match fs::remove_file(&tries) {
                Ok(()) => println!("session reached"),
                // An earlier session of this boot has cleared the count.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => eprintln!("{}", sys::at(&tries)(error)),
            }
        }
        let happening = match message {
            None => Happening::Tick,
            Some(Message::Event(device, event)) => match kinds[device] {
                Some(kind) => Happening::Event(kind, event),
                None => continue,
            },
            Some(Message::Input(input)) => Happening::Request(input),
            Some(Message::Request) => continue,
            Some(Message::End(ending)) => return Ok(ending),
        };
        if let Some(ending) = app.feed(happening)? {
            return Ok(ending);
        }
    }
}
