use alloc::string::String;
use alloc::vec::Vec;

use crate::base::text;
use crate::domain::sources::Source;
use crate::format::html::{self, Token};
use crate::format::markdown::Kind;

/// The elements that never hold an article's own text: pictures with their captions, asides, forms, and what is no text at all.
const DROPPED: [&str; 12] =
    ["figure", "aside", "script", "style", "form", "button", "iframe", "nav", "svg", "noscript", "footer", "table"];
/// The elements that have no content and so no closing tag.
const VOID: [&str; 9] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "wbr"];
const VOID_HEAD: [&str; 4] = ["link", "meta", "source", "track"];
const HEADINGS: [&str; 3] = ["h2", "h3", "h4"];
const IMAGE: &str = "og:image";
const ESCAPED: [char; 2] = ['*', '\\'];

/// The word that begins a class of the element that holds an article's text on a source's pages, and the words that begin the classes of what inside it is none: advertisements, pull quotes, authors' notes, calls to subscribe.
fn layout(source: Source) -> (&'static str, &'static [&'static str]) {
    match source {
        Source::Quanta => ("post__content", &["related-list"]),
        Source::Nautilus => ("PostContent_content", &["AscendiumAdUnit"]),
        Source::Noema => ("entry-content", &["bio-block", "eos-subscribe"]),
        Source::Aeon => ("has-dropcap", &["pullquote"]),
        Source::NPlusOne => ("post-wrapper", &[]),
    }
}

/// What a page gives of its article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extract {
    /// The article's text as Markdown.
    pub markdown: String,
    pub words: usize,
    /// The address of the lead image.
    pub image: Option<String>,
}

/// An open element: its name, and whether it is the body's element or one of those that are dropped.
struct Element<'a> {
    name: &'a str,
    is_body: bool,
    is_dropped: bool,
}

/// The article of a source's page; none where the page holds no text of one, as a page that asks for a login does.
pub fn extract(source: Source, page: &str) -> Option<Extract> {
    let (body, dropped_classes) = layout(source);
    let mut writer = Writer::default();
    let mut image = None;
    let mut open: Vec<Element> = Vec::new();
    for token in html::tokens(page) {
        let in_body = open.iter().any(|element| element.is_body);
        let is_dropping = open.iter().any(|element| element.is_dropped);
        match token {
            Token::Open { name, attributes } => {
                let is = |names: &[&str]| names.iter().any(|known| name.eq_ignore_ascii_case(known));
                if name.eq_ignore_ascii_case("meta")
                    && html::attribute(attributes, "property").as_deref() == Some(IMAGE)
                {
                    image = image.or(html::attribute(attributes, "content"));
                }
                if in_body && !is_dropping {
                    writer.open(name);
                }
                if is(&VOID) || is(&VOID_HEAD) {
                    continue;
                }
                let class = html::attribute(attributes, "class").unwrap_or_default();
                let has_class = |begins: &[&str]| {
                    class.split_whitespace().any(|word| begins.iter().any(|begin| word.starts_with(begin)))
                };
                let is_body = !in_body && has_class(&[body]);
                let is_dropped = in_body && (is(&DROPPED) || has_class(dropped_classes));
                open.push(Element { name, is_body, is_dropped });
            }
            Token::Close(name) => {
                let Some(at) = open.iter().rposition(|element| element.name.eq_ignore_ascii_case(name)) else {
                    continue;
                };
                for element in open.drain(at..).rev() {
                    if in_body && !is_dropping {
                        writer.close(element.name);
                    }
                }
            }
            Token::Text(text) if in_body && !is_dropping => writer.text(&html::decode(text)),
            Token::Raw(text) if in_body && !is_dropping => writer.text(text),
            Token::Text(_) | Token::Raw(_) => {}
        }
    }
    let markdown = writer.finish();
    let words = text::words(&markdown);
    (words > 0).then_some(Extract { markdown, words, image })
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
    /// The marks that are open in the block's text: emphasis, strong.
    marked: (bool, bool),
    is_space_due: bool,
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
        } else if is("em") || is("i") {
            self.emphasis += 1;
        } else if is("strong") || is("b") {
            self.strong += 1;
        } else if is("br") {
            self.is_space_due = true;
        }
    }

    fn close(&mut self, name: &str) {
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        if is("blockquote") {
            self.end();
            self.quotes = self.quotes.saturating_sub(1);
        } else if is("p") || is("li") || HEADINGS.iter().any(|heading| is(heading)) {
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
    fn mark(&mut self, wanted: (bool, bool)) {
        let Some((_, text)) = &mut self.block else { return };
        let (open, was) = (wanted, self.marked);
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
        self.marked = wanted;
    }

    fn text(&mut self, text: &str) {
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
        self.mark((self.emphasis > 0, self.strong > 0));
        let Some((_, written)) = &mut self.block else { return };
        for (place, word) in words.enumerate() {
            if place > 0 {
                written.push(' ');
            }
            for character in word.chars() {
                if ESCAPED.contains(&character) {
                    written.push('\\');
                }
                written.push(character);
            }
        }
        self.is_space_due = text.ends_with(char::is_whitespace);
    }

    /// Ends the block that is being written and takes it into the article where it holds anything.
    fn end(&mut self) {
        self.is_space_due = false;
        self.mark((false, false));
        let Some((kind, text)) = self.block.take() else { return };
        self.is_space_due = false;
        if text.is_empty() {
            return;
        }
        let (prefix, is_escaped) = match kind {
            Kind::Paragraph => ("", ["## ", "> ", "- "].iter().any(|mark| text.starts_with(mark))),
            Kind::Heading => ("## ", false),
            Kind::Quote => ("> ", false),
            Kind::Item => ("- ", false),
        };
        let between = match (self.last, kind) {
            (None, _) => "",
            (Some(Kind::Item), Kind::Item) => "\n",
            _ => "\n\n",
        };
        self.markdown.push_str(between);
        self.markdown.push_str(prefix);
        self.markdown.push_str(if is_escaped { "\\" } else { "" });
        self.markdown.push_str(&text);
        self.last = Some(kind);
    }

    fn finish(mut self) -> String {
        self.end();
        if !self.markdown.is_empty() {
            self.markdown.push('\n');
        }
        self.markdown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::markdown;

    const HEAD: &str = "<html><head><meta property=\"og:image\" content=\"https://example.org/lead.jpg?w=1&amp;h=2\"><meta property=\"og:image\" content=\"https://example.org/second.jpg\"></head><body><nav><p>Menu words.</p></nav>";

    fn article(source: Source, body: &str) -> Extract {
        extract(source, &[HEAD, body, "<footer><p>Footer words.</p></footer></body></html>"].concat())
            .expect("an article")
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
        assert_eq!(
            extract(Source::Aeon, "<html><body><p>Please verify that you are a person.</p></body></html>"),
            None,
            "a page that asks for something holds no article"
        );
    }

    #[test]
    fn text_survives_as_markdown() {
        let body = "<div class=\"post-wrapper\"><p>2 * 3 is <b>six <i>or so</i></b>,<br>they say.</p><p>- not a list</p><p> </p></div>";
        let extract = article(Source::NPlusOne, body);
        assert_eq!(
            extract.markdown, "2 \\* 3 is **six *or so***, they say.\n\n\\- not a list\n",
            "marks are escaped, an empty paragraph is none"
        );
        let blocks = markdown::parse(&extract.markdown);
        assert_eq!(blocks[0].text, "2 * 3 is six or so, they say.", "and read back as the page's text");
        assert_eq!((blocks[1].kind, blocks[1].text.as_str()), (Kind::Paragraph, "- not a list"));
    }
}
