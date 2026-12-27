use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

use super::{Extract, Figure, Writer, is_void};
use crate::base::{text, time};
use crate::format::html::{self, Token, is_among};
use crate::format::markdown::{self, Kind, Style};
use crate::format::{TEXT_MOST, formula};

/// The class of the element that holds a paper in a page that LaTeXML wrote, as arXiv's are.
const DOCUMENT: &str = "ltx_document";
/// The elements of such a page that hold none of its text, which it adds for a browser.
const UNREAD: [&str; 6] = ["script", "style", "button", "form", "nav", "dialog"];
/// The pixels LaTeXML makes of the em of a paper's text: ten points, of which an inch has 72.27, at 100 pixels an inch.
const EM: f32 = POINTS * 100.0 / 72.27;
const POINTS: f32 = 10.0;
/// The element of a drawing that holds text, and the class of a whole piece of text, which every one of them holds in a drawing that is but a frame.
const BOX: &str = "foreignObject";
const PIECE: &str = "ltx_minipage";
/// The signs for a mark that is drawn: filled, empty, and in halves.
const MARKS: [char; 3] = ['\u{25CF}', '\u{25CB}', '\u{25D0}'];
/// The classes of what is told twice or only to a browser: where a reference is cited, the thanks beside the title, the numbers of notes and of a program's lines, files to load, what LaTeXML did not understand.
const SECOND: [&str; 7] = [
    "ltx_bib_cited",
    "ltx_pubnotes",
    "ltx_tag_note",
    "ltx_tag_listingline",
    "ltx_listing_data",
    "ltx_pagination",
    "ltx_ERROR",
];
const HEADINGS: [&str; 6] = ["h1", "h2", "h3", "h4", "h5", "h6"];
/// What the line begins with by which arXiv marks a paper, which ends with its date.
const STAMP: &str = "arXiv:";
const PUBLICATION: &str = "arXiv";
/// The columns that the smallest of the fixed faces fits the panel in, which a table is kept within.
const COLUMNS: usize = 80;
const BETWEEN: &str = "  ";

/// A paper being read: its page's tokens, the next of them, and what was found before.
struct Paper<'a> {
    tokens: &'a [Token<'a>],
    at: usize,
    writer: Writer,
    /// The notes whose marks stand in the block that is being written.
    notes: Vec<String>,
    title: String,
    authors: Vec<String>,
    pictures: Vec<Figure>,
    /// How many figures are open, and how many elements that are read within one another.
    figures: usize,
    depth: usize,
}

/// The paper a page holds; none where it is no page of one.
pub fn extract(tokens: &[Token]) -> Option<Extract> {
    let is_document = |token: &Token| matches!(token, Token::Open { attributes, .. } if has(attributes, DOCUMENT));
    let start = tokens.iter().position(is_document)?;
    let mut paper = Paper { at: start + 1, ..Paper::of(tokens) };
    let Token::Open { name, .. } = tokens[start] else { return None };
    paper.within(name);
    let stamp = tokens.iter().find_map(|token| match token {
        Token::Text(text) => text.trim().strip_prefix(STAMP)?.rsplit_once(']').map(|(_, date)| date.trim()),
        _ => None,
    });
    let markdown = paper.writer.finish();
    let words = text::words(&markdown);
    (words > 0).then(|| Extract {
        title: paper.title,
        author: paper.authors.join(", "),
        publication: if stamp.is_some() { PUBLICATION.into() } else { String::new() },
        published: stamp.and_then(time::feed_date).unwrap_or_default(),
        pictures: paper.pictures,
        markdown,
        words,
        ..Extract::default()
    })
}

/// Whether an element is of a class.
fn has(attributes: &str, class: &str) -> bool {
    html::has_class(attributes, |known| known == class)
}

