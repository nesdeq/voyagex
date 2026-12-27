use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::{Ordering, Reverse};

use crate::base::lines::{FIELD, field};
use crate::base::text;
use crate::codec::{self, png};
use crate::domain::sources::{Kind, Source};
use crate::gfx::drawing;
use crate::gfx::picture::Picture;
use crate::gfx::scale::scale;
use crate::net::http::Url;

/// The directory in the home that holds the articles, and the path of the index.
pub const LIBRARY: &str = "library";
pub const INDEX: &str = "state/index";
const ARTICLE: &str = ".md";
const BRIEF: &str = ".brief.md";
pub const LEAD: &str = ".lead.png";
const FENCE: &str = "---";
/// The fields of an article's front matter.
pub const TITLE: &str = "title";
pub const SOURCE: &str = "source";
pub const AUTHOR: &str = "author";
pub const PUBLISHED: &str = "published";
const URL: &str = "url";
const GUID: &str = "guid";
const WORDS: &str = "words";
pub const PUBLICATION: &str = "publication";
pub const IMAGE: &str = "image";
const HAS_BRIEF: &str = "brief";
const HIDDEN: &str = "hidden";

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

/// The two sections of the front page: what comes by itself, and what is looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Magazines,
    Archives,
}

impl Section {
    pub const ALL: [Self; 2] = [Self::Magazines, Self::Archives];

    /// The section a source belongs to.
    pub fn of(source: Source) -> Self {
        if source.kind() == Kind::Archive { Self::Archives } else { Self::Magazines }
    }

    /// The section's name, as a reader is shown it and as the settings file has it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Magazines => "Magazines & Digests",
            Self::Archives => "Aggregators & Archives",
        }
    }

    pub fn of_title(title: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.title() == title)
    }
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
    /// Where it appeared, where that is not its source.
    pub publication: String,
    /// What tells it from every other article: the key of its page's address, or its path where its file names none.
    pub key: String,
    /// When it was last opened, in seconds of UTC; 0 where it never was.
    pub opened: i64,
    /// Whether the reader took it out of the lists; the page of articles alone still shows it.
    pub is_hidden: bool,
    /// The sources that picked it, which the index's file leaves to the feeds'.
    pub picked: Vec<Source>,
}

/// Whether a file of the library is an article.
pub fn is_article(path: &str) -> bool {
    path.ends_with(ARTICLE) && !path.ends_with(BRIEF)
}

/// The path of an article's file, from its path without the ending.
pub fn article_path(stem: &str) -> String {
    [stem, ARTICLE].concat()
}

/// Whether a file of the library belongs to the article at a path: is the article, its brief or one of its pictures.
pub fn is_part(path: &str, article: &str) -> bool {
    let rest = article.strip_suffix(ARTICLE).and_then(|stem| path.strip_prefix(stem));
    rest.is_some_and(|rest| rest.starts_with('.'))
}

/// The path of the picture an article's lead image is kept ready as, from the article's path.
pub fn lead_path(article: &str) -> Option<String> {
    Some([article.strip_suffix(ARTICLE)?, LEAD].concat())
}

/// Whether a file of the library is a lead image as it is kept ready.
pub fn is_lead(path: &str) -> bool {
    path.ends_with(LEAD)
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
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(".webp"),
        _ => None,
    }
}

/// An image as it was fetched, made ready for a panel of a width: gray, no wider than the panel, as a PNG file.
pub fn lead(image: &[u8], width: usize) -> Option<Vec<u8>> {
    let (wide, high, pixels) = codec::decode(image, width).ok()?;
    let mut picture = Picture::of(wide, high, pixels);
    if wide > width {
        picture = scale(&picture, width, (high * width / wide).max(1));
    }
    Some(png::encode(picture.width(), picture.height(), picture.pixels()))
}

/// A picture within a text as it was fetched, made ready in the same way; a drawing is drawn at the panel's width, or less wide where it would be too high.
pub fn figure(file: &[u8], width: usize) -> Option<Vec<u8>> {
    lead(file, width).or_else(|| {
        let file = core::str::from_utf8(file).ok()?;
        let (wide, high) = drawing::size(file)?;
        let growth = (width as f32 / wide).min((width * drawing::TALLEST) as f32 / high);
        let pixels = |side: f32| ((side * growth + 0.5) as usize).max(1);
        let picture = drawing::paint(file, (pixels(wide), pixels(high)), &|_, _, _| None)?;
        Some(png::encode(picture.width(), picture.height(), picture.pixels()))
    })
}

