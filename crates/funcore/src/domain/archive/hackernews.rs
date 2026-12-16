use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::base::text;
use crate::domain::archive::{Line, is_readable};
use crate::domain::sources::{self, Source};
use crate::format::html::{self, Token};
use crate::net::http::Url;

/// The lists a reader chooses among, each by its path, its name and what it holds.
const LISTS: [(&str, &str, &str); 5] = [
    ("news", "Top stories", "The front page as it is now"),
    ("best", "Best stories", "The most voted for of the last days"),
    ("front", "Yesterday", "The front page of the day before"),
    ("ask", "Ask HN", "Questions, with what is answered"),
    ("show", "Show HN", "What readers have made"),
];

/// What a title ends with whose link leads to no text, but for a paper's.
const MEDIA: [&str; 2] = ["[video]", "[pdf]"];

/// What of a story the text that follows is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Nothing,
    Title,
    Score,
    User,
    /// The text of any other link, which is the count of the comments where it says so.
    Link,
}

/// The first shelf: the lists there are.
pub fn lists() -> Vec<Line> {
    let line = |(path, title, said): (&str, &str, &str)| Line {
        title: title.into(),
        said: said.into(),
        url: [Source::HackerNews.feed(), path].concat(),
        is_shelf: true,
        ..Line::default()
    };
    LISTS.into_iter().map(line).collect()
}

/// The stories of a list, from its address.
pub fn lines(at: &Url, page: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let (mut in_title, mut part) = (false, Part::Nothing);
    for token in html::tokens(page) {
        match token {
            Token::Open { name, attributes } => {
                let class = html::attribute(attributes, "class").unwrap_or_default();
                let href = html::attribute(attributes, "href").unwrap_or_default();
                let is_link = name.eq_ignore_ascii_case("a");
                if class == "titleline" {
                    in_title = true;
                } else if is_link && core::mem::take(&mut in_title) {
                    let url = at.join(&href).map(|url| url.to_string()).unwrap_or_default();
                    lines.push(Line { url, ..Line::default() });
                    part = Part::Title;
                } else if class == "score" {
                    part = Part::Score;
                } else if class == "age" {
                    let day = html::attribute(attributes, "title").as_deref().and_then(text::day).map(String::from);
                    lines.iter_mut().last().into_iter().zip(day).for_each(|(line, day)| line.published = day);
                } else if is_link {
                    part = if href.starts_with("user?") { Part::User } else { Part::Link };
                }
            }
            Token::Close(_) => part = Part::Nothing,
            Token::Text(text) if part != Part::Nothing => {
                let Some(line) = lines.last_mut() else { continue };
                let text = html::decode(text);
                match part {
                    Part::Title => line.title.push_str(&text),
                    Part::Score => line.length = text,
                    // Who posted a link did not write what it leads to.
                    Part::User if is_own(line) => line.author = text,
                    Part::Link if text.ends_with("comments") || text.ends_with("comment") => {
                        line.length = [line.length.as_str(), &text].join(", ");
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    // An advertisement for a job has no points.
    lines.retain(|line| {
        let is_paper = Url::parse(&line.url).is_some_and(|url| sources::is_paper(&url));
        let is_text = is_paper || !MEDIA.iter().any(|mark| line.title.ends_with(mark)) && is_readable(&line.url);
        is_text && !line.title.is_empty() && !line.length.is_empty()
    });
    lines
}

/// Whether a line is a thread of Hacker News itself.
fn is_own(line: &Line) -> bool {
    Url::parse(&line.url).and_then(|url| Source::of_page(&url)) == Some(Source::HackerNews)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<tr class=\"athing submission\" id=\"1\"><td class=\"title\"><span class=\"rank\">1.</span></td><td class=\"votelinks\"><a id='up_1' href='vote?id=1'><div class='votearrow'></div></a></td><td class=\"title\"><span class=\"titleline\"><a href=\"https://example.org/walk\">A Walk &amp; a Talk</a><span class=\"sitebit comhead\"> (<a href=\"from?site=example.org\"><span class=\"sitestr\">example.org</span></a>)</span></span></td></tr><tr><td class=\"subtext\"><span class=\"score\" id=\"score_1\">445 points</span> by <a href=\"user?id=poster\">poster</a> <span class=\"age\" title=\"2026-12-16T11:02:32 1797418952\"><a href=\"item?id=1\">2 hours ago</a></span> | <a href=\"item?id=1\">239&nbsp;comments</a></td></tr><tr class=\"athing submission\" id=\"2\"><td><span class=\"titleline\"><a href=\"item?id=2\">Ask HN: Why?</a></span></td></tr><tr><td><span class=\"score\">1 point</span> by <a href=\"user?id=asker\">asker</a> <span class=\"age\" title=\"2026-12-15T18:02:09\"><a href=\"item?id=2\">20 hours ago</a></span> | <a href=\"item?id=2\">discuss</a></td></tr><tr class=\"athing\"><td><span class=\"titleline\"><a href=\"https://example.org/paper.pdf\">A Paper</a></span></td></tr><tr><td><span class=\"score\">9 points</span></td></tr><tr class=\"athing\"><td><span class=\"titleline\"><a href=\"https://example.org/w\">A Film [video]</a></span></td></tr><tr><td><span class=\"score\">9 points</span></td></tr><tr class=\"athing\"><td><span class=\"titleline\"><a href=\"https://example.org/jobs\">A Firm Is Hiring</a></span></td></tr>";

    #[test]
    fn list_into_stories() {
        let at = Url::parse("https://news.ycombinator.com/news").expect("an address");
        let expected = [
            Line {
                title: "A Walk & a Talk".into(),
                url: "https://example.org/walk".into(),
                published: "2026-12-16".into(),
                length: "445 points, 239 comments".into(),
                ..Line::default()
            },
            Line {
                title: "Ask HN: Why?".into(),
                author: "asker".into(),
                url: "https://news.ycombinator.com/item?id=2".into(),
                published: "2026-12-15".into(),
                length: "1 point".into(),
                ..Line::default()
            },
        ];
        assert_eq!(lines(&at, PAGE), expected, "who posted a link is not its author; no file, no film, no job");
        let print =
            PAGE.replace("https://example.org/w\">A Film [video]", "https://arxiv.org/pdf/2612.23815\">A Paper [pdf]");
        assert_eq!(lines(&at, &print).len(), 3, "a paper's print stands for its text");
    }

    #[test]
    fn lists_lead_to_hacker_news() {
        let lists = lists();
        assert!(lists.iter().all(|line| line.is_shelf && is_own(line) && !line.said.is_empty()));
        assert_eq!(lists[0].url, "https://news.ycombinator.com/news");
    }
}