impl<'a> Paper<'a> {
    /// A paper of these tokens with nothing read.
    fn of(tokens: &'a [Token<'a>]) -> Self {
        Self {
            tokens,
            at: 0,
            writer: Writer::default(),
            notes: Vec::new(),
            title: String::new(),
            authors: Vec::new(),
            pictures: Vec::new(),
            figures: 0,
            depth: 0,
        }
    }

    /// The next token, which is passed.
    fn next(&mut self) -> Option<Token<'a>> {
        let token = self.tokens.get(self.at).copied();
        self.at += usize::from(token.is_some());
        token
    }

    /// Reads what the open element of this name holds, up to its closing tag.
    fn within(&mut self, name: &str) {
        self.depth += 1;
        while let Some(token) = self.next() {
            match token {
                Token::Open { name, attributes } => self.element(name, attributes),
                Token::Close(closed) if closed.eq_ignore_ascii_case(name) => break,
                Token::Text(text) => self.writer.text(&html::decode(text)),
                Token::Raw(text) => self.writer.text(text),
                Token::Close(_) | Token::Code(_) => {}
            }
        }
        self.depth -= 1;
    }

    /// The tokens within the open element of this name, which are passed.
    fn pass(&mut self, name: &str) -> Range<usize> {
        let (start, mut depth) = (self.at, 1);
        while let Some(token) = self.next() {
            match token {
                Token::Open { name: opened, .. } if opened.eq_ignore_ascii_case(name) => depth += 1,
                Token::Close(closed) if closed.eq_ignore_ascii_case(name) => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return start..self.at - 1;
            }
        }
        start..self.at
    }

    /// The words of a stretch of tokens, formulas on their line, marks that are drawn as signs, without notes.
    fn words(&self, range: Range<usize>) -> String {
        let mut part = self.over(range);
        let mut words = String::new();
        while let Some(token) = part.next() {
            match token {
                Token::Open { name, .. } if name.eq_ignore_ascii_case("math") => {
                    let formula = part.pass(name);
                    words += &formula::plain(&formula::runs(&part.tokens[formula]));
                }
                Token::Open { name, attributes } if name.eq_ignore_ascii_case("svg") => {
                    let drawing = part.pass(name);
                    words.extend(mark(attributes, &part.tokens[drawing.clone()]));
                    if part.depth > html::DEEPEST {
                        continue;
                    }
                    for text in part.boxes(drawing) {
                        words += &[" ", &part.words(text)].concat();
                    }
                }
                Token::Open { name, attributes }
                    if is_among(name, &UNREAD) || has(attributes, "ltx_note") || is_second(attributes) =>
                {
                    part.pass(name);
                }
                Token::Open { name, .. } | Token::Close(name) if !html::is_inline(name) => words.push(' '),
                Token::Text(text) => words += &html::decode(text),
                _ => {}
            }
        }
        text::line(&words)
    }

    /// A stretch of the same tokens, read from within this one, with nothing read.
    fn over(&self, range: Range<usize>) -> Paper<'a> {
        Paper { at: range.start, depth: self.depth + 1, ..Paper::of(&self.tokens[..range.end]) }
    }

    /// Writes a block of a kind from what the open element of this name holds, and the notes of it after it.
    fn block(&mut self, kind: Kind, name: &str) {
        self.writer.begin(kind);
        self.within(name);
        self.end_block();
    }

    fn end_block(&mut self) {
        self.writer.end();
        for note in core::mem::take(&mut self.notes) {
            self.whole(Kind::Quote, note);
        }
    }

    fn whole(&mut self, kind: Kind, text: String) {
        self.writer.end();
        self.writer.block = Some((kind, text));
        self.writer.end();
    }

    /// Reads an element whose opening tag has been read; a block that it ends by standing in it goes on after it.
    fn element(&mut self, name: &str, attributes: &str) {
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        let of = |class: &str| has(attributes, class);
        let is_paragraph = || is("p") || of("ltx_p");
        let outer = self.writer.block.as_ref().map(|(kind, text)| match kind {
            // An item has one mark, before its first words.
            Kind::Item if !text.is_empty() || is_paragraph() => Kind::Paragraph,
            kind => *kind,
        });
        if is("img") {
            self.picture(attributes);
        } else if is_void(name) {
            self.writer.open(name);
        } else if self.depth > html::DEEPEST {
            self.pass(name);
        } else if is("object") {
            self.pass(name);
            self.picture(attributes);
        } else if is("svg") {
            self.drawing(name, attributes);
        } else if is_among(name, &UNREAD) || is_second(attributes) {
            self.pass(name);
        } else if is("math") {
            let formula = self.pass(name);
            self.formula(&formula::runs(&self.tokens[formula]));
        } else if of("ltx_title_document") {
            let title = self.pass(name);
            self.title = self.words(title);
        } else if of("ltx_authors") {
            self.name_authors(name);
        } else if of("ltx_note") {
            self.note(name);
        } else if of("ltx_tabular") {
            self.table(name);
        } else if of("ltx_listing") {
            self.listing(name);
        } else if of("ltx_eqn_row") || is("figcaption") {
            self.block(Kind::Quote, name);
        } else if is_among(name, &HEADINGS) {
            self.block(Kind::Heading, name);
        } else if is("figure") {
            self.figures += 1;
            self.within(name);
            self.figures -= 1;
        } else if of("ltx_tag_item") {
            let mark = self.pass(name);
            let mark = self.words(mark);
            // A list's own dot stands for a mark that is no letter and no number.
            if mark.contains(char::is_alphanumeric) {
                self.writer.text(&[mark.as_str(), " "].concat());
            }
        } else if is("dt") {
            // What a name is told to mean goes on in its line.
            self.writer.begin(Kind::Item);
            self.writer.strong += 1;
            self.within(name);
            self.writer.strong -= 1;
            self.writer.is_space_due = true;
        } else if is_paragraph() || is("li") || is("blockquote") || is("pre") {
            let written = if is_paragraph() { "p" } else { name };
            self.writer.open(written);
            self.within(name);
            self.writer.close(written);
            self.end_block();
        } else {
            self.styled(name, attributes);
        }
        if let Some(kind) = outer.filter(|_| self.writer.block.is_none()) {
            self.writer.begin(kind);
        }
    }

    /// Reads an element that stands within a line, in the style it sets.
    fn styled(&mut self, name: &str, attributes: &str) {
        let is = |known: &[&str]| is_among(name, known);
        let emphasis = usize::from(is(&["em", "i"]) || has(attributes, "ltx_font_italic"));
        let strong = usize::from(is(&["strong", "b"]) || has(attributes, "ltx_font_bold"));
        let moved = match name {
            _ if is(&["sup"]) => Some(Style::Raised),
            _ if is(&["sub"]) => Some(Style::Lowered),
            _ => self.writer.moved,
        };
        if !html::is_inline(name) {
            self.writer.is_space_due = true;
        }
        let before = core::mem::replace(&mut self.writer.moved, moved);
        self.writer.emphasis += emphasis;
        self.writer.strong += strong;
        self.within(name);
        self.writer.emphasis -= emphasis;
        self.writer.strong -= strong;
        self.writer.moved = before;
    }

    fn formula(&mut self, runs: &[(String, Style)]) {
        for (text, style) in runs {
            let slanted = usize::from(*style == Style::Emphasis);
            let moved = Some(*style).filter(|style| matches!(style, Style::Raised | Style::Lowered));
            let before = core::mem::replace(&mut self.writer.moved, moved);
            self.writer.emphasis += slanted;
            self.writer.text(text);
            self.writer.emphasis -= slanted;
            self.writer.moved = before;
        }
    }

    /// Takes the names of the authors, each up to what is said of the person.
    fn name_authors(&mut self, name: &str) {
        let end = self.pass(name).end;
        let start = self.tokens[..end]
            .iter()
            .rposition(|token| matches!(token, Token::Open { attributes, .. } if has(attributes, "ltx_authors")));
        let mut part = self.over(start.unwrap_or(end)..end);
        let mut authors = Vec::new();
        while let Some(token) = part.next() {
            let Token::Open { name, attributes } = token else { continue };
            if !has(attributes, "ltx_personname") {
                continue;
            }
            let whole = part.pass(name);
            // Names may stand in a table, each cell of a person with a mark after the name.
            let cells = whole.clone().filter(|at| opens(&part.tokens[*at], "ltx_td")).map(|at| at + 1);
            let ends =
                |start: &usize| part.tokens[*start..whole.end].iter().position(is_after_name).map(|at| start + at);
            let is_marked = |start: &usize| {
                ends(start)
                    .is_some_and(|end| matches!(part.tokens[end], Token::Open { name, .. } if is_among(name, &["sup"])))
            };
            let mut starts: Vec<usize> = cells.filter(is_marked).collect();
            if starts.is_empty() {
                starts.push(whole.start);
            }
            for start in starts {
                let name = part.words(start..ends(&start).unwrap_or(whole.end));
                authors.extend((!name.is_empty()).then_some(name));
            }
        }
        self.authors.extend(authors);
    }

    /// Sets a note's mark in the line, and keeps the note for the end of the block.
    fn note(&mut self, name: &str) {
        let range = self.pass(name);
        let (mut part, mut mark) = (self.over(range), String::new());
        part.writer.begin(Kind::Paragraph);
        while let Some(token) = part.next() {
            match token {
                Token::Open { name, attributes } if has(attributes, "ltx_note_mark") => {
                    let told = part.pass(name);
                    mark = part.words(told);
                }
                Token::Open { attributes, .. }
                    if has(attributes, "ltx_note_outer") || has(attributes, "ltx_note_content") => {}
                Token::Open { name, attributes } => part.element(name, attributes),
                Token::Text(text) => part.writer.text(&html::decode(text)),
                _ => {}
            }
        }
        self.formula(&[(mark.clone(), Style::Raised)]);
        self.notes.append(&mut part.notes);
        let text = markdown::one_line(&part.writer.finish());
        self.notes.push(format!("<sup>{}</sup> {text}", markdown::escape(&mark)));
    }

    /// Takes a picture's address, and its place in the text where it is a figure or stands by itself.
    fn picture(&mut self, attributes: &str) {
        let is_within = self.figures == 0 && self.writer.block.as_ref().is_some_and(|(_, text)| !text.is_empty());
        let address = html::attribute(attributes, "src").or_else(|| html::attribute(attributes, "data"));
        let Some(address) = address.filter(|_| !is_within) else { return };
        self.figure(Figure::At(address), attributes);
    }

    /// Keeps a picture, and its place in the text with its width there.
    fn figure(&mut self, figure: Figure, attributes: &str) {
        let width = html::attribute(attributes, "width").and_then(|width| width.parse::<f32>().ok()).unwrap_or(0.0);
        self.pictures.push(figure);
        self.whole(Kind::Picture((width * 10.0 / EM) as u16), self.pictures.len().to_string());
    }

    /// The stretches of text within a drawing.
    fn boxes(&self, drawing: Range<usize>) -> Vec<Range<usize>> {
        let mut part = self.over(drawing.clone());
        let mut boxes = Vec::new();
        for at in drawing {
            if at >= part.at
                && let Token::Open { name: name @ BOX, .. } = self.tokens[at]
            {
                part.at = at + 1;
                boxes.push(part.pass(name));
            }
        }
        boxes
    }

    /// Takes a drawing: a mark within a line as its sign, what is but a frame around whole pieces of text as these, any other that stands by itself as a picture, after those that stand in it.
    fn drawing(&mut self, name: &str, attributes: &str) {
        let range = self.pass(name);
        let line = self.writer.block.as_ref().map(|(_, text)| text.as_str());
        if let Some(sign) = line.and_then(|_| mark(attributes, &self.tokens[range.clone()])) {
            return self.writer.text(sign.encode_utf8(&mut [0; 4]));
        }
        let boxes = self.boxes(range.clone());
        // The element of a box may be the piece itself.
        let is_piece =
            |text: &Range<usize>| self.tokens[text.start - 1..text.end].iter().any(|token| opens(token, PIECE));
        if !boxes.is_empty() && boxes.iter().all(is_piece) {
            let (tokens, next) = (self.tokens, self.at);
            for text in boxes {
                (self.tokens, self.at) = (&tokens[..text.end], text.start);
                self.within(BOX);
            }
            (self.tokens, self.at) = (tokens, next);
        } else if line.is_none_or(str::is_empty) {
            self.pictures_in(range.clone());
            let file = self.drawn(attributes, range);
            self.figure(Figure::Drawn(file), attributes);
        }
    }

    /// Takes the pictures that stand in a stretch of tokens.
    fn pictures_in(&mut self, range: Range<usize>) {
        for token in &self.tokens[range] {
            if let Token::Open { name, attributes } = token
                && is_among(name, &["img", "object"])
            {
                self.picture(attributes);
            }
        }
    }

    /// The file of a drawing: as the page has it, but its texts as Markdown, a line each where they have several, with the size they are set in.
    fn drawn(&self, attributes: &str, range: Range<usize>) -> String {
        let mut file = format!("<svg {attributes}>");
        let mut part = self.over(range);
        while let Some(token) = part.next() {
            match token {
                Token::Open { name: name @ BOX, attributes } => {
                    let text = part.pass(name);
                    let em = font_size(attributes, "pt").map_or(EM, |points| points * EM / POINTS);
                    // The sides of a whole piece of text are told in ems.
                    let side = |name: &str| {
                        let side = html::attribute(attributes, name).unwrap_or_default();
                        let ems = side.strip_suffix("em").and_then(|ems| ems.parse::<f32>().ok());
                        ems.map_or(side, |ems| (ems * em).to_string())
                    };
                    let sides = format!("width=\"{}\" height=\"{}\"", side("width"), side("height"));
                    let smaller = part.tokens[text.clone()].iter().find_map(|token| match token {
                        Token::Open { attributes, .. } => font_size(attributes, "%"),
                        _ => None,
                    });
                    let em = em * smaller.unwrap_or(100.0) / 100.0;
                    let words = Some(part.lines(text).join("\n")).filter(|words| words.len() <= TEXT_MOST);
                    let words = words.unwrap_or_default().replace('&', "&amp;").replace('<', "&lt;");
                    file += &format!("<{name} {sides} font-size=\"{em}\" {attributes}>{words}</{name}>");
                }
                Token::Open { name, attributes } => file += &format!("<{name} {attributes}>"),
                Token::Close(name) => file += &format!("</{name}>"),
                _ => {}
            }
        }
        file + "</svg>"
    }

    /// The text of a stretch of tokens as Markdown, on one line.
    fn marked(&self, range: Range<usize>) -> String {
        let mut part = self.over(range);
        part.writer.begin(Kind::Paragraph);
        while let Some(token) = part.next() {
            match token {
                Token::Open { name, attributes } => part.element(name, attributes),
                Token::Text(text) => part.writer.text(&html::decode(text)),
                _ => {}
            }
        }
        markdown::one_line(&part.writer.finish())
    }

    /// The text of a stretch of tokens in the lines it is set in.
    fn lines(&self, range: Range<usize>) -> Vec<String> {
        let is_break = |token: &Token| {
            matches!(token, Token::Open { name: "br", .. })
                || ["ltx_p", "ltx_tr"].iter().any(|class| opens(token, class))
        };
        let starts = range.clone().filter(|at| is_break(&self.tokens[*at]));
        let mut start = range.start;
        let lines = starts.chain([range.end]).map(|end| self.marked(core::mem::replace(&mut start, end)..end));
        lines.filter(|line| !line.is_empty()).collect()
    }

    /// Sets a table in columns, under the pictures that stand in it; one that takes more than a text may still hold is left out.
    fn table(&mut self, name: &str) {
        let range = self.pass(name);
        let (mut part, room) = (self.over(range), self.writer.room());
        let (mut grid, mut held): (Vec<Vec<String>>, usize) = (Vec::new(), 0);
        while held <= room
            && let Some(token) = part.next()
        {
            let Token::Open { name, attributes } = token else { continue };
            if has(attributes, "ltx_tr") {
                grid.push(Vec::new());
            } else if has(attributes, "ltx_td") {
                let cell = part.pass(name);
                self.pictures_in(cell.clone());
                let text = self.words(cell);
                let across = html::attribute(attributes, "colspan").and_then(|count| count.parse().ok()).unwrap_or(1);
                if let Some(row) = grid.last_mut() {
                    let cells = [text].into_iter().chain((1..across).map(|_| String::new()));
                    // No more columns than the panel has are shown, whatever a page asks for.
                    for cell in cells.take(COLUMNS - row.len()) {
                        held += cell.len() + 1;
                        row.push(cell);
                    }
                }
            }
        }
        let table = if held > room { String::new() } else { columns(&grid, room) };
        if !table.is_empty() {
            self.whole(Kind::Fixed, table);
        }
    }

    /// Keeps a program in its lines; one that takes more than a text may still hold is left out.
    fn listing(&mut self, name: &str) {
        let range = self.pass(name);
        let (mut part, room, mut lines) = (self.over(range), self.writer.room(), String::new());
        while lines.len() <= room
            && let Some(token) = part.next()
        {
            let Token::Open { name, attributes } = token else { continue };
            if has(attributes, "ltx_listingline") {
                let line = part.pass(name);
                let (mut line, mut text) = (self.over(line), String::new());
                while let Some(token) = line.next() {
                    match token {
                        Token::Open { name, attributes } if is_second(attributes) => drop(line.pass(name)),
                        Token::Open { name, .. } if name.eq_ignore_ascii_case("math") => {
                            let formula = line.pass(name);
                            text += &formula::plain(&formula::runs(&line.tokens[formula]));
                        }
                        Token::Text(written) => text += &html::decode(written).replace('\n', ""),
                        _ => {}
                    }
                }
                lines += &[&text, "\n"].concat();
            }
        }
        self.whole(Kind::Fixed, if lines.len() > room { String::new() } else { lines });
    }
}

