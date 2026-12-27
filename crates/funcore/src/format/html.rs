use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::base::text;
use crate::format::TOKENS_MOST;

/// How deep elements are followed into one another: as deep as browsers nest them, which keeps a hostile page from the stack's end.
pub const DEEPEST: usize = 512;
const COMMENT: (&str, &str) = ("<!--", "-->");
const CDATA: (&str, &str) = ("<![CDATA[", "]]>");
/// The elements whose content is no markup.
const RAW: [&str; 2] = ["script", "style"];
/// The elements that, with all that stand in them, may end in their own tag (HTML, 13.2.6.5); one of HTML does not.
const FOREIGN: [&str; 2] = ["svg", "math"];
/// The elements that stand within a line of text.
const INLINE: [&str; 14] =
    ["a", "abbr", "b", "cite", "code", "em", "i", "mark", "small", "span", "strong", "sub", "sup", "u"];
/// The names of the characters from U+00A0 to U+00FF in their order (HTML 4.01, section 24.2.1).
#[rustfmt::skip]
const LATIN: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf", "laquo",
    "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro", "para", "middot",
    "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute", "Ecirc", "Euml",
    "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute", "Ocirc", "Otilde", "Ouml", "times",
    "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute", "THORN", "szlig",
    "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil", "egrave", "eacute", "ecirc", "euml",
    "igrave", "iacute", "icirc", "iuml", "eth", "ntilde", "ograve", "oacute", "ocirc", "otilde", "ouml", "divide",
    "oslash", "ugrave", "uacute", "ucirc", "uuml", "yacute", "thorn", "yuml",
];
const FIRST_LATIN: u32 = 0xA0;
/// The names of further characters that pages use.
const ENTITIES: [(&str, char); 21] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("mdash", '\u{2014}'),
    ("ndash", '\u{2013}'),
    ("hellip", '\u{2026}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("sbquo", '\u{201A}'),
    ("ldquo", '\u{201C}'),
    ("rdquo", '\u{201D}'),
    ("bdquo", '\u{201E}'),
    ("bull", '\u{2022}'),
    ("dagger", '\u{2020}'),
    ("prime", '\u{2032}'),
    ("trade", '\u{2122}'),
    ("euro", '\u{20AC}'),
    ("oelig", '\u{153}'),
    ("scaron", '\u{161}'),
];

/// The character a reference's name stands for; a space that breaks no line is a space.
fn named(name: &str) -> Option<char> {
    let latin = || {
        let at = LATIN.iter().position(|known| *known == name)?;
        char::from_u32(FIRST_LATIN + at as u32).map(|character| if at == 0 { ' ' } else { character })
    };
    ENTITIES.iter().find(|(known, _)| *known == name).map(|(_, character)| *character).or_else(latin)
}

