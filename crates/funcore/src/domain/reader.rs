mod paper;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::base::lines::FIELD_MOST;
use crate::base::{text, time};
use crate::domain::sources::Source;
use crate::format::html::{self, Token, is_among};
use crate::format::json::{self, Value};
use crate::format::markdown::{self, Kind, LOWERED, RAISED, Style};
use crate::format::{TEXT_MOST, plain};

/// The elements that never hold an article's own text: pictures with their captions, asides, forms, and what is no text at all.
const DROPPED: [&str; 12] =
    ["figure", "aside", "script", "style", "form", "button", "iframe", "nav", "svg", "noscript", "footer", "table"];
/// The elements that have no content and so no closing tag.
const VOID: [&str; 9] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "wbr"];
const VOID_HEAD: [&str; 4] = ["link", "meta", "source", "track"];
/// The elements whose beginning ends a paragraph that was left open.
const BLOCKS: [&str; 17] = [
    "p",
    "div",
    "ul",
    "ol",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "section",
    "article",
    "hr",
    "table",
    "pre",
];
const PARAGRAPH: &str = "p";
const HEADINGS: [&str; 4] = ["h1", "h2", "h3", "h4"];
/// Characters that only tell a browser where a word may break or how a sign is drawn: the soft hyphen, the joiners, the byte order mark, the variation selectors.
const UNSEEN: [char; 8] =
    ['\u{AD}', '\u{200B}', '\u{200C}', '\u{200D}', '\u{2060}', '\u{FEFF}', '\u{FE0E}', '\u{FE0F}'];
/// A paragraph that says this and nothing else stands over one.
const NOTICE: &str = "Advertisement";
/// The words that begin the classes of what stands inside an article on pages at large and is none of it.
const FOREIGN: [&str; 8] = [
    "pullquote",
    "subscription-widget",
    "newsletter",
    "in-article-newsletter",
    "widget",
    "related",
    "author-box",
    "instagram-media",
];
/// The class of what a page holds a second time for another medium.
const HIDDEN: &str = "hidden";
/// The part of a page's words in paragraphs that the element with its article holds at least, as a fraction: 79 to 100 in a hundred on 27 pages of as many publications (measured).
const SHARE: (usize, usize) = (3, 4);
/// A piece of fewer words is a picture with a caption or a notice: those had up to 10, the shortest article 786 (measured on the same pages).
const LEAST_WORDS: usize = 100;
/// The name under which a page's data tells how many words its article has.
const WORD_COUNT: &str = "wordcount";
const LINKED_DATA: &str = "application/ld+json";
/// The section whose name publications set before the titles of what stands in it.
const SECTION: &str = "Opinion";
/// What parts an article's title from the names of its author, its publication and its section in a page's title.
const BETWEEN: [&str; 5] = [" | ", " - ", " \u{2014} ", " \u{B7} ", ", by "];
/// How a block begins that names the author over an article's text; it is among its first blocks, and the name has no more words than this.
const BYLINE: &str = "By ";
const BYLINE_BLOCKS: usize = 5;
const BYLINE_WORDS: usize = 6;
/// The folders that the pages of authors lie in.
const AUTHORS: [&str; 2] = ["author", "authors"];
/// The classes of what a thread of Hacker News begins with and of a comment's text, and what the address of who wrote one begins with.
const POST: &str = "toptext";
const COMMENT: &str = "commtext";
const USER: &str = "user?id=";

pub const NO_ARTICLE: &str = "holds no article";
pub const CUT: &str = "holds only the beginning of its article";
const TOO_LONG: &str = "holds a text that is too long to be shown";

/// For a source whose pages are known: the word that begins a class of the element that holds an article's text, and the words that begin the classes of what inside it is none: advertisements, pull quotes, authors' notes, calls to subscribe.
fn layout(source: Source) -> Option<(&'static str, &'static [&'static str])> {
    match source {
        Source::Quanta => Some(("post__content", &["related-list"])),
        Source::Nautilus => Some(("PostContent_content", &["AscendiumAdUnit"])),
        Source::Noema => Some(("entry-content", &["bio-block", "eos-subscribe"])),
        Source::Aeon => Some(("has-dropcap", &["pullquote"])),
        Source::NPlusOne => Some(("post-wrapper", &[])),
        Source::ThreeQuarks | Source::ArtsLetters | Source::Typewriter | Source::TextFiles | Source::HackerNews => None,
    }
}

/// A picture within a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Figure {
    /// One that lies at this address.
    At(String),
    /// One that the page itself draws: its file.
    Drawn(String),
}

/// What a page gives of its article; what it does not tell is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extract {
    pub title: String,
    pub author: String,
    pub publication: String,
    /// The date it appeared, as `yyyy-mm-dd`.
    pub published: String,
    /// The address the page names as its own.
    pub address: String,
    /// The address of the lead image.
    pub image: Option<String>,
    /// The pictures within the text, which names each by its place among them, from 1 on.
    pub pictures: Vec<Figure>,
    /// The article's text as Markdown.
    pub markdown: String,
    pub words: usize,
}

/// What is kept of an open element: its place among the page's elements, whether it is one that holds an article's text, one that is dropped or one that is written, and whether it is a paragraph or a part of a line of one.
#[derive(Default)]
struct Element {
    at: usize,
    is_body: bool,
    is_dropped: bool,
    is_written: bool,
    in_paragraph: bool,
}

/// The elements that are open while a page's tags are read.
#[derive(Default)]
struct Open<'a> {
    elements: html::Open<'a, Element>,
    count: usize,
    /// How many of the open ones hold an article's text, and are dropped: elements that are never closed may be many.
    bodies: usize,
    dropped: usize,
}