fn opens(token: &Token, class: &str) -> bool {
    matches!(token, Token::Open { attributes, .. } if has(attributes, class))
}

/// The size of its letters that an element's style tells in a unit.
fn font_size(attributes: &str, unit: &str) -> Option<f32> {
    let style = html::attribute(attributes, "style")?;
    let mut sizes = html::declarations(&style).filter(|(property, _)| *property == "font-size");
    sizes.find_map(|(_, size)| size.strip_suffix(unit)?.parse().ok())
}

/// The sign for a drawing that is a mark: one that holds no text and is no larger than a letter.
fn mark(attributes: &str, tokens: &[Token]) -> Option<char> {
    let side = |name: &str| html::attribute(attributes, name)?.parse::<f32>().ok();
    let is_small = side("width")? <= EM && side("height")? <= EM;
    let is_text = |token: &Token| matches!(token, Token::Open { name: BOX, .. });
    if !is_small || tokens.iter().any(is_text) {
        return None;
    }
    let paths = tokens.iter().filter_map(|token| match token {
        Token::Open { name: "path", attributes } => Some(html::attribute(attributes, "style").unwrap_or_default()),
        _ => None,
    });
    let empty: Vec<bool> = paths.map(|style| style.contains("fill:none")).collect();
    Some(match (empty.contains(&false), empty.contains(&true)) {
        (true, false) => MARKS[0],
        (false, _) => MARKS[1],
        (true, true) => MARKS[2],
    })
}

