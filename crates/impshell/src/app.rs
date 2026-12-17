use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use voyagex_funcore::domain::power::GOVERNOR;
use voyagex_funcore::domain::settings::{SETTINGS, Theme};
use voyagex_funcore::domain::work::NO_WORKER;
use voyagex_funcore::domain::{edition, library};
use voyagex_funcore::gfx::WHITE;
use voyagex_funcore::gfx::face::{self, Fonts};
use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::input::Device;
use voyagex_funcore::session::{self, Ending, Proof};
use voyagex_funcore::ui::themes;
use voyagex_funcore::ui::view::{Happening, Now, Setup, Stamp, Step, View};

use crate::display::Display;
use crate::sys::report;
use crate::worker::Ask;
use crate::{Message, console, input, power, storage, sys, wifi, worker};

const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";

/// The text of a file in the home, empty where it is not read.
fn text(path: &str) -> String {
    report(storage::text(path)).unwrap_or_default()
}

/// The interface with what its steps act on.
struct App {
    view: View,
    picture: Picture,
    fonts: Fonts,
    display: Display,
    started: Instant,
    /// What the worker is asked for goes here.
    worker: Sender<Ask>,
    /// The console's wait for the input that is being taken; letting go of it ends the wait.
    taken: Option<Sender<()>>,
}

impl App {
    fn now(&self) -> Now {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Now {
            wall: Stamp { seconds: wall.as_secs() as i64, micros: wall.subsec_micros() },
            up: self.started.elapsed().as_millis() as u64,
        }
    }

    fn tell(&mut self, happening: Happening) -> Vec<Step> {
        self.view.feed(happening, &self.now(), &mut self.picture, &self.fonts)
    }

    /// Tells the interface what happened and does what it asks for; returns the ending it asks for.
    fn feed(&mut self, happening: Happening) -> io::Result<Option<Ending>> {
        let mut steps = VecDeque::from(self.tell(happening));
        while let Some(step) = steps.pop_front() {
            let next = match step {
                Step::Log(line) => {
                    println!("{line}");
                    Vec::new()
                }
                Step::Show(refresh) => {
                    self.display.show(&self.picture, &refresh)?;
                    Vec::new()
                }
                Step::Light(level) => {
                    report(power::set_light(level));
                    Vec::new()
                }
                Step::Alarm(utc) => {
                    report(power::set_alarm(utc));
                    Vec::new()
                }
                Step::Suspend => {
                    // The console answers before the Kindle sleeps: a suspend takes the port with it.
                    self.taken = None;
                    let slept = report(power::suspend());
                    // Taken or refused, a suspend ends with the kernel probing the Wi-Fi chip's slot.
                    wifi::probed();
                    match slept {
                        Some(()) => self.tell(Happening::Woke),
                        None => self.tell(Happening::Refused),
                    }
                }
                Step::ReadSupply => {
                    let (battery, cable) = report(power::supply()).unwrap_or_default();
                    self.tell(Happening::Supply { battery: &battery, cable: &cable })
                }
                Step::List => {
                    let files = report(storage::list(library::LIBRARY)).unwrap_or_default();
                    self.tell(Happening::Listed(&files))
                }
                Step::Read(path) => {
                    let bytes = report(storage::read(&path)).unwrap_or_default();
                    self.tell(Happening::Loaded { path: &path, bytes: &bytes })
                }
                Step::Write(path, text) => {
                    report(storage::write(&path, text.as_bytes()));
                    Vec::new()
                }
                Step::Delete(path) => {
                    report(storage::delete(&path));
                    Vec::new()
                }
                Step::Work(job) => match self.worker.send(Ask::Do(job.clone())) {
                    Ok(()) => Vec::new(),
                    Err(_) => self.tell(Happening::Worked { job: &job, outcome: Err(NO_WORKER) }),
                },
                Step::Stop(order) => {
                    let _ = self.worker.send(Ask::Stop(order));
                    Vec::new()
                }
                Step::ReadStorage => {
                    let (free, total) = report(storage::space()).unwrap_or_default();
                    self.tell(Happening::Storage { free, total })
                }
                Step::LoadFonts(theme, size) => {
                    self.fonts = load_fonts(theme, size);
                    self.tell(Happening::FontsLoaded)
                }
                Step::End(ending) => return Ok(Some(ending)),
            };
            steps.extend(next);
        }
        Ok(None)
    }
}

/// Reads the strikes a theme sets something in at a text size.
fn load_fonts(theme: Theme, size: usize) -> Fonts {
    let directory = Path::new(session::HOME).join(session::FONTS);
    let mut fonts = Fonts::default();
    for kind in themes::strikes(theme, size) {
        let path = directory.join(face::file_name(kind.face, kind.em));
        if let Some(file) = report(fs::read(&path).map_err(sys::at(&path))) {
            fonts.add(kind.face, kind.em, file);
        }
    }
    fonts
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
    let hyphen = |name: &str| text(&format!("{}/{name}", session::HYPHEN));
    let setup = Setup {
        settings: &text(SETTINGS),
        index: &text(library::INDEX),
        edition: &text(edition::LAST),
        patterns: &hyphen(session::PATTERNS),
        exceptions: &hyphen(session::EXCEPTIONS),
    };
    let view = View::new(&setup, geometry.width as i32);
    match input::enable_page_keys() {
        Ok(()) => println!("page keys enabled"),
        Err(error) => eprintln!("{error}"),
    }
    let devices = input::start(&sender)?;
    for (node, name) in &devices {
        println!("input {} {name}", node.display());
    }
    let kinds: Vec<Option<Device>> = devices.iter().map(|(_, name)| Device::of_name(name)).collect();
    let mut app = App {
        fonts: load_fonts(view.settings().theme, view.settings().size),
        view,
        picture: Picture::new(geometry.width as usize, geometry.height as usize, WHITE),
        display,
        started: Instant::now(),
        worker: worker::start(sender, geometry.width as usize)?,
        taken: None,
    };
    if let Some(ending) = app.feed(Happening::Started)? {
        return Ok(ending);
    }
    let tries = Path::new(session::HOME).join(session::TRIES);
    let mut proof = Proof::default();
    loop {
        let message = match messages.recv_timeout(Duration::from_millis(app.view.tick_in(&app.now()))) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "every sender ended"));
            }
        };
        let is_from_outside = !matches!(message, None | Some(Message::Told | Message::Worked(..) | Message::Quiet));
        if is_from_outside && proof.give() {
            match fs::remove_file(&tries) {
                Ok(()) => println!("session reached"),
                // An earlier session of this boot has cleared the count.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => eprintln!("{}", sys::at(&tries)(error)),
            }
        }
        let (job, outcome);
        let happening = match message {
            None => Happening::Tick,
            Some(Message::Event(device, event)) => match kinds[device] {
                Some(kind) => Happening::Event(kind, event),
                None => continue,
            },
            Some(Message::Input(input, taken)) => {
                app.taken = Some(taken);
                Happening::Request(input)
            }
            Some(Message::Request) => continue,
            Some(Message::Fetch) => Happening::FetchAsked,
            Some(Message::Told) => Happening::Told,
            Some(Message::Quiet) => Happening::Quiet,
            Some(Message::Worked(done, how)) => {
                (job, outcome) = (done, how);
                Happening::Worked { job: &job, outcome: outcome.as_deref().map_err(String::as_str) }
            }
            Some(Message::End(ending)) => {
                app.feed(Happening::Leaving)?;
                return Ok(ending);
            }
        };
        let ending = app.feed(happening)?;
        app.taken = None;
        if let Some(ending) = ending {
            return Ok(ending);
        }
    }
}
