use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::base::text;
use crate::base::time::month;
use crate::domain::archive::{BY, Line, is_readable};
use crate::format::html::{self, Token};
use crate::net::http::Url;

/// What the pages around the lists end with.
const PAGE: &str = ".html";
/// The elements that begin a row of a list, or end it.
const ROWS: [&str; 2] = ["tr", "table"];
/// The names of those who wrote a text have no more words than this.
const NAME_WORDS: usize = 8;
/// The bytes a word takes with the space after it, in English.
const WORD_BYTES: usize = 6;

/// What a list says beside a link, in the order it says it: plain, bold, or slanted.
#[derive(Default)]
struct Told {
    size: Option<usize>,
    plain: String,
    bold: String,
    slanted: String,
}

/// A row of a list on its way into a line: where its link leads, the link's text, and what is said beside it.
struct Entry {
    url: Url,
    label: String,
    told: Told,
}

/// The list of a page of textfiles.com, from its address: each link with what its row says of it. A row that tells a size is a text, any other a further shelf.
pub fn lines(at: &Url, page: &str) -> Vec<Line> {
    let mut entries: Vec<Entry> = Vec::new();
    let (mut is_open, mut in_link, mut bold, mut slanted) = (false, false, 0usize, 0usize);
    for token in html::tokens(page) {
        match token {
            Token::Open { name, attributes } => {
                let is = |known: &str| name.eq_ignore_ascii_case(known);
                if ROWS.iter().any(|row| is(row)) {
                    (is_open, bold, slanted) = (false, 0, 0);
                } else if is("b") {
                    bold += 1;
                } else if is("i") {
                    slanted += 1;
                } else if is("a") {
                    let href = html::attribute(attributes, "href").filter(|href| is_beside(href));
                    let url = href.and_then(|href| at.join(&href)).filter(is_listed);
                    (is_open, in_link) = (url.is_some(), url.is_some());
                    entries.extend(url.map(|url| Entry { url, label: String::new(), told: Told::default() }));
                }
            }
            Token::Close(name) => {
                let is = |known: &str| name.eq_ignore_ascii_case(known);
                if is("a") {
                    in_link = false;
                } else if is("b") {
                    bold = bold.saturating_sub(1);
                } else if is("i") {
                    slanted = slanted.saturating_sub(1);
                } else if is("table") {
                    is_open = false;
                }
            }
            Token::Text(text) if is_open => {
                let Some(Entry { label, told, .. }) = entries.last_mut() else { continue };
                let words = text::line(&html::decode(text));
                if words.is_empty() {
                    continue;
                }
                let is_silent = told.plain.is_empty() && told.bold.is_empty();
                match words.parse() {
                    _ if in_link => label.push_str(&words),
                    Ok(size) if told.size.is_none() && is_silent => told.size = Some(size),
                    _ => {
                        let place = if slanted > 0 {
                            &mut told.slanted
                        } else if bold > 0 {
                            &mut told.bold
                        } else {
                            &mut told.plain
                        };
                        if !place.is_empty() {
                            place.push(' ');
                        }
                        place.push_str(&words);
                    }
                }
            }
            _ => {}
        }
    }
    entries.into_iter().map(line).collect()
}

/// Whether a link of a list leads further into the archive: not to the list itself, another site or the top of another section.
fn is_beside(href: &str) -> bool {
    !href.trim().is_empty() && !href.contains(':') && !href.starts_with(['/', '#', '.'])
}

/// Whether an address is a further list's or a text's: not that of a page around the lists, a picture or a packed file.
fn is_listed(url: &Url) -> bool {
    !url.pathname().to_ascii_lowercase().ends_with(PAGE) && is_readable(url)
}