/// Whether a token begins what is said of a person after the name.
fn is_after_name(token: &Token) -> bool {
    let is_mark = matches!(token, Token::Open { name, .. } if is_among(name, &["br", "sup"]));
    is_mark || ["ltx_note", "ltx_contact", "ltx_td"].iter().any(|class| opens(token, class))
}

fn is_second(attributes: &str) -> bool {
    html::has_class(attributes, |class| SECOND.contains(&class))
}

/// A table's rows as lines of columns, the widest columns broken into lines where all of them are wider than the panel; nothing where that takes more than so many bytes.
fn columns(grid: &[Vec<String>], most: usize) -> String {
    let count = grid.iter().map(Vec::len).max().unwrap_or(0);
    let wide = |text: &str| text.chars().count();
    let mut widths = vec![0; count];
    for (place, cell) in grid.iter().flat_map(|row| row.iter().enumerate()) {
        widths[place] = widths[place].max(wide(cell)).min(COLUMNS);
    }
    while widths.iter().sum::<usize>() + BETWEEN.len() * count.saturating_sub(1) > COLUMNS {
        let Some(widest) = widths.iter_mut().max().filter(|width| **width > 1) else { break };
        *widest -= 1;
    }
    let mut table = String::new();
    for row in grid {
        let cells: Vec<Vec<String>> = row.iter().zip(&widths).map(|(cell, width)| broken(cell, *width)).collect();
        for at in 0..cells.iter().map(Vec::len).max().unwrap_or(0) {
            let mut line = String::new();
            for (cell, width) in cells.iter().zip(&widths) {
                let part = cell.get(at).map_or("", String::as_str);
                line += part;
                line.extend((wide(part)..width + BETWEEN.len()).map(|_| ' '));
            }
            table += &[line.trim_end(), "\n"].concat();
            if table.len() > most {
                return String::new();
            }
        }
    }
    table
}