/// A piece of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    /// A tag that opens an element: its name as written, and its attributes as written.
    Open {
        name: &'a str,
        attributes: &'a str,
    },
    Close(&'a str),
    /// Text with its character references still in it.
    Text(&'a str),
    /// Text that is meant letter for letter.
    Raw(&'a str),
    /// What a script or a style holds.
    Code(&'a str),
}

/// The tags and texts of a page of HTML or XML, comments and declarations left out; a `<` that begins neither is text, and an element of a drawing or a formula that ends in its own tag has a closing one. A page of more than `TOKENS_MOST` has none.
pub fn tokens(page: &str) -> Vec<Token<'_>> {
    let begins = |next: char| next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?');
    let mut tokens = Vec::new();
    // How many drawings and formulas are open.
    let mut foreign = 0;
    let mut rest = page;
    while !rest.is_empty() && tokens.len() <= TOKENS_MOST {
        let Some((at, _)) = rest.match_indices('<').find(|(at, _)| rest[at + 1..].starts_with(begins)) else {
            tokens.push(Token::Text(rest));
            break;
        };
        if at > 0 {
            tokens.push(Token::Text(&rest[..at]));
        }
        rest = &rest[at..];
        if let Some(text) = rest.strip_prefix(CDATA.0) {
            let end = text.find(CDATA.1).unwrap_or(text.len());
            tokens.push(Token::Raw(&text[..end]));
            rest = text.get(end + CDATA.1.len()..).unwrap_or("");
        } else if let Some(text) = rest.strip_prefix(COMMENT.0) {
            rest = text.find(COMMENT.1).and_then(|end| text.get(end + COMMENT.1.len()..)).unwrap_or("");
        } else {
            let end = tag_end(rest);
            let tag = &rest[1..end];
            rest = rest.get(end + 1..).unwrap_or("");
            if let Some(name) = tag.strip_prefix('/').map(str::trim) {
                foreign -= usize::from(foreign > 0 && is_among(name, &FOREIGN));
                tokens.push(Token::Close(name));
            } else if !tag.starts_with(['!', '?']) {
                let whole = tag.strip_suffix('/');
                let tag = whole.unwrap_or(tag);
                let (name, attributes) =
                    tag.split_once(|character: char| character.is_whitespace()).unwrap_or((tag, ""));
                tokens.push(Token::Open { name, attributes });
                let is_foreign = is_among(name, &FOREIGN);
                if whole.is_some() && (is_foreign || foreign > 0) {
                    tokens.push(Token::Close(name));
                    continue;
                }
                foreign += usize::from(is_foreign);
                if is_among(name, &RAW) {
                    let is_end = |at: &usize| {
                        rest[at + 2..].get(..name.len()).is_some_and(|word| word.eq_ignore_ascii_case(name))
                    };
                    let end = rest.match_indices("</").map(|(at, _)| at).find(is_end).unwrap_or(rest.len());
                    tokens.push(Token::Code(&rest[..end]));
                    rest = &rest[end..];
                }
            }
        }
    }
    if tokens.len() > TOKENS_MOST { Vec::new() } else { tokens }
}

/// Where a tag that begins the text ends: at the first `>` outside its values, which a quote after a `=` begins.
pub fn tag_end(text: &str) -> usize {
    let (mut quote, mut before) = (None, '<');
    for (at, character) in text.char_indices() {
        match (quote, character) {
            (None, '>') => return at,
            (None, '"' | '\'') if before == '=' => quote = Some(character),
            (Some(open), close) if open == close => quote = None,
            _ => {}
        }
        before = if character.is_whitespace() { before } else { character };
    }
    text.len()
}

/// The elements that are open while tags are read, each with what is kept of it.
#[derive(Default)]
pub struct Open<'a, T> {
    elements: Vec<(&'a str, T)>,
    /// How many of each name are open, so that a closing tag that ends none asks for no look at them all.
    names: BTreeMap<Cow<'a, str>, usize>,
}

/// A name as it counts, whatever its case.
fn small(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) { name.to_ascii_lowercase().into() } else { name.into() }
}

impl<'a, T> Open<'a, T> {
    /// How deep what follows lies.
    pub fn depth(&self) -> usize {
        self.elements.len()
    }

    pub fn last(&self) -> Option<&T> {
        self.elements.last().map(|(_, kept)| kept)
    }

    /// Whether an element of this name is open.
    pub fn holds(&self, name: &str) -> bool {
        self.names.get(&*small(name)).is_some_and(|count| *count > 0)
    }

    pub fn open(&mut self, name: &'a str, kept: T) {
        *self.names.entry(small(name)).or_default() += 1;
        self.elements.push((name, kept));
    }

    /// Closes the innermost element of a name and those that are open in it, and returns them, the innermost first.
    pub fn close(&mut self, name: &str) -> Vec<(&'a str, T)> {
        if !self.holds(name) {
            return Vec::new();
        }
        let at = self.elements.iter().rposition(|(open, _)| open.eq_ignore_ascii_case(name));
        let closed: Vec<_> = self.elements.drain(at.unwrap_or(0)..).rev().collect();
        for (name, _) in &closed {
            self.names.entry(small(name)).and_modify(|count| *count -= 1);
        }
        closed
    }
}

/// The value of an attribute among a tag's attributes, as written.
pub fn written<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    pairs(attributes).find(|(found, _)| found.eq_ignore_ascii_case(name)).map(|(_, value)| value)
}