impl<'a> Open<'a> {
    fn is_dropping(&self) -> bool {
        self.dropped > 0
    }

    fn in_body(&self) -> bool {
        self.bodies > 0
    }

    /// Whether what follows is an article's text.
    fn is_writing(&self) -> bool {
        self.in_body() && !self.is_dropping()
    }

    /// Opens an element that has a closing tag.
    fn open(&mut self, name: &'a str, is_body: bool, is_dropped: bool) {
        let in_paragraph = match html::is_inline(name) {
            true => self.elements.last().is_some_and(|last| last.in_paragraph),
            false => name.eq_ignore_ascii_case(PARAGRAPH),
        };
        let is_written = self.is_writing() && !is_dropped;
        self.elements.open(name, Element { at: self.count, is_body, is_dropped, is_written, in_paragraph });
        self.count += 1;
        self.bodies += usize::from(is_body);
        self.dropped += usize::from(is_dropped);
    }

    /// Closes an element and those that are open in it, and returns the names of those that are written, the innermost first.
    fn close(&mut self, name: &str) -> Vec<&'a str> {
        let closed = self.elements.close(name);
        for (_, element) in &closed {
            self.bodies -= usize::from(element.is_body);
            self.dropped -= usize::from(element.is_dropped);
        }
        closed.into_iter().filter(|(_, element)| element.is_written).map(|(name, _)| name).collect()
    }

    /// Closes the paragraph that an element of this name ends by beginning.
    fn end_paragraph(&mut self, name: &str) -> Vec<&'a str> {
        match self.elements.last().is_some_and(|last| last.in_paragraph) && is_among(name, &BLOCKS) {
            true => self.close(PARAGRAPH),
            false => Vec::new(),
        }
    }
}

fn is_void(name: &str) -> bool {
    is_among(name, &VOID) || is_among(name, &VOID_HEAD)
}

/// Whether one of an element's classes begins with one of these words.
fn has_class(attributes: &str, begins: &[&str]) -> bool {
    html::has_class(attributes, |class| begins.iter().any(|begin| class.starts_with(begin)))
}

fn is_hidden(attributes: &str) -> bool {
    html::has_class(attributes, |class| class == HIDDEN)
}

/// The place of the innermost element that holds the share of the page's words in paragraphs an article has.
fn body_of(tokens: &[Token]) -> Option<usize> {
    /// What an element holds, and where it lies.
    struct Held {
        /// Its words in paragraphs.
        words: usize,
        /// The place of the element it lies in.
        within: Option<usize>,
        /// How deep it lies; none for one that is part of a line or a paragraph.
        depth: Option<usize>,
    }
    let mut open = Open::default();
    let mut held: Vec<Held> = Vec::new();
    let mut whole = 0;
    for token in tokens {
        match token {
            Token::Open { name, attributes } => {
                open.end_paragraph(name);
                if !is_void(name) {
                    let is_part = html::is_inline(name) || name.eq_ignore_ascii_case(PARAGRAPH);
                    let depth = (!is_part).then_some(open.elements.depth());
                    held.push(Held { words: 0, within: open.elements.last().map(|element| element.at), depth });
                    open.open(name, false, is_among(name, &DROPPED) || is_hidden(attributes));
                }
            }
            Token::Close(name) => drop(open.close(name)),
            Token::Text(text) | Token::Raw(text) => {
                let is_read = open.elements.holds(PARAGRAPH) && !open.is_dropping();
                if let Some(innermost) = open.elements.last().filter(|_| is_read) {
                    let words = text.split_whitespace().count();
                    whole += words;
                    held[innermost.at].words += words;
                }
            }
            Token::Code(_) => {}
        }
    }
    // An element begins after the one it lies in, so from the last on each hands on all that it holds.
    for at in (0..held.len()).rev() {
        if let Some(within) = held[at].within {
            held[within].words += held[at].words;
        }
    }
    let is_enough = |words: usize| words > 0 && words * SHARE.1 >= whole * SHARE.0;
    let holding = held.iter().enumerate().filter(|(_, held)| is_enough(held.words));
    holding.filter_map(|(at, held)| Some((at, held.depth?))).max_by_key(|(_, depth)| *depth).map(|(at, _)| at)
}