/// A cell's text in lines no wider than its column, broken between words, and within one that is wider.
fn broken(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let letters: Vec<char> = word.chars().collect();
        for part in letters.chunks(width.max(1)) {
            let joined = lines.last().filter(|_| part.len() == letters.len());
            match joined.filter(|line| line.chars().count() + 1 + part.len() <= width) {
                Some(_) => lines.iter_mut().last().into_iter().for_each(|line| {
                    line.push(' ');
                    line.extend(part);
                }),
                None => lines.push(part.iter().collect()),
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(body: &str) -> Extract {
        let page = [
            "<html><body><nav><p>Menu</p></nav><div class=\"ltx_page_content\"><article class=\"ltx_document\">",
            body,
            "</article></div><div id=\"stamp\">arXiv:2612.00001v2 [cs.OS] 15 Dec 2026</div></body></html>",
        ];
        extract(&html::tokens(&page.concat())).expect("a paper")
    }

    #[test]
    fn paper_with_its_head_sections_and_references() {
        let paper = read(
            "<h1 class=\"ltx_title ltx_title_document\">On Clocks</h1><div class=\"ltx_authors\"><span class=\"ltx_creator\"><span class=\"ltx_personname\">A. Writer<sup>1</sup><br>Some Place</span></span><span class=\"ltx_personname\">B. Other </span></div><div class=\"ltx_abstract\"><h6 class=\"ltx_title\">Abstract</h6><p class=\"ltx_p\">In short.</p></div><section><h2 class=\"ltx_title\"><span class=\"ltx_tag\">1 </span>Opening</h2><div class=\"ltx_para\"><p class=\"ltx_p\">A <span class=\"ltx_text ltx_font_italic\">slanted</span> word <cite>[<a href=\"#1\">7</a>]</cite>.</p></div><ul><li class=\"ltx_item\"><span class=\"ltx_tag ltx_tag_item\">•</span><div><p class=\"ltx_p\">One.</p></div></li></ul></section><section class=\"ltx_bibliography\"><h2>References</h2><ul><li class=\"ltx_bibitem\"><span class=\"ltx_tag\">[7]</span> <span class=\"ltx_bibblock\">C. Third.</span> <span class=\"ltx_bibblock ltx_bib_cited\">Cited by: 1.</span></li></ul></section>",
        );
        assert_eq!(
            [&paper.title, &paper.author, &paper.publication, &paper.published],
            ["On Clocks", "A. Writer, B. Other", "arXiv", "2026-12-15"]
        );
        assert_eq!(
            paper.markdown,
            "## Abstract\n\nIn short.\n\n## 1 Opening\n\nA *slanted* word [7].\n\n- One.\n\n## References\n\n- [7] C. Third.\n"
        );
        assert!(extract(&html::tokens("<article><p>Another page.</p></article>")).is_none());
    }

    #[test]
    fn formulas_stand_in_their_text_or_by_themselves() {
        let math = "<math><msup><mi>x</mi><mn>2</mn></msup></math>";
        let body = format!(
            "<p class=\"ltx_p\">Let {math}, so</p><table class=\"ltx_equation ltx_eqn_table\"><tbody><tr class=\"ltx_equation ltx_eqn_row\"><td></td><td>{math}</td><td><span class=\"ltx_tag ltx_tag_equation\">(3)</span></td></tr></tbody></table><p class=\"ltx_p\">holds.</p>"
        );
        assert_eq!(read(&body).markdown, "Let *x*<sup>2</sup>, so\n\n> *x*<sup>2</sup> (3)\n\nholds.\n");
    }

    #[test]
    fn notes_stand_after_their_paragraph() {
        let body = "<p class=\"ltx_p\">Said<span class=\"ltx_note ltx_role_footnote\"><sup class=\"ltx_note_mark\">1</sup><span class=\"ltx_note_outer\"><span class=\"ltx_note_content\"><sup class=\"ltx_note_mark\">1</sup><span class=\"ltx_tag ltx_tag_note\">1</span>Not quite.</span></span></span> so.</p><p class=\"ltx_p\">Next.</p>";
        assert_eq!(read(body).markdown, "Said<sup>1</sup> so.\n\n> <sup>1</sup> Not quite.\n\nNext.\n");

        let note = |mark: &str, text: &str| {
            let mark = format!("<sup class=\"ltx_note_mark\">{mark}</sup>");
            format!("<span class=\"ltx_note\">{mark}<span class=\"ltx_note_content\">{mark}{text}</span></span>")
        };
        let parts = "<span class=\"ltx_p\">Two</span><span class=\"ltx_p\">parts.</span>";
        let body =
            format!("<p class=\"ltx_p\">A{} and B{}.</p>", note("*", "<img src=\"a.png\"> One."), note("2", parts));
        let paper = read(&body);
        assert_eq!(
            paper.markdown,
            "A<sup>\\*</sup> and B<sup>2</sup>.\n\n> <sup>\\*</sup> One.\n\n> <sup>2</sup> Two parts.\n",
            "each on a line of its own, its mark as it is written"
        );
        assert_eq!(paper.pictures, [], "without a picture");

        let formula = "<span class=\"ltx_eqn_row\">x = 2</span>";
        let program = "<span class=\"ltx_listing\"><span class=\"ltx_listingline\">a  *= 2</span></span>";
        let body = format!("<p class=\"ltx_p\">C{}</p>", note("3", &["Let ", formula, " in ", program].concat()));
        let expected = "C<sup>3</sup>\n\n> <sup>3</sup> Let x = 2 in a \\*= 2\n";
        assert_eq!(read(&body).markdown, expected, "and without the marks of what stands by itself in it");

        let body = format!("<p class=\"ltx_p\">D{}</p>", note("4", &["Out", &note("5", "In."), "er."].concat()));
        let expected = "D<sup>4</sup>\n\n> <sup>5</sup> In.\n\n> <sup>4</sup> Out<sup>5</sup>er.\n";
        assert_eq!(read(&body).markdown, expected, "one within another before it");
    }

    #[test]
    fn text_goes_on_after_what_stands_in_it() {
        let line = |body: &str| read(&format!("<p class=\"ltx_p\">{body}</p>")).markdown;
        let icon = "<img src=\"icon.png\">";
        assert_eq!(line(&[icon, " One."].concat()), "![](1)\n\nOne.\n");
        let cell = "<span class=\"ltx_tabular\"><span class=\"ltx_tr\"><span class=\"ltx_td\">1</span></span></span>";
        assert_eq!(line(&["One ", cell, " two."].concat()), "One\n\n```\n1\n```\n\ntwo.\n");
        assert_eq!(line("One <span class=\"ltx_p\">two</span> three."), "One\n\ntwo\n\nthree.\n");
        let framed = "<svg><foreignObject><span class=\"ltx_minipage\"><span class=\"ltx_p\">two</span></span></foreignObject></svg>";
        assert_eq!(line(&["One ", framed, " three."].concat()), "One\n\ntwo\n\nthree.\n", "nor is a frame's lost");
        let dot = "<svg width=\"5\" height=\"5\"><path d=\"M 0 0\"></path></svg>";
        assert_eq!(line(&[dot, " is yes."].concat()), "\u{25CF} is yes.\n", "a mark may stand first");
        let curve = "<svg width=\"99\" height=\"9\"><path d=\"M 0 0\"></path></svg>";
        assert_eq!(line(&["One ", curve, " two."].concat()), "One two.\n", "a drawing within words is no figure");
        let caption = format!("<figure>{icon}<figcaption>One {icon} two.</figcaption></figure>");
        assert_eq!(read(&caption).markdown, "![](1)\n\n> One\n\n![](2)\n\n> two.\n", "each part as what it is");
        let item =
            |body: &str| read(&format!("<ul><li class=\"ltx_item\"><p class=\"ltx_p\">{body}</p></li></ul>")).markdown;
        assert_eq!(item(&[icon, " One."].concat()), "![](1)\n\n- One.\n");
        assert_eq!(item(&["One ", cell, " two."].concat()), "- One\n\n```\n1\n```\n\ntwo.\n", "an item has one mark");
    }

    #[test]
    fn figures_and_tables_keep_their_places() {
        let body = "<p class=\"ltx_p\">One.</p><figure class=\"ltx_figure\"><img src=\"1v1/a.png\" class=\"ltx_graphics\"><figcaption><span>Figure 1: </span>A clock.</figcaption></figure><figure class=\"ltx_table\"><table class=\"ltx_tabular\"><tr class=\"ltx_tr\"><th class=\"ltx_td\" colspan=\"2\">Both</th><th class=\"ltx_td\">C</th></tr><tr class=\"ltx_tr\"><td class=\"ltx_td\">1</td><td class=\"ltx_td\">22</td><td class=\"ltx_td\">3</td></tr></table></figure><p class=\"ltx_p\">With <img src=\"icon.png\"> an icon.</p>";
        let paper = read(body);
        assert_eq!(
            paper.markdown,
            "One.\n\n![](1)\n\n> Figure 1: A clock.\n\n```\nBoth      C\n1     22  3\n```\n\nWith an icon.\n"
        );
        assert_eq!(paper.pictures, [Figure::At("1v1/a.png".into())], "what stands within a line is no figure");
        let half = "<figure><img src=\"a.png\" width=\"69\"></figure>";
        assert_eq!(read(half).markdown, "![49](1)\n", "a width is told in the paper's own ems");
    }

    #[test]
    fn drawings_are_marks_frames_or_figures() {
        let dot = |style: &str| {
            format!("<svg width=\"5\" height=\"5\"><g><path style=\"{style}\" d=\"M 0 0\"></path></g></svg>")
        };
        let (full, none) = (dot("stroke:none"), dot("fill:none"));
        let cell = |content: &str| format!("<td class=\"ltx_td\">{content}</td>");
        let half = full.replace("</g>", "<path style=\"fill:none\" d=\"M 0 0\"></path></g>");
        let body = format!(
            "<p class=\"ltx_p\">Here {full} is yes.</p><table class=\"ltx_tabular\"><tr class=\"ltx_tr\">{}{}</tr></table>",
            cell(&none),
            cell(&half)
        );
        assert_eq!(read(&body).markdown, "Here \u{25CF} is yes.\n\n```\n\u{25CB}  \u{25D0}\n```\n");

        let text = |style: &str, content: &str| {
            format!(
                "<g><foreignObject style=\"{style}\" width=\"27.68\" height=\"9\"><span>{content}</span></foreignObject></g>"
            )
        };
        let framed = text("", "<span class=\"ltx_minipage\"><span class=\"ltx_p\">Framed.</span></span>");
        let framed = read(&format!("<svg width=\"400\" height=\"99\"><path d=\"M 0 0\"></path>{framed}</svg>"));
        assert_eq!((framed.markdown.as_str(), framed.pictures.len()), ("Framed.\n", 0), "a frame leaves its text");

        let label = "<math><mi>a</mi><mo>&lt;</mo><mi>b</mi></math><br><span style=\"font-size:50%;\">c</span>";
        let label = text("--ltx-fo-width:2em;font-size:7.227pt", label).replace("\"9\"", "\"2em\"");
        let paper =
            read(&format!("<figure><svg width=\"138.4\" height=\"9\"><path d=\"M 0 0\"></path>{label}</svg></figure>"));
        assert_eq!(paper.markdown, "![100](1)\n");
        let [Figure::Drawn(file)] = paper.pictures.as_slice() else { panic!("a drawing: {:?}", paper.pictures) };
        assert!(file.starts_with("<svg width=\"138.4\" height=\"9\"><path d=\"M 0 0\"></path>"), "{file}");
        let told = |name: &str| file.split(&format!(" {name}=\"")).nth(2).and_then(|rest| rest.split('"').next());
        assert_eq!(told("width"), Some("27.68"));
        assert!(told("height").is_some_and(|height| height.starts_with("20.0")), "two of its own ems: {file}");
        assert!(file.contains(" font-size=\"5.0"), "{file}");
        assert!(file.ends_with(">*a* &lt; *b*\nc</foreignObject></g></svg>"), "{file}");
    }

    #[test]
    fn wide_tables_are_broken_into_the_panels_columns() {
        let long = "word ".repeat(30);
        let table = columns(&[vec!["Name".into(), long.clone(), "End".into()]], TEXT_MOST);
        assert!(table.lines().count() > 1 && table.lines().all(|line| line.chars().count() <= COLUMNS), "{table}");
        assert!(table.starts_with("Name  word") && table.lines().next().is_some_and(|line| line.ends_with("End")));
        assert_eq!(broken("abcdef gh", 4), ["abcd", "ef", "gh"], "a word wider than its column is cut");
    }

    #[test]
    fn hostile_pages_end() {
        let text = "<p class=\"ltx_p\">One.</p>";
        let boxes = "<svg><foreignObject>";
        let note = "<span class=\"ltx_note\">";
        for open in ["<span>", "<section>", boxes, &["<p>", boxes].concat(), "<td class=\"ltx_tabular ltx_td\">", note]
        {
            let deep = open.repeat(2 * html::DEEPEST);
            assert!(read(&[text, &deep, text].concat()).markdown.starts_with("One.\n"), "{open}");
        }
        let left_open = [
            "<span class=\"ltx_note\"><p></span>",
            "<svg><foreignObject class=\"ltx_minipage\"><p></foreignObject></svg>",
            "<table class=\"ltx_tabular\"><tr class=\"ltx_tr\"><td class=\"ltx_td\"></table><img src=\"a.png\">",
            "<div class=\"ltx_listing\"><p class=\"ltx_listingline\">1</div>",
        ];
        for part in left_open {
            let paper = read(&[&part.repeat(html::DEEPEST), text].concat());
            let count = [paper.pictures.len(), paper.markdown.matches('1').count()].into_iter().max();
            assert!(count <= Some(html::DEEPEST) && paper.markdown.contains("One.\n"), "nothing is read twice: {part}");
        }
        let row = |cells: &str| {
            read(&format!("<table class=\"ltx_tabular\"><tr class=\"ltx_tr\">{cells}</tr></table>")).markdown
        };
        let across = row("<td class=\"ltx_td\" colspan=\"4000000000\">1</td>");
        assert_eq!(across, "```\n1\n```\n", "a cell across more columns than there are");
        let many = row(&"<td class=\"ltx_td\">1</td>".repeat(100_000));
        assert_eq!(many.matches('1').count(), COLUMNS, "more cells than there are columns");
        let long = row(&["<td class=\"ltx_td\">", &"1".repeat(100_000), "</td>"].concat());
        assert_eq!(long.lines().count(), 2 + 100_000 / COLUMNS, "a word of more letters");
    }

    #[test]
    fn what_takes_more_than_a_text_may_hold_is_left_out() {
        let table = |rows: &str| format!("<p class=\"ltx_p\">One.</p><table class=\"ltx_tabular\">{rows}</table>");
        let narrow = "<td class=\"ltx_td\">1</td>".repeat(26);
        let padded = |letters: usize| {
            table(&format!("<tr class=\"ltx_tr\">{narrow}<td class=\"ltx_td\">{}</td></tr>", "1".repeat(letters)))
        };
        // Two letters of the long cell are left to a line of 80 columns.
        let lines = |letters: usize| letters / 2 * (COLUMNS + 1);
        let fitting = 2 * TEXT_MOST / (COLUMNS + 1) - 2;
        let paper = read(&[padded(fitting), padded(2), padded(fitting)].concat()).markdown;
        assert_eq!(paper.matches("```").count(), 2, "neither one beside others nor one by itself goes over it");
        assert!((lines(fitting)..TEXT_MOST).contains(&paper.len()), "{}", paper.len());
        let across = "<tr class=\"ltx_tr\"><td class=\"ltx_td\" colspan=\"80\">1</td></tr>";
        assert_eq!(read(&table(&across.repeat(1 + TEXT_MOST / COLUMNS))).markdown, "One.\n", "nor do empty cells");
        let program = |letters: usize| {
            let line = ["<p class=\"ltx_listingline\">", &"1".repeat(letters), "</p>"].concat();
            read(&["<p class=\"ltx_p\">One.</p><div class=\"ltx_listing\">", &line, &line, "</div>"].concat()).markdown
        };
        assert_eq!((program(2).as_str(), program(TEXT_MOST / 2).as_str()), ("One.\n\n```\n11\n11\n```\n", "One.\n"));
        let label = |letters: usize| {
            let lines = ["1".repeat(letters), "1".repeat(letters)].join("<br>");
            let drawing = format!("<svg><foreignObject>{lines}</foreignObject></svg>");
            read(&["<p class=\"ltx_p\">One.</p>", &drawing].concat()).pictures.remove(0)
        };
        let Figure::Drawn(short) = label(2) else { panic!("a drawing") };
        let Figure::Drawn(long) = label(TEXT_MOST / 2) else { panic!("a drawing") };
        assert!(short.contains(">11\n11</") && long.contains("></foreignObject>"), "nor do a drawing's words");
    }

    #[test]
    fn programs_keep_their_lines() {
        let body = "<div class=\"ltx_listing\"><div class=\"ltx_listing_data\"><a>Save</a></div><div class=\"ltx_listingline\"><span class=\"ltx_tag ltx_tag_listingline\">1</span><span>if a:</span></div>\n<div class=\"ltx_listingline\"><span>    b()</span></div></div>";
        assert_eq!(read(body).markdown, "```\nif a:\n    b()\n```\n");
    }
}