/// The value of an attribute among a tag's attributes, its character references resolved.
pub fn attribute(attributes: &str, name: &str) -> Option<String> {
    written(attributes, name).map(decode)
}

/// Whether one of the classes among a tag's attributes is such a one.
pub fn has_class(attributes: &str, is_it: impl Fn(&str) -> bool) -> bool {
    let class = written(attributes, "class").unwrap_or_default();
    let class = if class.contains('&') { Cow::Owned(decode(class)) } else { Cow::Borrowed(class) };
    class.split_whitespace().any(is_it)
}

/// The names of a tag's attributes with their values as written.
pub fn pairs(attributes: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = attributes;
    core::iter::from_fn(move || {
        rest = rest.trim_start();
        let end = rest.find(|character: char| character == '=' || character.is_whitespace()).unwrap_or(rest.len());
        let (found, after) = rest.split_at(end);
        if found.is_empty() {
            return None;
        }
        let after = after.trim_start();
        let (value, next) = match after.strip_prefix('=').map(str::trim_start) {
            Some(value) => match value.chars().next().filter(|quote| matches!(quote, '"' | '\'')) {
                Some(quote) => {
                    let close = value[1..].find(quote).map_or(value.len(), |close| close + 1);
                    (&value[1..close], value.get(close + 1..).unwrap_or(""))
                }
                None => value.split_at(value.find(char::is_whitespace).unwrap_or(value.len())),
            },
            None => ("", after),
        };
        rest = next;
        Some((found, value))
    })
}

/// The declarations of an element's own style: each property with its value.
pub fn declarations(style: &str) -> impl Iterator<Item = (&str, &str)> {
    style.split(';').filter_map(|rule| rule.split_once(':')).map(|(property, value)| (property.trim(), value.trim()))
}