/// An article's file as it is read: the fields of its front matter, and its body.
#[derive(Default)]
pub struct File<'a> {
    fields: Vec<(&'a str, &'a str)>,
    pub body: &'a str,
}

impl<'a> File<'a> {
    pub fn parse(file: &'a str) -> Option<Self> {
        let rest = file.strip_prefix(FENCE)?.trim_start_matches('\r').strip_prefix('\n')?;
        let (front, body) = rest.split_once("\n---")?;
        let fields = front.lines().filter_map(|line| line.split_once(':'));
        let fields = fields.map(|(name, value)| (name.trim(), value.trim())).collect();
        Some(Self { fields, body: body.trim_start_matches(['\r', '\n']) })
    }

    /// What a field says; nothing where the file has none of the name.
    pub fn field(&self, name: &str) -> &'a str {
        self.fields.iter().find(|(known, _)| *known == name).map_or("", |(_, value)| value)
    }
}

/// An article on its way into its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article<'a> {
    pub title: &'a str,
    /// The source's short name.
    pub source: &'a str,
    /// Where it appeared, where that is not its source.
    pub publication: &'a str,
    pub author: &'a str,
    /// The date it appeared and the day its source brought it, both as `yyyy-mm-dd`.
    pub published: &'a str,
    pub day: &'a str,
    pub url: &'a str,
    pub guid: &'a str,
    /// The name of the lead image's file beside the article's.
    pub image: Option<&'a str>,
    pub body: &'a str,
}

impl Article<'_> {
    /// The path of the article's file from the home, without its ending: the library, the source, the day and the title's slug.
    pub fn stem(&self) -> String {
        format!("{LIBRARY}/{}/{}-{}", self.source, self.day, text::slug(self.title))
    }

    /// The article's file: the front matter, then the body.
    pub fn file(&self) -> String {
        let mut front = format!(
            "{FENCE}\n{TITLE}: {}\n{SOURCE}: {}\n{AUTHOR}: {}\n{PUBLISHED}: {}\n{URL}: {}\n{GUID}: {}\n{WORDS}: {}\n",
            field(self.title),
            self.source,
            field(self.author),
            self.published,
            self.url,
            field(self.guid),
            text::words(self.body),
        );
        if !self.publication.is_empty() {
            front += &format!("{PUBLICATION}: {}\n", field(self.publication));
        }
        front.extend(self.image.map(|image| format!("{IMAGE}: {image}\n")));
        format!("{front}{FENCE}\n\n{}\n", self.body.trim_end())
    }
}

impl Entry {
    /// The entry of an article file that was never opened.
    pub fn of_file(path: &str, file: &str) -> Option<Self> {
        let file = File::parse(file)?;
        Some(Self {
            path: path.into(),
            published: file.field(PUBLISHED).into(),
            source: file.field(SOURCE).into(),
            title: file.field(TITLE).into(),
            author: file.field(AUTHOR).into(),
            words: file.field(WORDS).parse().unwrap_or(0),
            publication: file.field(PUBLICATION).into(),
            key: Url::parse(file.field(URL)).map_or_else(|| path.into(), |url| url.key()),
            ..Self::default()
        })
    }

    /// The day its source brought it, which its file's name begins with.
    fn day(&self) -> &str {
        text::day(self.path.rsplit('/').next().unwrap_or_default()).unwrap_or_default()
    }

    /// What the list is ordered by: the date it is shown with, then the day it came.
    fn dates(&self) -> (&str, &str) {
        (if self.published.is_empty() { self.day() } else { &self.published }, self.day())
    }

    /// How it stands to another in the list, the newest first.
    fn order(&self, other: &Self) -> Ordering {
        other.dates().cmp(&self.dates()).then_with(|| self.title.cmp(&other.title))
    }

    /// Where it appeared, as a reader is shown it.
    pub fn place(&self) -> &str {
        match self.publication.is_empty() {
            true => Source::of_name(&self.source).map_or(&self.source, |source| source.title()),
            false => &self.publication,
        }
    }

    /// Whether a source brought or picked it.
    pub fn is_from(&self, source: Source) -> bool {
        self.source == source.name() || self.picked.contains(&source)
    }

