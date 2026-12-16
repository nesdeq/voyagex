//! Renders the reader's screens in every theme into the directory named first, from the workspace's strikes, patterns and fixture articles.

use std::path::{Path, PathBuf};
use std::{env, fs};

use voyagex_funcore::codec::png;
use voyagex_funcore::domain::edition::Edition;
use voyagex_funcore::domain::library::{self, INDEX, LEAD, LIBRARY};
use voyagex_funcore::domain::settings::{SIZE_NAMES, Settings, Theme};
use voyagex_funcore::gfx::WHITE;
use voyagex_funcore::gfx::face::{Fonts, MEDIUM, file_name};
use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::input::Input;
use voyagex_funcore::input::keys::Key;
use voyagex_funcore::input::touch::{Gesture, Point};
use voyagex_funcore::session::{EXCEPTIONS, FONTS, HYPHEN, PATTERNS};
use voyagex_funcore::ui::elements::{Canvas, Frame, TARGET};
use voyagex_funcore::ui::keyboard::Keyboard;
use voyagex_funcore::ui::themes;
use voyagex_funcore::ui::view::{Happening, Now, Setup, Stamp, Step, View};

const WIDTH: usize = 1072;
const HEIGHT: usize = 1448;
const FIXTURES: &str = "fixtures";
const STRIKES: &str = "fonts/strikes";
/// The ending of the fixture image a lead picture is made from.
const IMAGE: &str = ".jpg";
/// 2026-12-15 16:41:01 UTC.
const MOMENT: i64 = 1_797_352_861;
const TOP: &str = "tap 500 40";
const LEFT: &str = "tap 60 1400";
const RIGHT: &str = "tap 1000 1400";
const SETTINGS: &str = "settings";
const HOME: &str = "home";
/// The inputs that walk through the screens, each with the name of the picture that is kept after it, where it has one; `row` taps a row of the list that is shown, counted from 1 with the row of state and the groups' names, `home` the way home at the foot, and `settings` the menu's button.
const WALK: [(&str, &str); 46] = [
    ("", "front"),
    ("row 6", "article"),
    (RIGHT, "brief-offer"),
    (LEFT, ""),
    (LEFT, "front-read"),
    ("key power", "sleep"),
    ("key power", "awake"),
    ("row 5", "long-1"),
    ("swipe 900 700 200 700", "long-2"),
    (RIGHT, "brief-1"),
    ("key next", "brief-2"),
    (LEFT, ""),
    (TOP, "menu"),
    ("tap 800 200", "menu-light"),
    ("tap 500 1200", "menu-closed"),
    (LEFT, "front-begun"),
    ("key next", "front-2"),
    (RIGHT, "archives"),
    ("row 5", "text-1"),
    (LEFT, ""),
    ("row 1", "shelf-hackernews"),
    (RIGHT, "archive-hackernews"),
    (LEFT, ""),
    (LEFT, ""),
    ("row 2", "archive-typewriter"),
    ("row 2", "shelf-typewriter"),
    (LEFT, ""),
    (LEFT, ""),
    ("row 3", "archive-textfiles"),
    ("row 2", "shelf-textfiles"),
    ("row 3", "text-awaited"),
    (TOP, "menu-busy"),
    ("tap 500 1200", ""),
    (HOME, "archives-home"),
    (TOP, ""),
    (SETTINGS, "settings"),
    ("row 1", "settings-theme"),
    (LEFT, ""),
    ("row 2", "settings-sources"),
    ("row 3", "settings-source"),
    (LEFT, ""),
    (LEFT, ""),
    ("row 4", "settings-wifi"),
    (LEFT, ""),
    ("row 5", "settings-device"),
    (LEFT, ""),
];
/// The columns a rule crosses that parts two rows, its most pixels, and the lightest gray it is drawn in.
const ACROSS: core::ops::Range<usize> = 200..872;
const THICK: usize = 8;
const RULE: u8 = 0x66;
/// The bytes free on a userstore and those it holds, as on the Kindle.
const STORAGE: (u64, u64) = (2_890_000_000, 3_260_000_000);

struct Shell {
    view: View,
    picture: Picture,
    fonts: Fonts,
    files: Vec<String>,
}