/// Text with its character references resolved; one that is not known stays as written.
pub fn decode(text: &str) -> String {
    /// The bytes of the longest reference that is looked for.
    const LONGEST: usize = 11;
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.bytes().take(LONGEST).position(|byte| byte == b';');
        let character = end.and_then(|end| {
            let name = &rest[1..end];
            match name.strip_prefix('#') {
                Some(number) => {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    // The number of a byte means what that is in Windows-1252 (HTML, 13.2.5.84).
                    code.and_then(|code| u8::try_from(code).map(text::windows).ok().or_else(|| char::from_u32(code)))
                }
                None => named(name),
            }
        });
        match (character, end) {
            (Some(character), Some(end)) => {
                decoded.push(character);
                rest = &rest[end + 1..];
            }
            _ => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

/// Whether an element's name is one of these, whatever its case.
pub fn is_among(name: &str, names: &[&str]) -> bool {
    names.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether an element stands within a line of text rather than as a block of its own.
pub fn is_inline(name: &str) -> bool {
    is_among(name, &INLINE)
}

/// The words of a fragment of markup: its text without its tags, each run of white space one space.
pub fn text(fragment: &str) -> String {
    let mut joined = String::new();
    for token in tokens(fragment) {
        match token {
            Token::Text(text) => joined.push_str(&decode(text)),
            Token::Raw(text) => joined.push_str(text),
            Token::Code(_) => {}
            Token::Open { name, .. } | Token::Close(name) if is_inline(name) => {}
            Token::Open { .. } | Token::Close(_) => joined.push(' '),
        }
    }
    text::line(&joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_texts_and_what_is_left_out() {
        let page = "<!DOCTYPE html><p class=\"a > b\">One<!-- no --> &amp; two<br/></p><script>if (a < b) {}</script><![CDATA[<raw>]]>";
        let expected = [
            Token::Open { name: "p", attributes: "class=\"a > b\"" },
            Token::Text("One"),
            Token::Text(" &amp; two"),
            Token::Open { name: "br", attributes: "" },
            Token::Close("p"),
            Token::Open { name: "script", attributes: "" },
            Token::Code("if (a < b) {}"),
            Token::Close("script"),
            Token::Raw("<raw>"),
        ];
        assert_eq!(
            tokens(page),
            expected,
            "no declaration, no comment, a script's code as no markup; a quoted > ends no tag"
        );
        assert_eq!(text(page), "One & two <raw>", "and as no words");
        assert_eq!(text("<p>a < b's c. I <3 it.</p><p>Next <</p>"), "a < b's c. I <3 it. Next <", "a sign is no tag");
        assert_eq!(
            text("<img alt=\"a\"\" it's>One<a href = '>'>two</a>"),
            "Onetwo",
            "nor does a stray quote begin a value"
        );
    }

    #[test]
    fn elements_of_drawings_and_formulas_may_end_in_their_own_tag() {
        let short = "<svg/><SVG><g/><path d=\"M0 0\"/></svg><math><mspace width=\"1em\"/><mi>x</mi></math><p/><b>";
        let long = "<svg></svg><SVG><g></g><path d=\"M0 0\"></path></svg><math><mspace width=\"1em\"></mspace><mi>x</mi></math><p><b>";
        assert_eq!(tokens(short), tokens(long), "one of the page itself does not");
        assert_eq!(tokens("<svg><style/>1").last(), Some(&Token::Text("1")), "and a style that does holds nothing");
    }

    #[test]
    fn page_of_too_many_tokens_has_none() {
        let page = "<b>".repeat(TOKENS_MOST + 1);
        assert_eq!((tokens(&page[3..]).len(), tokens(&page).len()), (TOKENS_MOST, 0));
    }

    #[test]
    fn elements_close_with_what_is_open_in_them() {
        let mut open = Open::default();
        ["div", "P", "b", "b"].into_iter().zip(1..).for_each(|(name, place)| open.open(name, place));
        assert_eq!((open.close("i"), open.depth()), (Vec::new(), 4), "a closing tag that ends none");
        assert_eq!(open.close("p"), [("b", 4), ("b", 3), ("P", 2)], "whatever the case, the innermost first");
        assert_eq!((open.holds("b"), open.holds("DIV"), open.last()), (false, true, Some(&1)));
    }

    #[test]
    fn attributes_of_a_tag() {
        let attributes = "property=\"og:image\" content='https://example.org/a.jpg?w=1&amp;h=2' hidden data-n=5";
        assert_eq!(
            attribute(attributes, "content").as_deref(),
            Some("https://example.org/a.jpg?w=1&h=2"),
            "a quoted value, resolved"
        );
        assert_eq!(attribute(attributes, "PROPERTY").as_deref(), Some("og:image"), "whatever the name's case");
        assert_eq!(attribute(attributes, "hidden").as_deref(), Some(""), "an attribute without a value");
        assert_eq!(attribute(attributes, "data-n").as_deref(), Some("5"), "a value without quotes");
        assert_eq!(attribute(attributes, "class"), None, "an attribute that is not there");
        let is_wide = |attributes: &str| has_class(attributes, |class| class == "a&b");
        assert_eq!([is_wide("CLASS=\"c a&amp;b\""), is_wide("class=\"a&b-c\""), is_wide("")], [true, false, false]);
        let style: Vec<_> = declarations(" font-size: 7pt ;fill:url(a:b);none;").collect();
        assert_eq!(style, [("font-size", "7pt"), ("fill", "url(a:b)")], "an element's own style");
    }

    #[test]
    fn character_references() {
        assert_eq!(
            decode("Tom &amp; Zo&euml;&#8217;s caf&eacute; &#x2014; &lt;here&gt; &unheard;"),
            "Tom & Zo\u{EB}\u{2019}s caf\u{E9} \u{2014} <here> &unheard;"
        );
        assert_eq!(decode("&iexcl;&yuml;&nbsp;&bdquo;"), "\u{A1}\u{FF} \u{201E}", "the first names and the last");
        assert_eq!(decode("It&#146;s &#x93;so&#148; &#160;&#255;"), "It\u{2019}s \u{201C}so\u{201D} \u{A0}\u{FF}");
        assert_eq!(decode("AT&T & co"), "AT&T & co", "an ampersand that begins no reference stays");
        assert_eq!(text("<p>One  <em>two</em>\n three&nbsp;four</p>"), "One two three four", "the words of a fragment");
    }
}