fn line(entry: Entry) -> Line {
    let Entry { url, label, told } = entry;
    let Some(size) = told.size else {
        // A section's own name is its link's, a directory's within it what is said of it.
        let (title, said) = match told.bold.is_empty() {
            true => (label, [told.plain, told.slanted].join(" ").trim().to_string()),
            false => (told.bold, told.slanted),
        };
        let url = if url.path.ends_with('/') { url.to_string() } else { format!("{url}/") };
        return Line { title, said, url, is_shelf: true, ..Line::default() };
    };
    let mut title = if told.bold.is_empty() { told.plain } else { told.bold };
    let (mut published, mut said) = (String::new(), told.slanted);
    // What stands in brackets after the title or after the author is a date, or a word on the text.
    let mut part = |title: &mut String| {
        let Some((before, within)) = title.strip_suffix(')').and_then(|title| title.rsplit_once('(')) else { return };
        match date(within) {
            Some(date) => published = date,
            None if said.is_empty() => said = within.into(),
            None => said = format!("{within}. {said}"),
        }
        *title = before.trim_end().into();
    };
    part(&mut title);
    let author = BY.iter().find_map(|by| title.rsplit_once(by)).and_then(|(before, name)| {
        let is_name = name.starts_with(char::is_uppercase) && name.split_whitespace().count() <= NAME_WORDS;
        // What was typed or compiled by somebody was written by somebody else.
        let is_written = !before.ends_with("ed");
        let (rest, last) = before.rsplit_once(' ').unwrap_or(("", before));
        let title = if last.eq_ignore_ascii_case("written") { rest } else { before };
        let title = title.trim_end_matches([',', ' ']);
        (is_name && is_written && !title.is_empty()).then(|| (title.to_string(), name.to_string()))
    });
    let (mut title, author) = author.unwrap_or((title, String::new()));
    part(&mut title);
    Line {
        title: if title.is_empty() { label } else { title },
        author,
        url: url.to_string(),
        published,
        length: length(size / WORD_BYTES),
        said,
        ..Line::default()
    }
}

/// About how many words a text has, to the tens below a thousand and to the hundreds above.
fn length(words: usize) -> String {
    let unit = if words < 1000 { 10 } else { 100 };
    format!("about {} words", (words.div_ceil(unit) * unit).max(unit))
}

