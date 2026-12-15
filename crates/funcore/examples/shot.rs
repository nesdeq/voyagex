//! Renders the reader's screens in every theme into the directory named first, from the workspace's strikes, patterns and fixture articles.

use std::path::{Path, PathBuf};
use std::{env, fs};

use voyagex_funcore::codec::png;
use voyagex_funcore::domain::library::{self, LIBRARY};
use voyagex_funcore::domain::settings::Theme;
use voyagex_funcore::gfx::WHITE;
use voyagex_funcore::gfx::face::{Fonts, file_name};
use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::input::Input;
use voyagex_funcore::session::{EXCEPTIONS, FONTS, HYPHEN, PATTERNS};
use voyagex_funcore::ui::themes;
use voyagex_funcore::ui::view::{Happening, Now, Setup, Stamp, Step, View};

const WIDTH: usize = 1072;
const HEIGHT: usize = 1448;
const FIXTURES: &str = "fixtures";
const STRIKES: &str = "fonts/strikes";
/// The endings of a lead picture's file and of the fixture image it is made from.
const LEAD: &str = ".lead.png";
const IMAGE: &str = ".jpg";
/// 2026-12-15 16:41:01 UTC.
const MOMENT: i64 = 1_797_352_861;
/// The inputs that walk through the screens, each with the name of the picture that is kept after it.
const WALK: [(&str, &str); 16] = [
    ("tap 500 440", "article-1"),
    ("key next", "article-2"),
    ("tap 500 40", "bar"),
    ("tap 535 100", "brief-offer"),
    ("swipe 500 1200 500 300", "article-again"),
    ("swipe 500 1200 500 300", "front-again"),
    ("key power", "sleep"),
    ("key power", "awake"),
    ("tap 500 240", "long-1"),
    ("swipe 900 700 200 700", "long-2"),
    ("tap 900 700", "long-3"),
    ("tap 500 40", "long-bar"),
    ("tap 535 100", "brief-1"),
    ("key next", "brief-2"),
    ("tap 900 700", "brief-3"),
    ("key previous", "brief-2-again"),
];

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
                Step::Log(line) => {
                    println!("  {line}");
                    Vec::new()
                }
                _ => Vec::new(),
            };
            steps.extend(next.into_iter().rev());
        }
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
    let size = env::args().nth(2).unwrap_or_else(|| "1".into());
    assert_eq!(FONTS, "fonts", "the strikes lie in the workspace as on the Kindle");
    for theme in Theme::ALL {
        println!("{}", theme.name());
        let settings = format!("theme {}\nsize {size}\nzone CET-1CEST,M3.5.0,M10.5.0/3\n", theme.name());
        let edition = format!("fetched {MOMENT}\n");
        let setup =
            Setup { settings: &settings, index: "", edition: &edition, patterns: &patterns, exceptions: &exceptions };
        let mut fonts = Fonts::default();
        for kind in themes::strikes(theme) {
            let path = Path::new(STRIKES).join(file_name(kind.face, kind.em));
            fonts.add(
                kind.face,
                kind.em,
                fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())),
            );
        }
        let mut shell = Shell {
            view: View::new(&setup, WIDTH as i32),
            picture: Picture::new(WIDTH, HEIGHT, WHITE),
            fonts,
            files: files.clone(),
        };
        shell.feed(Happening::Started);
        shell.keep(&out.join(format!("{}-front.png", theme.name())));
        for (line, name) in WALK {
            shell.feed(Happening::Request(Input::parse(line).expect("an input's line")));
            shell.keep(&out.join(format!("{}-{name}.png", theme.name())));
        }
    }
}