    /// The one section it stands in: the archives' where one of them brought it and no digest picked it.
    pub fn section(&self) -> Section {
        let is_sought = Source::of_name(&self.source).is_some_and(|source| Section::of(source) == Section::Archives);
        let is_delivered = self.picked.iter().any(|source| Section::of(*source) == Section::Magazines);
        if is_sought && !is_delivered { Section::Archives } else { Section::Magazines }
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
        let mut last = || fields.next().unwrap_or_default();
        let (publication, key, opened) = (last().into(), last().into(), last().parse().unwrap_or(0));
        let (is_hidden, picked) = (last() == HIDDEN, Vec::new());
        Some(Self {
            path,
            published,
            source,
            title,
            author,
            words,
            progress,
            has_brief,
            publication,
            key,
            opened,
            is_hidden,
            picked,
        })
    }

    fn line(&self) -> String {
        let progress = match self.progress {
            Progress::Unread => String::new(),
            Progress::Read => "read".into(),
            Progress::Begun(position, far) => format!("{} {} {far}", position.block, position.byte),
        };
        let fields = [
            field(&self.path),
            field(&self.published),
            field(&self.source),
            field(&self.title),
            field(&self.author),
            self.words.to_string(),
            progress,
            if self.has_brief { HAS_BRIEF.into() } else { String::new() },
            field(&self.publication),
            field(&self.key),
            self.opened.to_string(),
            if self.is_hidden { HIDDEN.into() } else { String::new() },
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
        let mut entries: Vec<Entry> = text.lines().filter_map(Entry::parse).collect();
        entries.sort_by(Entry::order);
        Self { entries }
    }

    /// The places of the articles of a section that were opened and are not hidden: first those to go on with, the one opened last on top, then the finished ones, the newest first.
    pub fn opened(&self, section: Section) -> Vec<usize> {
        let is_opened = |entry: &Entry| !entry.is_hidden && entry.progress != Progress::Unread;
        let is_meant = |at: &usize| is_opened(&self.entries[*at]) && self.entries[*at].section() == section;
        let mut opened: Vec<usize> = (0..self.entries.len()).filter(is_meant).collect();
        opened.sort_by_key(|at| match &self.entries[*at] {
            Entry { progress: Progress::Read, .. } => (true, Reverse(0)),
            entry => (false, Reverse(entry.opened)),
        });
        opened
    }

    /// How many articles the magazines and digests brought.
    pub fn delivered(&self) -> usize {
        self.entries.iter().filter(|entry| entry.section() == Section::Magazines).count()
    }

    /// Hides the finished articles, and returns how many that were.
    pub fn hide_finished(&mut self) -> usize {
        let mut count = 0;
        for entry in self.entries.iter_mut().filter(|entry| entry.progress == Progress::Read && !entry.is_hidden) {
            entry.is_hidden = true;
            count += 1;
        }
        count
    }

    /// The index file's text.
    pub fn write(&self) -> String {
        self.entries.iter().map(|entry| entry.line() + "\n").collect()
    }

    /// The article files among the library's that the index does not know, or whose key it does not.
    pub fn missing<'a>(&self, files: &'a [String]) -> Vec<&'a str> {
        let known = self.entries.iter().filter(|entry| !entry.key.is_empty());
        let known: BTreeSet<&str> = known.map(|entry| entry.path.as_str()).collect();
        files.iter().map(String::as_str).filter(|path| is_article(path) && !known.contains(path)).collect()
    }

    /// Takes in an entry at its place, for the one of its path, of which it keeps how far and when it was read and whether it is hidden.
    pub fn add(&mut self, mut entry: Entry) {
        if let Some(at) = self.entries.iter().position(|known| known.path == entry.path) {
            let known = self.entries.remove(at);
            (entry.progress, entry.opened, entry.is_hidden) = (known.progress, known.opened, known.is_hidden);
        }
        self.entries.insert(self.entries.partition_point(|before| before.order(&entry).is_le()), entry);
    }

    /// Drops the entries whose files the library no longer holds.
    pub fn keep(&mut self, files: &[String]) {
        let held: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        self.entries.retain(|entry| held.contains(entry.path.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "---\ntitle: The Long Way Round\nsource: aeon\nauthor: A. Writer\npublished: 2026-12-14\nurl: https://example.org/a\nguid: a1\nwords: 3420\n---\n\nFirst paragraph.\n\nSecond.\n";

    #[test]
    fn article_file_parts() {
        let file = File::parse(FILE).expect("an article file");
        assert_eq!(file.field(TITLE), "The Long Way Round", "the front matter's first field");
        assert_eq!(file.field(URL), "https://example.org/a", "a value keeps its own colons");
        assert_eq!(file.field(IMAGE), "", "a field that is not there says nothing");
        assert_eq!(file.body, "First paragraph.\n\nSecond.\n", "the body begins after the fence");
        assert!(File::parse("No front matter.").is_none(), "a file without the fence is no article");
    }

    #[test]
    fn article_into_its_file() {
        let article = Article {
            title: "The Long Way: Round",
            source: "aeon",
            publication: "",
            author: "A. Writer",
            published: "2026-12-14",
            day: "2026-12-14",
            url: "https://example.org/a",
            guid: "a1",
            image: Some("2026-12-14-the-long-way-round.jpg"),
            body: "First paragraph.\n\nSecond.\n\n",
        };
        let path = article_path(&article.stem());
        assert_eq!(path, "library/aeon/2026-12-14-the-long-way-round.md", "the source, the date and the slug");
        let file = article.file();
        assert!(file.ends_with("image: 2026-12-14-the-long-way-round.jpg\n---\n\nFirst paragraph.\n\nSecond.\n"));
        let entry = Entry::of_file(&path, &file).expect("an article file");
        assert_eq!((entry.title.as_str(), entry.words), ("The Long Way: Round", 3), "it reads back");
        assert_eq!(
            (entry.key.as_str(), entry.place()),
            ("example.org/a", "Aeon"),
            "told by its address, shown by its source"
        );
        let picked = Article { source: "3quarks", publication: "The Review", published: "1996-12-01", ..article };
        assert_eq!(picked.stem(), "library/3quarks/2026-12-14-the-long-way-round", "filed by the day it was picked");
        let entry = Entry::of_file(&article_path(&picked.stem()), &picked.file()).expect("an article file");
        assert_eq!(
            (entry.place(), entry.published.as_str()),
            ("The Review", "1996-12-01"),
            "where and when it appeared"
        );
        let bare = Entry::of_file("library/aeon/b.md", "---\ntitle: B\n---\n\nText.\n").expect("an article file");
        assert_eq!(bare.key, "library/aeon/b.md", "without an address its path tells it");
    }

    #[test]
    fn drawing_is_made_ready_as_wide_as_the_panel() {
        let size = |plane: &str| {
            let file = format!("<svg viewBox=\"0 0 {plane}\"></svg>");
            figure(file.as_bytes(), 10).as_deref().and_then(png::size)
        };
        assert_eq!([size("4 2"), size("1 1000")], [Some((10, 5)), Some((1, 20))], "but no higher than any panel");
        assert_eq!(figure(b"<html>", 10), None);
    }

    #[test]
    fn list_is_ordered_by_the_date_an_article_is_shown_with() {
        let entry =
            |path: &str, published: &str| Entry { path: path.into(), published: published.into(), ..Entry::default() };
        let mut index = Index::default();
        index.add(entry("library/3quarks/2026-12-14-old.md", "1996-12-01"));
        index.add(entry("library/aeon/2026-12-13-a.md", "2026-12-13"));
        index.add(entry("library/aeon/2026-12-12-undated.md", ""));
        index.add(entry("library/3quarks/2026-12-14-picked.md", "2026-12-13"));
        let names = |index: &Index| index.entries.iter().map(|entry| entry.path.clone()).collect::<Vec<_>>();
        let expected =
            ["3quarks/2026-12-14-picked", "aeon/2026-12-13-a", "aeon/2026-12-12-undated", "3quarks/2026-12-14-old"];
        assert_eq!(names(&index), expected.map(|name| format!("library/{name}.md")), "one without a date by its day");
        let turned: String = index.write().lines().rev().map(|line| format!("{line}\n")).collect();
        assert_eq!(names(&Index::parse(&turned)), names(&index), "whatever order its file is in");
    }

    #[test]
    fn article_stands_in_one_section() {
        let entry = |name: &str, source: Source, picked: &[Source], opened: i64| Entry {
            path: format!("library/{}/2026-12-14-{name}.md", source.name()),
            source: source.name().into(),
            title: name.into(),
            picked: picked.into(),
            progress: Progress::Begun(Position::default(), 10),
            opened,
            ..Entry::default()
        };
        let mut index = Index::default();
        index.add(entry("a", Source::Aeon, &[Source::Typewriter], 5));
        index.add(entry("b", Source::ThreeQuarks, &[Source::ThreeQuarks], 9));
        index.add(entry("c", Source::HackerNews, &[Source::HackerNews], 12));
        index.add(entry("d", Source::HackerNews, &[Source::HackerNews, Source::ArtsLetters], 0));
        let [magazines, archives] = Section::ALL;
        let sections: Vec<Section> = index.entries.iter().map(Entry::section).collect();
        assert_eq!(sections, [magazines, magazines, archives, magazines], "what a digest picks is delivered");
        assert_eq!(
            (index.opened(magazines), index.opened(archives)),
            (vec![1, 0, 3], vec![2]),
            "the one opened last first"
        );
        index.entries[1].progress = Progress::Read;
        assert_eq!(index.opened(magazines), [0, 3, 1], "a finished one after those to go on with");
        index.entries[0].progress = Progress::Read;
        assert_eq!(index.opened(magazines), [3, 0, 1], "and several by their date");
        index.entries[3].is_hidden = true;
        index.entries[0].progress = Progress::Unread;
        assert_eq!(index.opened(magazines), [1], "neither one that is hidden nor one that was never opened");
        assert_eq!((index.hide_finished(), index.hide_finished()), (1, 0), "the finished one alone, once");
        assert_eq!((index.opened(magazines), index.opened(archives)), (vec![], vec![2]), "and none that is begun");
        for section in Section::ALL {
            assert_eq!(Section::of_title(section.title()), Some(section));
        }
    }

    #[test]
    fn index_of_before_learns_its_keys() {
        let line = "library/aeon/a.md\t2026-12-14\taeon\tA\tB. C.\t10\tread\t\n";
        let mut index = Index::parse(line);
        assert_eq!(index.entries[0].progress, Progress::Read, "a line without the later fields is read");
        assert_eq!(index.missing(&["library/aeon/a.md".into()]), ["library/aeon/a.md"], "its file is asked for again");
        index.add(Entry::of_file("library/aeon/a.md", FILE).expect("an article file"));
        let entry = &index.entries[0];
        assert_eq!((entry.key.as_str(), entry.progress), ("example.org/a", Progress::Read), "and its progress is kept");
        assert!(index.missing(&["library/aeon/a.md".into()]).is_empty());
    }

    #[test]
    fn index_round_trip() {
        let mut entry = Entry::of_file("library/aeon/2026-12-14-the-long-way-round.md", FILE).expect("an article file");
        assert_eq!((entry.title.as_str(), entry.source.as_str(), entry.words), ("The Long Way Round", "aeon", 3420));
        assert_eq!(entry.progress, Progress::Unread, "a new article is unread");
        entry.progress = Progress::Begun(Position { block: 12, byte: 40 }, 37);
        entry.has_brief = true;
        entry.opened = 1_797_352_861;
        let older =
            Entry { path: "library/quanta/2026-12-01-b.md".into(), published: "2026-12-01".into(), ..Entry::default() };
        let read = Entry { progress: Progress::Read, is_hidden: true, ..older.clone() };
        let mut index = Index::default();
        index.add(read.clone());
        index.add(entry.clone());
        index.add(older);
        assert_eq!(index.entries, [entry, read], "the newest first, and one that comes again as the reader left it");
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
        index.add(Entry { path: "library/aeon/a.md".into(), key: "a".into(), ..Entry::default() });
        index.add(Entry { path: "library/aeon/gone.md".into(), key: "gone".into(), ..Entry::default() });
        assert_eq!(
            index.missing(&files),
            ["library/aeon/b.md"],
            "the article it does not know, no brief and no picture"
        );
        index.keep(&files);
        assert_eq!(index.entries.len(), 1, "an entry whose file is gone is dropped");
        let more = ["library/aeon/a.lead.png", "library/aeon/a.2.svg", "library/aeon/a-b.md", "library/noema/a.md"];
        let parts = files.iter().map(String::as_str).chain(more).filter(|path| is_part(path, "library/aeon/a.md"));
        let expected =
            ["a.md", "a.brief.md", "a.jpg", "a.lead.png", "a.2.svg"].map(|name| format!("library/aeon/{name}"));
        assert_eq!(parts.collect::<Vec<_>>(), expected, "all that is of an article, and nothing of another");
    }
}