/// The article of a page, which is one of a source's own or of nobody's here; or why there is none.
pub fn extract(source: Option<Source>, page: &str) -> Result<Extract, &'static str> {
    let tokens = html::tokens(page);
    if source == Some(Source::HackerNews) {
        return thread(&tokens);
    }
    if let Some(paper) = paper::extract(&tokens) {
        return Ok(paper);
    }
    let known = source.and_then(layout);
    let (class, dropped) = known.map_or((None, &FOREIGN[..]), |(class, dropped)| (Some(class), dropped));
    let body = if class.is_none() { body_of(&tokens) } else { None };
    let mut writer = Writer::default();
    let mut open = Open::default();
    for token in &tokens {
        let closed = match token {
            Token::Open { name, .. } => open.end_paragraph(name),
            Token::Close(name) => open.close(name),
            _ => Vec::new(),
        };
        closed.into_iter().for_each(|name| writer.close(name));
        match token {
            Token::Open { name, .. } if is_void(name) => {
                if open.is_writing() {
                    writer.open(name);
                }
            }
            Token::Open { name, attributes } => {
                let in_body = open.in_body();
                let is_body =
                    !in_body && class.map_or(body == Some(open.count), |class| has_class(attributes, &[class]));
                let is_foreign = is_among(name, &DROPPED)
                    || has_class(attributes, dropped)
                    || (known.is_none() && is_hidden(attributes));
                if open.is_writing() && !is_foreign {
                    writer.open(name);
                } else if open.is_writing() && !html::is_inline(name) {
                    // What is left out of a line still parts its words.
                    writer.is_space_due = true;
                }
                open.open(name, is_body, in_body && is_foreign);
            }
            Token::Text(text) if open.is_writing() => writer.text(&html::decode(text)),
            Token::Raw(text) if open.is_writing() => writer.text(text),
            Token::Close(_) | Token::Text(_) | Token::Raw(_) | Token::Code(_) => {}
        }
    }
    let markdown = writer.finish();
    let words = text::words(&markdown);
    if words < LEAST_WORDS {
        return Err(NO_ARTICLE);
    }
    if known.is_none() && stated_words(page).is_some_and(|stated| words * 2 < stated) {
        return Err(CUT);
    }
    let (mut about, is_by_itself) = about(&tokens);
    if about.author.is_empty() && known.is_none() {
        if let Some((author, rest)) = byline(&markdown) {
            let (markdown, words) = match text::words(rest) {
                words @ LEAST_WORDS.. => (rest.into(), words),
                // The name stands under the text.
                _ => (markdown, words),
            };
            return Ok(Extract { markdown, words, author, ..about });
        }
        if is_by_itself {
            about.author.clone_from(&about.publication);
        }
    }
    Ok(Extract { markdown, words, ..about })
}

/// The article that a file of plain text is.
pub fn plain(file: &str) -> Result<Extract, &'static str> {
    if file.len() > TEXT_MOST {
        return Err(TOO_LONG);
    }
    let markdown = plain::markdown(file);
    match text::words(&markdown) {
        // A file with this character holds no text.
        _ if file.contains('\0') => Err(NO_ARTICLE),
        0 => Err(NO_ARTICLE),
        words => Ok(Extract { markdown, words, ..Extract::default() }),
    }
}

/// Who wrote an article, where one of its first blocks says no more than that, and the text after it: what stood before it was a title and what is said of it.
fn byline(markdown: &str) -> Option<(String, &str)> {
    let mut before = 0;
    for block in markdown.split("\n\n").take(BYLINE_BLOCKS) {
        before += block.len() + 2;
        let told = block.replace('*', "");
        let Some(name) = told.trim_start_matches("## ").strip_prefix(BYLINE) else { continue };
        let name = name.split(|end: char| end.is_ascii_digit() || matches!(end, '|' | '\u{B7}')).next()?;
        let words: Vec<&str> = name.split_whitespace().take_while(|word| time::month(word).is_none()).collect();
        let is_name = (2..=BYLINE_WORDS).contains(&words.len())
            && [words.first(), words.last()].iter().flatten().all(|word| word.starts_with(char::is_uppercase));
        return is_name.then(|| (words.join(" "), markdown.get(before..).unwrap_or_default()));
    }
    None
}

/// A thread of Hacker News: what its first post says, then every comment after the name of who wrote it, one that answers another as a quote.
fn thread(tokens: &[Token]) -> Result<Extract, &'static str> {
    let mut writer = Writer::default();
    // How deep the elements lie that are open in a text, and whether the text that follows is a name.
    let (mut depth, mut is_name) = (0usize, false);
    let (mut name, mut is_answer, mut has_comments) = (String::new(), false, false);
    for token in tokens {
        match token {
            Token::Open { name: element, attributes } => {
                let is_block = element.eq_ignore_ascii_case("div");
                if depth > 0 {
                    depth += usize::from(is_block);
                    writer.open(element);
                } else if is_block && has_class(attributes, &[POST]) {
                    depth = 1;
                    writer.open(PARAGRAPH);
                } else if is_block && has_class(attributes, &[COMMENT]) {
                    depth = 1;
                    if !core::mem::replace(&mut has_comments, true) {
                        writer.begin(Kind::Heading);
                        writer.text("Comments");
                    }
                    writer.quotes = usize::from(is_answer);
                    writer.open(PARAGRAPH);
                    writer.open("strong");
                    writer.text(&core::mem::take(&mut name));
                    writer.close("strong");
                    writer.text(": ");
                } else if let Some(indent) = html::attribute(attributes, "indent") {
                    is_answer = indent != "0";
                } else {
                    is_name = html::attribute(attributes, "href").is_some_and(|href| href.starts_with(USER));
                }
            }
            Token::Close(element) if depth > 0 => {
                depth -= usize::from(element.eq_ignore_ascii_case("div"));
                if depth == 0 { writer.end() } else { writer.close(element) }
            }
            Token::Text(text) if depth > 0 => writer.text(&html::decode(text)),
            Token::Text(text) if core::mem::take(&mut is_name) => name = html::decode(text),
            _ => {}
        }
    }
    let markdown = writer.finish();
    match text::words(&markdown) {
        0 => Err(NO_ARTICLE),
        words => {
            let publication = Source::HackerNews.title().into();
            Ok(Extract { markdown, words, publication, ..Extract::default() })
        }
    }
}

/// How many words a page's own data says its article has.
fn stated_words(page: &str) -> Option<usize> {
    let lower = page.to_ascii_lowercase();
    let mut counts = lower.match_indices(WORD_COUNT).filter_map(|(at, _)| {
        let after = lower[at + WORD_COUNT.len()..].trim_start_matches(['\\', '"', ':', ' ']);
        after[..after.find(|digit: char| !digit.is_ascii_digit()).unwrap_or(after.len())].parse().ok()
    });
    counts.find(|count| *count > 0)
}