/// The date that words give, as `yyyy-mm-dd`, or as much of that as they tell: `January 15, 1984`, `February 1992`, `1990`.
fn date(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split([' ', ',']).filter(|word| !word.is_empty()).collect();
    let (year, before) = words.split_last()?;
    let is_year = year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit());
    match *before {
        _ if !is_year => None,
        [] => Some((*year).into()),
        [name] => Some(format!("{year}-{:02}", month(name)?)),
        [name, day] => {
            let day: u8 = day.trim_end_matches(char::is_alphabetic).parse().ok()?;
            Some(format!("{year}-{:02}-{day:02}", month(name)?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRECTORY: &str = "<A HREF=\"filestats.html\">File Statistics</A> for it<TABLE WIDTH=700><TR><TD><B><A HREF=\"anarchy\">Anarchy</A></B><BR><I>Files that <B>YOU SHOULD NOT FOLLOW</B></I><BR><TD><B><A HREF=\"apple\">Apple II's</A></B><BR><I>Apple II Lore</I><BR></TABLE><A HREF=\"mailto:a@example.org\">a</A>";
    const SECTION: &str = "<H1>Stories</H1>See the <A HREF=\"/etext\">Electronic Text</A> section.<TABLE WIDTH=100%><TR VALIGN=TOP><TD VALIGN=TOP><B><A HREF=\"SRE\">SRE</A></B><TAB TO=T><TD WIDTH=20></TD><TD><B>The Solar Realms</B></TD></TR><TR><TD>&nbsp;</TD></TR><TR VALIGN=TOP><TD ALIGN=TOP><A HREF=\"100west.txt\">100west.txt</A>  <tab to=T><TD> 20839<BR><TD> Going 100 West by 53 North by J. Writer (1990)\n<TR VALIGN=TOP><TD ALIGN=TOP><A HREF=\"z.txt\">z.txt</A>  <tab to=T><TD> 616<BR><TD> Zombies by S. Other (A Spoof)\n<TR><TD><A HREF=\"bare\">bare</A>  <tab to=T><TD> 12<BR><TD>\n<TR><TD><A HREF=\"\r\">\r</A>  <tab to=T><TD> 2<BR><TD>\n<TR><TD><A HREF=\"list.zip\">list.zip</A>  <tab to=T><TD> 3968<BR><TD> Packed</TABLE><A HREF=\"http://archives.example.org/stories.zip\">all</A>";

    fn at(path: &str) -> Url {
        Url::parse(&format!("http://textfiles.com{path}")).expect("an address")
    }

    #[test]
    fn directory_into_shelves() {
        let lines = lines(&at("/directory.html"), DIRECTORY);
        let told: Vec<(&str, &str, &str, bool)> = lines
            .iter()
            .map(|line| (line.title.as_str(), line.said.as_str(), line.url.as_str(), line.is_shelf))
            .collect();
        let expected = [
            ("Anarchy", "Files that YOU SHOULD NOT FOLLOW", "http://textfiles.com/anarchy/", true),
            ("Apple II's", "Apple II Lore", "http://textfiles.com/apple/", true),
        ];
        assert_eq!(told, expected, "each section with what is said of it, none of the links around them");
    }

    #[test]
    fn section_into_shelves_and_texts() {
        let lines = lines(&at("/stories/"), SECTION);
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!((lines[0].title.as_str(), lines[0].is_shelf), ("The Solar Realms", true));
        assert_eq!(lines[0].url, "http://textfiles.com/stories/SRE/");
        let west = Line {
            title: "Going 100 West by 53 North".into(),
            author: "J. Writer".into(),
            url: "http://textfiles.com/stories/100west.txt".into(),
            published: "1990".into(),
            length: "about 3500 words".into(),
            ..Line::default()
        };
        assert_eq!(lines[1], west);
        assert_eq!(
            (lines[2].author.as_str(), lines[2].said.as_str()),
            ("S. Other", "A Spoof"),
            "what is no date is said"
        );
        assert_eq!(
            (lines[3].title.as_str(), lines[3].length.as_str()),
            ("bare", "about 10 words"),
            "by its file's name"
        );
    }

    #[test]
    fn best_texts_tell_what_they_are() {
        let page = "<TABLE><TR><TD><A HREF=\"a.txt\">a.txt</A><tab to=T><TD> 3968<BR><TD> <B>Area Codes, by D. Writer (January 15, 1984)</B><BR><I>A snapshot of the time.</I><BR>&nbsp<TR><TD><A HREF=\"b\">b</A><TD> 99<BR><TD> <B>The Line #1, Transcribed by Agent 003</B><TR><TD><A HREF=\"c\">c</A><TD> 99<BR><TD> <B>Days (November 18, 1991) by A. One and The Other Two</B></TABLE>";
        let lines = lines(&at("/100/"), page);
        assert_eq!((lines[0].title.as_str(), lines[0].author.as_str()), ("Area Codes", "D. Writer"));
        assert_eq!((lines[0].published.as_str(), lines[0].said.as_str()), ("1984-01-15", "A snapshot of the time."));
        assert_eq!(lines[1].author, "", "who transcribed it did not write it");
        let days = (lines[2].title.as_str(), lines[2].author.as_str(), lines[2].published.as_str());
        assert_eq!(days, ("Days", "A. One and The Other Two", "1991-11-18"), "a date before the author");

        let titled = |told: &str| {
            let line = super::lines(&at("/100/"), &format!("<A HREF=\"a\">a</A><TD> 99<BR><TD> {told}")).remove(0);
            (line.title, line.author)
        };
        for (told, title) in [("Snow", "Snow"), ("Days, Written", "Days"), ("The Unwritten", "The Unwritten")] {
            assert_eq!(titled(&[told, " by A. One"].concat()), (title.into(), "A. One".into()), "{told}");
        }
        assert_eq!(titled("Written by A. One"), ("Written by A. One".into(), String::new()), "a title is never empty");
    }

    #[test]
    fn dates_in_words() {
        let dates = ["February 1992", "Aug 3rd, 1985", "1990", "Spoof", "From 1990", "May 4 x 1990"].map(date);
        let expected = [Some("1992-02"), Some("1985-08-03"), Some("1990"), None, None, None];
        assert_eq!(dates.each_ref().map(Option::as_deref), expected);
    }
}