impl Shell {
    /// Tells the interface what happened and does its steps as far as a host can.
    fn feed(&mut self, happening: Happening) {
        let now = Now { wall: Stamp { seconds: MOMENT, micros: 0 }, up: 0 };
        let mut steps = self.view.feed(happening, &now, &mut self.picture, &self.fonts);
        steps.reverse();
        while let Some(step) = steps.pop() {
            let next = match step {
                Step::List => {
                    let files = self.files.clone();
                    self.view.feed(Happening::Listed(&files), &now, &mut self.picture, &self.fonts)
                }
                Step::Read(path) => {
                    // The fixtures hold a lead image as a fetch would get it; what a fetch keeps ready of it is made here.
                    let bytes = match path.strip_suffix(LEAD) {
                        Some(stem) => fs::read(Path::new(FIXTURES).join([stem, IMAGE].concat()))
                            .ok()
                            .and_then(|image| library::lead(&image, WIDTH)),
                        None => fs::read(Path::new(FIXTURES).join(&path)).ok(),
                    };
                    let bytes = bytes.unwrap_or_default();
                    self.view.feed(
                        Happening::Loaded { path: &path, bytes: &bytes },
                        &now,
                        &mut self.picture,
                        &self.fonts,
                    )
                }
                Step::Suspend => self.view.feed(Happening::Refused, &now, &mut self.picture, &self.fonts),
                Step::ReadStorage => {
                    let (free, total) = STORAGE;
                    self.view.feed(Happening::Storage { free, total }, &now, &mut self.picture, &self.fonts)
                }
                Step::LoadFonts(theme, size) => {
                    self.fonts = strikes(theme, size);
                    self.view.feed(Happening::FontsLoaded, &now, &mut self.picture, &self.fonts)
                }
                Step::Log(line) => {
                    println!("  {line}");
                    Vec::new()
                }
                _ => Vec::new(),
            };
            steps.extend(next.into_iter().rev());
        }
    }

    /// Taps a row of the list that is shown, a little above the rule that ends it; one that the page does not hold is looked for on the next.
    fn tap_row(&mut self, theme: Theme, row: usize) {
        let is_ruled = |line: &[u8]| line[ACROSS].iter().all(|pixel| *pixel <= RULE);
        let lines: Vec<bool> = self.picture.pixels().chunks(WIDTH).map(is_ruled).collect();
        let mut rules = Vec::new();
        let mut at = 0;
        for run in lines.chunk_by(|one, other| one == other) {
            at += run.len();
            // Terminal's title band is no rule, nor is what its words leave of it.
            let is_band = theme == Theme::Terminal && at <= TARGET as usize;
            if run[0] && run.len() <= THICK && !is_band {
                rules.push(at as i32);
            }
        }
        // The rules of the chrome over the list and under it; Terminal's foot has one where it holds the sections, which leave half of the last line light.
        let (above, below) = match theme {
            Theme::Terminal => (0, usize::from(!lines[HEIGHT - 1])),
            Theme::Book => (1, 1),
            Theme::Newspaper => (2, 1),
            Theme::Mac => (3, 1),
        };
        let held = rules.len().saturating_sub(above + below);
        assert!(held > 0, "{}: a list is shown", theme.name());
        if row > held {
            self.feed(Happening::Request(Input::Key(Key::Next)));
            // The row of state and the group's name stand on every page.
            return self.tap_row(theme, row - held + 2);
        }
        let at = Point { x: WIDTH as i32 / 2, y: rules[above + row - 1] - TARGET / 3 };
        self.feed(Happening::Request(Input::Gesture(Gesture::Tap(at))));
    }

    /// Taps the menu's button, which stands over the black edge the menu ends in.
    fn tap_settings(&mut self) {
        let is_edge = |line: &[u8]| line.iter().all(|pixel| *pixel == 0);
        let edge = self.picture.pixels().chunks(WIDTH).position(is_edge).expect("the menu is open");
        let at = Point { x: WIDTH as i32 / 2, y: edge as i32 - TARGET / 2 };
        self.feed(Happening::Request(Input::Gesture(Gesture::Tap(at))));
    }

    /// Taps the way home, which every screen has at the same place.
    fn tap_home(&mut self) {
        let look = themes::look(self.view.settings().theme, self.view.settings().size);
        let mut picture = self.picture.clone();
        let mut canvas = Canvas { picture: &mut picture, fonts: &self.fonts, look: &look };
        let home = canvas.frame(&Frame::default()).taps.home;
        let at = Point { x: home.left + home.width / 2, y: home.top + home.height / 2 };
        self.feed(Happening::Request(Input::Gesture(Gesture::Tap(at))));
    }