/// What a page says of its article in its head and in its linked data, and whether it names its publication as the author.
fn about(tokens: &[Token]) -> (Extract, bool) {
    let mut metas: Vec<(String, String)> = Vec::new();
    let mut data: Vec<Value> = Vec::new();
    let (mut address, mut is_data) = (String::new(), false);
    let (mut name_of_page, mut is_name) = (None, false);
    // The slug in the address of the author's page whose link is open, and the first name that is told by its own.
    let (mut slug, mut linked) = (None, None);
    // How many bytes of linked data are still read.
    let mut unread = TEXT_MOST;
    for token in tokens {
        match token {
            Token::Open { name, attributes } => {
                let attribute = |name: &str| html::attribute(attributes, name);
                if name.eq_ignore_ascii_case("a") {
                    let href = attribute("href").unwrap_or_default();
                    let mut folders = href.trim_end_matches('/').rsplit('/');
                    let last = folders.next().map(String::from);
                    slug = last.filter(|_| folders.next().is_some_and(|folder| AUTHORS.contains(&folder)));
                }
                is_data = attribute("type").as_deref() == Some(LINKED_DATA);
                is_name = name_of_page.is_none() && name.eq_ignore_ascii_case("title");
                if name.eq_ignore_ascii_case("meta") {
                    let name = attribute("property").or_else(|| attribute("name")).or_else(|| attribute("itemprop"));
                    metas
                        .extend(name.zip(attribute("content")).map(|(name, value)| (name.to_ascii_lowercase(), value)));
                } else if name.eq_ignore_ascii_case("link") && attribute("rel").as_deref() == Some("canonical") {
                    address = attribute("href").unwrap_or_default();
                }
            }
            Token::Code(text) if is_data && text.len() <= unread => {
                unread -= text.len();
                data.extend(json::parse(text.trim()));
            }
            Token::Text(text) if core::mem::take(&mut is_name) => name_of_page = Some(html::text(text)),
            Token::Text(text) if linked.is_none() && slug.is_some() => {
                let name = html::text(text);
                linked = (slug.as_deref() == Some(text::slug(&name).as_str())).then_some(name);
            }
            _ => {}
        }
    }
    let meta = |names: &[&str]| {
        let find = |wanted: &&str| metas.iter().find(|(name, value)| name == wanted && !value.trim().is_empty());
        names.iter().find_map(find).map(|(_, value)| value.trim().to_string())
    };
    let nodes: Vec<&Value> = data.iter().flat_map(nodes).collect();
    // Of several with one id the first is meant, which is taken in last.
    let known = nodes.iter().rev().filter_map(|node| Some((node.get("@id")?.as_text()?, *node))).collect();
    let members = |name: &'static str| nodes.iter().filter_map(move |node| node.get(name));
    let first = |name: &'static str| members(name).map(|value| names(value, &known)).find(|names| !names.is_empty());

    let publication = meta(&["og:site_name"]).or_else(|| first("publisher")).unwrap_or_default();
    let named = first("author").or_else(|| meta(&["author", "article:author"])).filter(|name| !name.contains("://"));
    // A page that names its publication as the author may name a person elsewhere.
    let (itself, named): (Vec<String>, Vec<String>) =
        named.into_iter().partition(|name| name.eq_ignore_ascii_case(&publication));
    let author = named.into_iter().next().or(linked).unwrap_or_default();
    let dated = members("datePublished").find_map(Value::as_text).map(String::from);
    let published = meta(&["article:published_time", "og:article:published_time"]).or(dated);
    let published = published.or_else(|| meta(&["datepublished", "dc.date"])).unwrap_or_default();
    let title = meta(&["og:title"]).or(name_of_page).unwrap_or_default();
    let told = Extract {
        title: headline(&title, &[&publication, &author, SECTION]),
        author,
        published: text::day(&published).unwrap_or_default().into(),
        publication,
        address,
        image: meta(&["og:image"]),
        ..Extract::default()
    };
    (told, !itself.is_empty())
}

/// The objects of linked data: itself, those of its list, what a page is said to be about, and those of its graph.
fn nodes(data: &Value) -> Vec<&Value> {
    let graph = |value| Value::get(value, "@graph").map_or(&[][..], Value::items);
    let tops = if data.items().is_empty() { Vec::from([data]) } else { data.items().iter().collect() };
    tops.into_iter().flat_map(|top| [top].into_iter().chain(top.get("mainEntity")).chain(graph(top))).collect()
}

/// The names of the persons or of the publisher a member of linked data holds: as text, as objects, or as objects told by the id they are known by.
fn names(value: &Value, known: &BTreeMap<&str, &Value>) -> String {
    let name = |value: &Value| {
        let named = value.get("name").or_else(|| known.get(value.get("@id")?.as_text()?)?.get("name"));
        named.unwrap_or(value).as_text().map(|name| html::decode(name).trim().to_string())
    };
    let all = if value.items().is_empty() { core::slice::from_ref(value) } else { value.items() };
    let mut length = 0;
    // A page may name one person by an id any number of times: once a field is full no more names are taken.
    let is_held = |name: &String| {
        length += name.len();
        length - name.len() < FIELD_MOST
    };
    all.iter().filter_map(name).filter(|name| !name.is_empty()).take_while(is_held).collect::<Vec<_>>().join(", ")
}

/// An article's title out of a page's, without these names beside it.
fn headline(title: &str, names: &[&str]) -> String {
    let mut title = title;
    for name in names.iter().filter(|name| !name.is_empty()) {
        for between in BETWEEN {
            title = title.strip_suffix(name).and_then(|title| title.strip_suffix(between)).unwrap_or(title);
            title = title.strip_prefix(name).and_then(|title| title.strip_prefix(between)).unwrap_or(title);
        }
    }
    title.split(BETWEEN[0]).next().unwrap_or_default().trim().into()
}

