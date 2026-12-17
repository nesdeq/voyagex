use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::domain::archive::{Line, is_readable};
use crate::domain::sources::Source;
use crate::format::html::{self, Token};
use crate::net::http::unbroken;

/// The ids of the elements of a page that its lists stand between.
const LISTS: &str = "containerone";
const AFTER: &str = "containerauth";
/// The headings that hold a group's name and a line of it.
const GROUP: &str = "h3";
const LINE: &str = "h4";
/// What stands between a piece's title and its author.
const BY: [&str; 2] = [" by ", " By "];

/// The list of a page of The Electric Typewriter: its groups' names and the links under them; a group without a line is one itself.
pub fn lines(page: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut group: Option<Line> = None;
    let (mut is_listed, mut heading) = (false, None);
    let mut link: Option<(String, String)> = None;
    for token in html::tokens(page) {
        match token {
            Token::Open { name, attributes } => {
                match html::attribute(attributes, "id").as_deref() {
                    Some(LISTS) => is_listed = true,
                    Some(AFTER) => break,
                    _ => {}
                }
                if let Some(level) = [GROUP, LINE].into_iter().find(|level| name.eq_ignore_ascii_case(level)) {
                    heading = Some(level);
                } else if name.eq_ignore_ascii_case("a") && is_listed && heading.is_some() {
                    let href = html::attribute(attributes, "href");
                    link = href.map(|href| (unbroken(&href).trim().into(), String::new()));
                } else if !html::is_inline(name) {
                    link.iter_mut().for_each(|(_, text)| text.push(' '));
                }
            }
            Token::Text(text) => link.iter_mut().for_each(|(_, written)| written.push_str(&html::decode(text))),
            Token::Close(name) if name.eq_ignore_ascii_case("a") => {
                let Some((url, text)) = link.take() else { continue };
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if text.is_empty() || !is_readable(&url) {
                    continue;
                }
                let is_shelf = Source::of_address(&url) == Some(Source::Typewriter);
                let mut line = Line { title: text, url, is_shelf, ..Line::default() };
                if heading == Some(GROUP) {
                    lines.extend(group.replace(line));
                    continue;
                }
                if !is_shelf && let Some((title, author)) = BY.iter().find_map(|by| line.title.rsplit_once(by)) {
                    (line.title, line.author) = (title.to_string(), author.to_string());
                }
                line.group = group.take().map_or(String::new(), |group| group.title);
                lines.push(line);
            }
            Token::Close(name) if heading.is_some_and(|level| name.eq_ignore_ascii_case(level)) => heading = None,
            Token::Close(_) | Token::Raw(_) | Token::Code(_) => {}
        }
    }
    lines.extend(group);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<body><nav><h4><a href=\"https://tetw.org/About\">About</a></h4></nav><div id=\"containerone\"><h1>Great Articles</h1><h3><a href=\"https://tetw.org/Clocks\">Clocks &amp; Time</a></h3><hr><h4><a href=\"https://aeon.co/essays/a\">The Long Second<br>by A. Writer</a></h4><h4><a href=\"\nhttp://www.example.org/\n\nb\">Side by Side by B. Writer</a><h4><a href=\"https://example.org/c.pdf\">A File by C. Writer</a></h4><hr><h4><a href=\"https://tetw.org/Clocks\">20 more articles about time</a></h4><h3><a href=\"https://tetw.org/Life\">Life</a></h3><br><h3><a href=\"https://tetw.org/Death\">Death</a></h3></div><div id=\"containerauth\"><h4><a href=\"https://tetw.org/Contact\">Contact</a></h4></div></body>";

    #[test]
    fn page_into_lines() {
        let line = |group: &str, title: &str, author: &str, url: &str, is_shelf: bool| Line {
            group: group.into(),
            title: title.into(),
            author: author.into(),
            url: url.into(),
            is_shelf,
            ..Line::default()
        };
        let expected = [
            line("Clocks & Time", "The Long Second", "A. Writer", "https://aeon.co/essays/a", false),
            line("", "Side by Side", "B. Writer", "http://www.example.org/b", false),
            line("", "20 more articles about time", "", "https://tetw.org/Clocks", true),
            line("", "Life", "", "https://tetw.org/Life", true),
            line("", "Death", "", "https://tetw.org/Death", true),
        ];
        assert_eq!(
            lines(PAGE),
            expected,
            "pieces under their group, no file, shelves of their own, no menu around them"
        );
    }
}
