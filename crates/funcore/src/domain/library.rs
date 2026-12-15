use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::base::text;
use crate::codec::{jpeg, png};
use crate::gfx::picture::Picture;
use crate::gfx::scale::scale;

/// The directory in the home that holds the articles, and the path of the index.
pub const LIBRARY: &str = "library";
pub const INDEX: &str = "state/index";
const ARTICLE: &str = ".md";
const BRIEF: &str = ".brief.md";
const LEAD: &str = ".lead.png";
const FENCE: &str = "---";
const FIELD: char = '\t';
const HAS_BRIEF: &str = "brief";

/// Where in an article the reader is: a block and a byte of its text, which hold across looks and sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub block: usize,
    pub byte: usize,
}

/// How far an article is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Progress {
    #[default]
    Unread,
    /// At this position, this many hundredths of the way.
    Begun(Position, u8),
    Read,
}

/// What the index keeps of an article.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The article's file, from the home.
    pub path: String,
    pub published: String,
    pub source: String,
    pub title: String,
    pub author: String,
    pub words: u32,
    pub progress: Progress,
    pub has_brief: bool,
}

/// Whether a file of the library is an article.
pub fn is_article(path: &str) -> bool {
    path.ends_with(ARTICLE) && !path.ends_with(BRIEF)
}

/// The path of the picture an article's lead image is kept ready as, from the article's path.
pub fn lead_path(article: &str) -> Option<String> {
    Some([article.strip_suffix(ARTICLE)?, LEAD].concat())
}

/// The path an article's brief is kept at, from the article's path.
pub fn brief_path(article: &str) -> Option<String> {
    Some([article.strip_suffix(ARTICLE)?, BRIEF].concat())
}

/// Whether a file of the library is a brief.
pub fn is_brief(path: &str) -> bool {
    path.ends_with(BRIEF)
}

/// The ending of the file an image is kept in as it was fetched; none for a kind that is not read.
pub fn image_ending(image: &[u8]) -> Option<&'static str> {
    match image {
        [0xFF, 0xD8, ..] => Some(".jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some(".png"),
        _ => None,
    }
}

/// An image as it was fetched, made ready for a panel of a width: gray, no wider than the panel, as a PNG file.
pub fn lead(image: &[u8], width: usize) -> Option<Vec<u8>> {
    let (wide, high, pixels) = jpeg::decode(image, width).or_else(|_| png::decode(image)).ok()?;
    let picture = Picture::of(wide, high, pixels);
    let picture = if wide > width { scale(&picture, width, (high * width / wide).max(1)) } else { picture };
    Some(png::encode(picture.width(), picture.height(), picture.pixels()))
}

/// An article file's front matter as keys and values, and its body.
pub fn split(file: &str) -> Option<(Vec<(&str, &str)>, &str)> {
    let rest = file.strip_prefix(FENCE)?.trim_start_matches('\r').strip_prefix('\n')?;
    let (front, body) = rest.split_once("\n---")?;
    let fields = front.lines().filter_map(|line| line.split_once(':')).map(|(key, value)| (key.trim(), value.trim()));
    Some((fields.collect(), body.trim_start_matches(['\r', '\n'])))
}

/// An article on its way into its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article<'a> {
    pub title: &'a str,
    /// The source's short name.
    pub source: &'a str,
    pub author: &'a str,
    /// The date as `yyyy-mm-dd`.
    pub published: &'a str,
    pub url: &'a str,
    pub guid: &'a str,
    /// The name of the lead image's file beside the article's.
    pub image: Option<&'a str>,
    pub body: &'a str,
}

impl Article<'_> {
    /// The path of the article's file from the home, without its ending: the library, the source, the date and the title's slug.
    pub fn stem(&self) -> String {
        format!("{LIBRARY}/{}/{}-{}", self.source, self.published, text::slug(self.title))
    }

    pub fn path(&self) -> String {
        self.stem() + ARTICLE
    }

    /// The article's file: the front matter, then the body.
    pub fn file(&self) -> String {
        let line = |text: &str| text.replace(['\n', '\r'], " ");
        let mut front = format!(
            "{FENCE}\ntitle: {}\nsource: {}\nauthor: {}\npublished: {}\nurl: {}\nguid: {}\nwords: {}\n",
            line(self.title),
            self.source,
            line(self.author),
            self.published,
            self.url,
            line(self.guid),
            text::words(self.body),
        );
        front.extend(self.image.map(|image| format!("image: {image}\n")));
        format!("{front}{FENCE}\n\n{}\n", self.body.trim_end())
    }
}

impl Entry {
    /// The entry of an article file that was never opened.
    pub fn of_file(path: &str, file: &str) -> Option<Self> {
        let (fields, _) = split(file)?;
        let field = |name: &str| fields.iter().find(|(key, _)| *key == name).map_or("", |(_, value)| value).to_string();
        Some(Self {
            path: path.into(),
            published: field("published"),
            source: field("source"),
            title: field("title"),
            author: field("author"),
            words: field("words").parse().unwrap_or(0),
            ..Self::default()
        })
    }

    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split(FIELD);
        let mut text = || fields.next().map(String::from);
        let (path, published, source, title, author) = (text()?, text()?, text()?, text()?, text()?);
        let words = fields.next()?.parse().ok()?;
        let progress = match fields.next()? {
            "" => Progress::Unread,
            "read" => Progress::Read,
            begun => {
                let mut numbers = begun.split(' ').map(|number| number.parse::<usize>().ok());
                let (block, byte, far) = (numbers.next()??, numbers.next()??, numbers.next()??);
                Progress::Begun(Position { block, byte }, far.min(100) as u8)
            }
        };
        let has_brief = fields.next()? == HAS_BRIEF;
        Some(Self { path, published, source, title, author, words, progress, has_brief })
    }

    fn line(&self) -> String {
        let clean = |text: &str| text.replace([FIELD, '\n', '\r'], " ");
        let progress = match self.progress {
            Progress::Unread => String::new(),
            Progress::Read => "read".into(),
            Progress::Begun(position, far) => format!("{} {} {far}", position.block, position.byte),
        };
        let fields = [
            clean(&self.path),
            clean(&self.published),
            clean(&self.source),
            clean(&self.title),
            clean(&self.author),
            self.words.to_string(),
            progress,
            if self.has_brief { HAS_BRIEF.into() } else { String::new() },
        ];
        fields.join(&FIELD.to_string())
    }
}