/// Writes an article's blocks as Markdown from the elements and texts of its body.
#[derive(Default)]
struct Writer {
    markdown: String,
    /// The block that is being written, and the kind of the one written before it.
    block: Option<(Kind, String)>,
    last: Option<Kind>,
    quotes: usize,
    emphasis: usize,
    strong: usize,
    /// Whether what follows stands over or under the line.
    moved: Option<Style>,
    /// The marks that are open in the block's text: emphasis, strong, and what is raised or lowered.
    marked: (bool, bool, Option<Style>),
    is_space_due: bool,
}

/// The tags around text of a style that stands over or under the line.
fn tags(style: Option<Style>) -> (&'static str, &'static str) {
    match style {
        Some(Style::Raised) => RAISED,
        Some(Style::Lowered) => LOWERED,
        _ => ("", ""),
    }
}

impl Writer {
    fn open(&mut self, name: &str) {
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        let in_item = matches!(self.block, Some((Kind::Item, _)));
        if is("blockquote") {
            self.quotes += 1;
        } else if is("p") && !in_item {
            self.begin(if self.quotes > 0 { Kind::Quote } else { Kind::Paragraph });
        } else if is("li") {
            self.begin(Kind::Item);
        } else if HEADINGS.iter().any(|heading| is(heading)) {
            self.begin(Kind::Heading);
        } else if is("pre") {
            self.begin(Kind::Fixed);
        } else if is("em") || is("i") {
            self.emphasis += 1;
        } else if is("strong") || is("b") {
            self.strong += 1;
        } else if let Some((Kind::Fixed, text)) = &mut self.block {
            text.push_str(if is("br") { "\n" } else { "" });
        } else if !html::is_inline(name) {
            // A line break, or an element that stands by itself within a block, parts words.
            self.is_space_due = true;
        }
    }

    fn close(&mut self, name: &str) {
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        if is("blockquote") {
            self.end();
            self.quotes = self.quotes.saturating_sub(1);
        } else if is("p") || is("li") || is("pre") || HEADINGS.iter().any(|heading| is(heading)) {
            self.end();
        } else if is("em") || is("i") {
            self.emphasis = self.emphasis.saturating_sub(1);
        } else if is("strong") || is("b") {
            self.strong = self.strong.saturating_sub(1);
        }
    }

    fn begin(&mut self, kind: Kind) {
        self.end();
        self.block = Some((kind, String::new()));
    }

    /// Sets the marks of the text that follows: those that end close first, then the space that is due, then those that begin.
    fn mark(&mut self, wanted: (bool, bool, Option<Style>)) {
        let Some((_, text)) = self.block.as_mut().filter(|(kind, _)| *kind != Kind::Fixed) else { return };
        let (open, was) = (wanted, self.marked);
        let is_moved = was.2 != open.2;
        text.push_str(if is_moved { tags(was.2).1 } else { "" });
        if was.0 && !open.0 {
            text.push('*');
        }
        if was.1 && !open.1 {
            text.push_str("**");
        }
        if core::mem::take(&mut self.is_space_due) && !text.is_empty() {
            text.push(' ');
        }
        if open.1 && !was.1 {
            text.push_str("**");
        }
        if open.0 && !was.0 {
            text.push('*');
        }
        text.push_str(if is_moved { tags(open.2).0 } else { "" });
        self.marked = wanted;
    }

    /// How many bytes the article may take beside the blocks it has.
    fn room(&self) -> usize {
        TEXT_MOST.saturating_sub(self.markdown.len())
    }

    /// Takes text into the block, but no more into one that makes the article too long.
    fn text(&mut self, text: &str) {
        if self.block.as_ref().is_some_and(|(_, written)| written.len() > self.room()) {
            return;
        }
        if let Some((Kind::Fixed, written)) = &mut self.block {
            written.push_str(text);
            return;
        }
        if self.block.is_none() && self.quotes > 0 && !text.trim().is_empty() {
            self.begin(Kind::Quote);
        }
        let mut words = text.split_whitespace().peekable();
        if words.peek().is_none() || text.starts_with(char::is_whitespace) {
            self.is_space_due = true;
        }
        if words.peek().is_none() || self.block.is_none() {
            return;
        }
        self.mark((self.emphasis > 0, self.strong > 0, self.moved));
        let Some((_, written)) = &mut self.block else { return };
        for (place, word) in words.enumerate() {
            if place > 0 {
                written.push(' ');
            }
            written.push_str(&markdown::escape(&word.replace(UNSEEN, "")));
        }
        self.is_space_due = text.ends_with(char::is_whitespace);
    }

    /// Ends the block that is being written and takes it into the article where it holds anything and the article is not too long already.
    fn end(&mut self) {
        self.is_space_due = false;
        self.mark((false, false, None));
        let Some((kind, text)) = self.block.take() else { return };
        self.is_space_due = false;
        let text = if kind == Kind::Fixed { text.trim_matches('\n').trim_end() } else { &text };
        if text.is_empty() || text == NOTICE || self.markdown.len() > TEXT_MOST {
            return;
        }
        let between = match (self.last, kind) {
            (None, _) => "",
            (Some(Kind::Item), Kind::Item) => "\n",
            _ => "\n\n",
        };
        self.markdown.push_str(between);
        self.markdown.push_str(&markdown::write(kind, text));
        self.last = Some(kind);
    }