    fn keep(&self, file: &Path) {
        fs::write(file, png::encode(WIDTH, HEIGHT, self.picture.pixels())).expect("the picture's file");
    }
}

fn files_under(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        match entry.path() {
            path if path.is_dir() => files_under(&path, found),
            path => found.push(path),
        }
    }
}

/// The strikes a theme sets something in at a text size, from the workspace.
fn strikes(theme: Theme, size: usize) -> Fonts {
    let mut fonts = Fonts::default();
    for kind in themes::strikes(theme, size) {
        let path = Path::new(STRIKES).join(file_name(kind.face, kind.em));
        let file = fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        fonts.add(kind.face, kind.em, file);
    }
    fonts
}

fn main() {
    let out = PathBuf::from(env::args().nth(1).expect("the directory the pictures go to"));
    fs::create_dir_all(&out).expect("the directory");
    let mut found = Vec::new();
    files_under(&Path::new(FIXTURES).join(LIBRARY), &mut found);
    found.sort();
    let files: Vec<String> = found
        .iter()
        .filter_map(|path| path.strip_prefix(FIXTURES).ok())
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let hyphen = |name: &str| fs::read_to_string(Path::new(HYPHEN).join(name)).unwrap_or_default();
    let (patterns, exceptions) = (hyphen(PATTERNS), hyphen(EXCEPTIONS));
    let index = fs::read_to_string(Path::new(FIXTURES).join(INDEX)).expect("the fixtures' index");
    let name = env::args().nth(2).unwrap_or_else(|| SIZE_NAMES[MEDIUM].into());
    let size = SIZE_NAMES.iter().position(|known| *known == name).expect("the name of a text size");
    assert_eq!(FONTS, "fonts", "the strikes lie in the workspace as on the Kindle");
    for theme in Theme::ALL {
        println!("{}", theme.name());
        let zone_rule = "CET-1CEST,M3.5.0,M10.5.0/3".into();
        let settings = Settings { theme, size, zone_rule, ..Settings::default() }.write();
        let edition = Edition { fetched: MOMENT, kept: 6, failed: 0, closed: 2 }.write();
        let setup = Setup {
            settings: &settings,
            index: &index,
            edition: &edition,
            patterns: &patterns,
            exceptions: &exceptions,
        };
        let mut shell = Shell {
            view: View::new(&setup, WIDTH as i32),
            picture: Picture::new(WIDTH, HEIGHT, WHITE),
            fonts: strikes(theme, size),
            files: files.clone(),
        };
        shell.feed(Happening::Started);
        for (line, name) in WALK {
            match line.strip_prefix("row ") {
                Some(row) => shell.tap_row(theme, row.parse().expect("a row's number")),
                None if line == SETTINGS => shell.tap_settings(),
                None if line == HOME => shell.tap_home(),
                None => Input::parse(line).into_iter().for_each(|input| shell.feed(Happening::Request(input))),
            }
            if !name.is_empty() {
                shell.keep(&out.join(format!("{}-{name}.png", theme.name())));
            }
        }
        // The first start: nothing is kept and the edition is due; then its articles come one by one.
        let empty = Setup { index: "", edition: "", ..setup };
        let (view, fonts) = (View::new(&empty, WIDTH as i32), strikes(theme, size));
        let mut first = Shell { view, picture: Picture::new(WIDTH, HEIGHT, WHITE), fonts, files: Vec::new() };
        first.feed(Happening::Started);
        first.keep(&out.join(format!("{}-first-empty.png", theme.name())));
        for count in 1..=files.len() {
            first.files = files[..count].into();
            first.feed(Happening::Told);
        }
        first.keep(&out.join(format!("{}-first-filled.png", theme.name())));
        // The keyboard stands behind a scan, which the host has none of.
        let look = themes::look(theme, shell.view.settings().size);
        let mut canvas = Canvas { picture: &mut shell.picture, fonts: &shell.fonts, look: &look };
        let mut keyboard = Keyboard::default();
        keyboard.typed = "opensesame".into();
        keyboard.paint(&mut canvas, "Wi-Fi", "Passphrase of Home", "join");
        shell.keep(&out.join(format!("{}-keyboard.png", theme.name())));
    }
}