/// The articles of the library, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Index {
    pub entries: Vec<Entry>,
}

impl Index {
    /// Reads the index file; a line that is not an entry's is left out.
    pub fn parse(text: &str) -> Self {
        Self { entries: text.lines().filter_map(Entry::parse).collect() }
    }

    /// The index file's text.
    pub fn write(&self) -> String {
        self.entries.iter().map(|entry| entry.line() + "\n").collect()
    }

    /// The article files among the library's that the index does not know.
    pub fn missing<'a>(&self, files: &'a [String]) -> Vec<&'a str> {
        let is_known = |path: &str| self.entries.iter().any(|entry| entry.path == path);
        files.iter().map(String::as_str).filter(|path| is_article(path) && !is_known(path)).collect()
    }

    /// Takes in an entry in place of the one of its path, and puts the newest first.
    pub fn add(&mut self, entry: Entry) {
        self.entries.retain(|known| known.path != entry.path);
        self.entries.push(entry);
        self.entries.sort_by(|a, b| b.published.cmp(&a.published).then_with(|| a.title.cmp(&b.title)));
    }

    /// Drops the entries whose files the library no longer holds.
    pub fn keep(&mut self, files: &[String]) {
        self.entries.retain(|entry| files.contains(&entry.path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "---\ntitle: The Long Way Round\nsource: aeon\nauthor: A. Writer\npublished: 2026-12-14\nurl: https://example.org/a\nguid: a1\nwords: 3420\n---\n\nFirst paragraph.\n\nSecond.\n";

    #[test]
    fn article_file_parts() {
        let (fields, body) = split(FILE).expect("an article file");
        assert_eq!(fields[0], ("title", "The Long Way Round"), "the front matter's first field");
        assert_eq!(fields[4], ("url", "https://example.org/a"), "a value keeps its own colons");
        assert_eq!(body, "First paragraph.\n\nSecond.\n", "the body begins after the fence");
        assert_eq!(split("No front matter."), None, "a file without the fence is no article");
    }

    #[test]
    fn article_into_its_file() {
        let article = Article {
            title: "The Long Way: Round",
            source: "aeon",
            author: "A. Writer",
            published: "2026-12-14",
            url: "https://example.org/a",
            guid: "a1",
            image: Some("2026-12-14-the-long-way-round.jpg"),
            body: "First paragraph.\n\nSecond.\n\n",
        };
        assert_eq!(
            article.path(),
            "library/aeon/2026-12-14-the-long-way-round.md",
            "the source, the date and the slug"
        );
        let file = article.file();
        assert!(file.ends_with("image: 2026-12-14-the-long-way-round.jpg\n---\n\nFirst paragraph.\n\nSecond.\n"));
        let entry = Entry::of_file(&article.path(), &file).expect("an article file");
        assert_eq!((entry.title.as_str(), entry.words), ("The Long Way: Round", 3), "it reads back");
    }

    #[test]
    fn index_round_trip() {
        let mut entry = Entry::of_file("library/aeon/2026-12-14-the-long-way-round.md", FILE).expect("an article file");
        assert_eq!((entry.title.as_str(), entry.source.as_str(), entry.words), ("The Long Way Round", "aeon", 3420));
        assert_eq!(entry.progress, Progress::Unread, "a new article is unread");
        entry.progress = Progress::Begun(Position { block: 12, byte: 40 }, 37);
        entry.has_brief = true;
        let older =
            Entry { path: "library/quanta/2026-12-01-b.md".into(), published: "2026-12-01".into(), ..Entry::default() };
        let read = Entry { progress: Progress::Read, ..older.clone() };
        let mut index = Index::default();
        index.add(read.clone());
        index.add(entry.clone());
        assert_eq!(index.entries, [entry, read], "the newest first");
        let text = index.write();
        assert_eq!(text.lines().count(), 2, "a line an entry");
        assert_eq!(Index::parse(&text), index, "the file reads back as what wrote it");
        assert_eq!(Index::parse("not an entry\n").entries, [], "another line is none");
    }

    #[test]
    fn index_follows_the_library() {
        let files: Vec<String> =
            ["library/aeon/a.md", "library/aeon/a.brief.md", "library/aeon/a.jpg", "library/aeon/b.md"]
                .map(String::from)
                .into();
        let mut index = Index::default();
        index.add(Entry { path: "library/aeon/a.md".into(), ..Entry::default() });
        index.add(Entry { path: "library/aeon/gone.md".into(), ..Entry::default() });
        assert_eq!(
            index.missing(&files),
            ["library/aeon/b.md"],
            "the article it does not know, no brief and no picture"
        );
        index.keep(&files);
        assert_eq!(index.entries.len(), 1, "an entry whose file is gone is dropped");
    }
}