    /// The article's Markdown; nothing where it is longer than a text may be.
    fn finish(mut self) -> String {
        self.end();
        match self.markdown.len() {
            1..=TEXT_MOST => self.markdown + "\n",
            _ => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::markdown;

    const HEAD: &str = "<html><head><meta property=\"og:image\" content=\"https://example.org/lead.jpg?w=1&amp;h=2\"><meta property=\"og:image\" content=\"https://example.org/second.jpg\"></head><body><nav><p>Menu words.</p></nav>";

    /// What a page of a source with this body gives; a further part of the body holds the words that make it an article, and is taken off again.
    fn article(source: Source, body: &str) -> Extract {
        let (class, _) = layout(source).expect("a source whose pages are known");
        let more = format!("<div class=\"{class}\"><p>{}</p></div>", "more ".repeat(LEAST_WORDS));
        let page = [HEAD, body, &more, "<footer><p>Footer words.</p></footer></body></html>"].concat();
        let read = extract(Some(source), &page).expect("an article");
        let (written, _) = read.markdown.rsplit_once("\n\n").expect("the part that was added");
        Extract { markdown: [written, "\n"].concat(), words: read.words - LEAST_WORDS, ..read }
    }

    /// A page of nobody's here: a menu, an article in two parts with a call to subscribe between them, and readers' letters.
    fn foreign(head: &str, words: usize) -> String {
        let text = "word ".repeat(words / 4);
        format!(
            "<html><head>{head}</head><body><nav><p>Menu words.</p></nav><div class=\"page\"><div class=\"story\"><h2>A Heading</h2><div class=\"part\"><p>{text}<p>{text}</div><p class=\"pullquote\">Pulled.</p><form><p>Subscribe.</p></form><div class=\"part\"><p>{text}</p><p>{text}</p></div></div><div class=\"letters\"><p>A letter.</p></div></div><div class=\"print hidden\"><p>{text}{text}{text}{text}</p></div></body></html>"
        )
    }

    #[test]
    fn aeon_page() {
        let body = "<div class=\"article has-dropcap\"><p>First <em>slanted</em> words.</p><figure><img src=\"a.jpg\"><figcaption class=\"ld-image-caption\"><p>A caption.</p></figcaption></figure><p class=\"pullquote\">A pull quote.</p><p>Second, with <strong>heavy</strong> ones.</p></div>";
        let extract = article(Source::Aeon, body);
        assert_eq!(
            extract.markdown, "First *slanted* words.\n\nSecond, with **heavy** ones.\n",
            "no caption, no pull quote, no menu, no footer"
        );
        assert_eq!(extract.words, 7);
        assert_eq!(
            extract.image.as_deref(),
            Some("https://example.org/lead.jpg?w=1&h=2"),
            "the first lead image, its address resolved"
        );
    }

    #[test]
    fn nautilus_page() {
        let body = "<div class=\"PostContent_content__AbC12\"><p class=\"is-style-drop-cap-with-border\">Opening.</p><div class=\"AscendiumAdUnit_wrapper__x AscendiumAdUnit_hidden__y\"><div class=\"AscendiumAdUnit_inner__z\">Advertisement</div></div><figure class=\"wp-block-image\"><button class=\"Lightbox_trigger__q\">Enlarge</button><figcaption>Caption.</figcaption></figure><p>Closing.</p></div>";
        assert_eq!(article(Source::Nautilus, body).markdown, "Opening.\n\nClosing.\n", "no advertisement, no figure");
    }

    #[test]
    fn noema_page() {
        let body = "<div class=\"entry-content\"><p class=\"wp-block-paragraph\">One.</p><h2 class=\"wp-block-heading\">A Heading</h2><figure class=\"quote\"><blockquote class=\"quote__container\"><div class=\"quote__text\">Pulled.</div></blockquote></figure><p class=\"wp-block-paragraph\">Two.<div class=\"eos-subscribe-push\">Subscribe</div></p><div class=\"bio-block bio-block--default\"><div class=\"content\"><p>About the author.</p></div></div></div>";
        assert_eq!(
            article(Source::Noema, body).markdown,
            "One.\n\n## A Heading\n\nTwo.\n",
            "no pulled quote, no call to subscribe, no author's note"
        );
    }

    #[test]
    fn nplusone_page() {
        let body = "<div class=\"post-wrapper\"><p>Only paragraphs here.</p><blockquote><p>A quoted line.</p></blockquote><ul><li>one</li><li><p>two</p></li></ul></div><div class=\"widget module-newsletter\"><p>Sign up.</p></div>";
        assert_eq!(
            article(Source::NPlusOne, body).markdown,
            "Only paragraphs here.\n\n> A quoted line.\n\n- one\n- two\n"
        );
    }

    #[test]
    fn quanta_page() {
        let body = "<div class=\"post__content wysiwyg p\"><p>Part one.</p><h3>Section</h3><aside class=\"post__aside\"><div class=\"pullquote\"><p>Pulled.</p></div></aside><div class=\"related-list\"><h2>Related:</h2><ol><li><h3>Another piece</h3></li></ol></div></div><figure><div class=\"caption wysiwyg h5\"><p>Caption.</p></div></figure><section class=\"outer\"><div class=\"post__content__section wysiwyg p\"><div class=\"post__content wysiwyg p\"><p>Part two.</p></div></div></section><aside class=\"post__sidebar\"><p>Newsletter.</p></aside>";
        assert_eq!(
            article(Source::Quanta, body).markdown,
            "Part one.\n\n## Section\n\nPart two.\n",
            "every part of the body, nothing beside or between them"
        );
    }

    #[test]
    fn page_without_an_article() {
        let page = "<html><body><p>Please verify that you are a person.</p></body></html>";
        assert_eq!(extract(Some(Source::Aeon), page), Err(NO_ARTICLE), "a page that asks for something holds none");
        assert_eq!(extract(None, page), Err(NO_ARTICLE), "nor do a few words on any other page");
        assert_eq!(extract(None, "<html><body></body></html>"), Err(NO_ARTICLE));
        let pictures = "<div class=\"entry-content\"><figure><img src=\"a.jpg\"></figure><p>Six words under some pictures.</p></div>";
        assert_eq!(extract(Some(Source::Noema), pictures), Err(NO_ARTICLE), "nor do a magazine's pictures");
    }

    #[test]
    fn page_of_any_publication() {
        let extract = extract(None, &foreign("", 400)).expect("an article");
        let paragraph = "word ".repeat(100).trim_end().to_string();
        assert_eq!(
            extract.markdown,
            format!("## A Heading\n\n{paragraph}\n\n{paragraph}\n\n{paragraph}\n\n{paragraph}\n"),
            "both parts under their heading, each paragraph whole, nothing beside them and nothing twice"
        );
    }

    #[test]
    fn what_is_dropped_leaves_nothing_open() {
        let read = |between: &str| {
            let page = foreign("", 400).replace("<p class=\"pullquote\">Pulled.</p>", between);
            extract(None, &page).expect("an article").markdown
        };
        let alone = read("");
        for between in [
            "<blockquote class=\"instagram-media\"><p>A post.</p></blockquote>",
            "<ul><li class=\"related-story\">Another</li></ul>",
            "<strong class=\"widget-title\">Sign up</strong>",
            "<h2 class=\"related\">More</h2>Loose words.",
            "<p class=\"pullquote\">Pulled.",
            "<blockquote><aside>Beside</blockquote>",
        ] {
            assert_eq!(read(between), alone, "{between}");
        }
        assert!(read("<p>One<svg></svg>two<span class=\"widget\">x</span>.</p>").contains("\n\nOne two.\n\n"));
        let item = read("<ul><li>One<p class=\"pullquote\">Pulled.</p>two.</li></ul>");
        assert!(item.contains("\n\n- One two.\n\n"), "nor does its end close what it stands in");
    }

    #[test]
    fn page_cut_short_for_strangers() {
        let data = |count: usize| format!("<script>window.post=\"{{\\\"wordcount\\\":{count}}}\"</script>");
        assert_eq!(extract(None, &foreign(&data(1300), 400)), Err(CUT), "the page itself says that there is more");
        assert!(extract(None, &foreign(&data(410), 400)).is_ok(), "counted another way it is whole");
    }

    #[test]
    fn page_tells_of_its_article() {
        let metas = "<title>Ignored</title><meta property=\"og:title\" content=\"The Lamp | A Long Walk - The Lamp\"><meta property=\"og:site_name\" content=\"The Lamp\"><meta name=\"author\" content=\"A. Writer\"><meta property=\"article:published_time\" content=\"2026-12-09T09:43:00+00:00\"><link rel=\"canonical\" href=\"https://thelamp.example/walk\">";
        let told = extract(None, &foreign(metas, 400)).expect("an article");
        assert_eq!(
            [&told.title, &told.author, &told.publication, &told.published, &told.address],
            ["A Long Walk", "A. Writer", "The Lamp", "2026-12-09", "https://thelamp.example/walk"],
            "from its head, the title without the publication's name"
        );
        let section = "<meta property=\"og:title\" content=\"The Lamp | Opinion | A Long Walk\"><meta property=\"og:site_name\" content=\"The Lamp\">";
        assert_eq!(
            extract(None, &foreign(section, 400)).expect("an article").title,
            "A Long Walk",
            "nor its section's"
        );
        let data = "<meta name=\"author\" content=\"The Review\"><script type=\"application/ld+json\">{\"@graph\": [{\"@type\": \"Article\", \"author\": [{\"@id\": \"#b\"}, {\"name\": \"C. Other\"}], \"datePublished\": \"2023-03-13T19:45:44+00:00\", \"publisher\": {\"name\": \"The Review\"}}, {\"@id\": \"#b\", \"name\": \"B. Writer\"}]}</script>";
        let told = extract(None, &foreign(data, 400)).expect("an article");
        assert_eq!(
            [&told.author, &told.publication, &told.published],
            ["B. Writer, C. Other", "The Review", "2023-03-13"],
            "or from its linked data, a person by name or by id"
        );
        let none = extract(None, &foreign("<meta name=\"author\" content=\"https://example.org/me\">", 400));
        assert_eq!(none.expect("an article").author, "", "an address is no name");
    }

    #[test]
    fn page_gives_no_more_than_is_held() {
        let long = "a".repeat(TEXT_MOST);
        assert_eq!(plain(&[&long, "\n"].concat()), Err(TOO_LONG), "a file longer than a text may be");
        let page = |head: &str, word: &str| extract(None, &foreign(head, 400).replace("A Heading", word));
        assert_eq!(page("", &long), Err(NO_ARTICLE), "a page with a text that long");
        let mut writer = Writer::default();
        for _ in 0..3 {
            writer.begin(Kind::Paragraph);
            (0..3).for_each(|_| writer.text(&long));
            writer.end();
        }
        assert_eq!(writer.markdown.len(), 2 * TEXT_MOST, "of which no more is held than tells that it is");
        let author = |more: &str, name: &str| {
            let ids = ["{\"@id\": \"#b\"}"; 3].join(", ");
            let data = format!("[{{\"author\": [{ids}]}}, {{\"@id\": \"#b\", \"name\": \"{name}\"}}, \"{more}\"]");
            let head = format!("<script type=\"application/ld+json\">{data}</script>");
            page(&head, "A Heading").expect("an article").author
        };
        assert_eq!(author("", "B. Writer"), "B. Writer, B. Writer, B. Writer");
        assert_eq!(author(&long, "B. Writer"), "", "linked data that long is not read");
        assert_eq!(author("", &long[..FIELD_MOST]).len(), FIELD_MOST, "nor is a name told again that fills a field");
    }

    #[test]
    fn author_is_found_where_no_data_names_one() {
        let read = |head: &str, opening: &str| {
            let page = foreign(head, 400).replace("<h2>A Heading</h2>", opening);
            let extract = extract(None, &page).expect("an article");
            (extract.author, extract.markdown.split("\n\n").next().unwrap_or_default().len())
        };
        let opening = "<h2>A Long Walk</h2><p>What it is of.</p><p><strong>By Anna B. Writer</strong> Dec 9, 2026</p>";
        assert_eq!(read("", opening), ("Anna B. Writer".into(), 499), "from over the text, which then begins itself");
        let under = foreign("", 400)
            .replace("<h2>A Heading</h2>", "")
            .replace("</div></div><div", "</div><p>By A. Writer</div><div");
        let under = extract(None, &under).expect("an article");
        assert_eq!((under.author.as_str(), under.words), ("A. Writer", 403), "or from under it, which is kept whole");
        assert_eq!(read("", "<p>By noon it rained on us all.</p>").0, "", "a sentence that begins so names nobody");
        let link = "<p>With <a href=\"/authors/anna-writer/\">Anna Writer</a>, <a href=\"/authors\">and others</a></p>";
        assert_eq!(read("", link).0, "Anna Writer", "or from the link to the author's page");
        let menu = "<p><a href=\"/authors\">Authors</a>, <a href=\"https://authors.example/for-all\">For All</a></p>";
        assert_eq!(read("", menu).0, "", "but not from one to all of them");
        let named = "<meta name=\"author\" content=\"B. Other\">";
        assert_eq!(read(named, opening).0, "B. Other", "what the page's data says comes first");
        let itself = "<meta property=\"og:site_name\" content=\"C. Third\"><meta name=\"author\" content=\"C. Third\">";
        assert_eq!(read(itself, opening).0, "Anna B. Writer", "a person before the publication");
        assert_eq!(read(itself, "").0, "C. Third", "which is its own author where nobody else is named");
        let data =
            "<script type=\"application/ld+json\">{\"mainEntity\": {\"author\": [{\"name\": \"D. Fourth\"}]}}</script>";
        assert_eq!(read(data, "").0, "D. Fourth");
    }

    #[test]
    fn thread_of_hacker_news() {
        let comment = |indent: usize, name: &str, text: &str| {
            format!(
                "<tr class=\"athing comtr\"><td class=\"ind\" indent=\"{indent}\"></td><td><span class=\"comhead\"><a href=\"user?id={name}\">{name}</a> <a href=\"item?id=3\">1 hour ago</a></span><div class=\"comment\"><div class=\"commtext c00\">{text}</div><div class=\"reply\"><p><a href=\"reply?id=3\">reply</a></p></div></div></td></tr>"
            )
        };
        let page = [
            "<a href=\"news\">Hacker News</a><a href=\"user?id=asker\">asker</a><div class=\"toptext\">Why <i>so</i>?<p>I wonder.</div>",
            &comment(0, "one", "Because.<p><pre><code>  a *= 2\n  b\n</code></pre>"),
            &comment(1, "two", "No.<p>Not at all."),
        ]
        .concat();
        let thread = extract(Some(Source::HackerNews), &page).expect("a thread");
        assert_eq!(
            thread.markdown,
            "Why *so*?\n\nI wonder.\n\n## Comments\n\n**one**: Because.\n\n```\n  a *= 2\n  b\n```\n\n> **two**: No.\n\n> Not at all.\n"
        );
        assert_eq!(thread.publication, "Hacker News");
        let nameless = [page.as_str(), "<div class=\"commtext c00\">Who?</div>"].concat();
        let thread = extract(Some(Source::HackerNews), &nameless).expect("a thread");
        assert!(thread.markdown.ends_with("\n\n> : Who?\n"), "no comment has the name of another");
        assert_eq!(extract(Some(Source::HackerNews), "<p>Sorry.</p>"), Err(NO_ARTICLE));
    }

    #[test]
    fn file_of_plain_text() {
        let told = plain("A STORY\r\n\r\nIt was late.\r\n").expect("an article");
        assert_eq!((told.markdown.as_str(), told.words), ("## A STORY\n\nIt was late.\n", 5));
        assert_eq!((plain("PK\0\u{3}"), plain("---\n")), (Err(NO_ARTICLE), Err(NO_ARTICLE)), "a packed file, a rule");
    }

    #[test]
    fn text_survives_as_markdown() {
        let body = "<div class=\"post-wrapper\"><p>2 * 3 is <b>six <i>or so</i></b>,<br>th\u{AD}ey say.</p><p>Advertisement</p><p>- not a list</p><p> </p></div>";
        let extract = article(Source::NPlusOne, body);
        assert_eq!(
            extract.markdown, "2 \\* 3 is **six *or so***, they say.\n\n\\- not a list\n",
            "marks are escaped, what is not seen is left out, an empty paragraph is none, nor is an advertisement's"
        );
        let blocks = markdown::parse(&extract.markdown);
        assert_eq!(blocks[0].text, "2 * 3 is six or so, they say.", "and read back as the page's text");
        assert_eq!((blocks[1].kind, blocks[1].text.as_str()), (Kind::Paragraph, "- not a list"));
    }
}
