use alloc::string::String;
use alloc::vec::Vec;

const COMMENT: (&str, &str) = ("<!--", "-->");
const CDATA: (&str, &str) = ("<![CDATA[", "]]>");
/// The elements whose content is no markup.
const RAW: [&str; 2] = ["script", "style"];
/// The elements that stand within a line of text.
const INLINE: [&str; 14] =
    ["a", "abbr", "b", "cite", "code", "em", "i", "mark", "small", "span", "strong", "sub", "sup", "u"];
/// The names of the character references the sources' pages use besides the numbered ones.
const ENTITIES: [(&str, char); 24] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
    ("nbsp", ' '),
    ("mdash", '\u{2014}'),
    ("ndash", '\u{2013}'),
    ("hellip", '\u{2026}'),
    ("lsquo", '\u{2018}'),
    ("rsquo", '\u{2019}'),
    ("ldquo", '\u{201C}'),
    ("rdquo", '\u{201D}'),
    ("copy", '\u{A9}'),
    ("eacute", '\u{E9}'),
    ("egrave", '\u{E8}'),
    ("agrave", '\u{E0}'),
    ("ccedil", '\u{E7}'),
    ("ouml", '\u{F6}'),
    ("uuml", '\u{FC}'),
    ("auml", '\u{E4}'),
    ("szlig", '\u{DF}'),
    ("iuml", '\u{EF}'),
    ("ntilde", '\u{F1}'),
];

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
}

/// The tags and texts of a page of HTML or XML, comments and declarations left out.
pub fn tokens(page: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut rest = page;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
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
            if let Some(name) = tag.strip_prefix('/') {
                tokens.push(Token::Close(name.trim()));
            } else if !tag.starts_with(['!', '?']) {
                let tag = tag.strip_suffix('/').unwrap_or(tag);
                let (name, attributes) =
                    tag.split_once(|character: char| character.is_whitespace()).unwrap_or((tag, ""));
                tokens.push(Token::Open { name, attributes });
                if RAW.iter().any(|raw| name.eq_ignore_ascii_case(raw)) {
                    let lower = rest.to_ascii_lowercase();
                    let end = lower.find(&["</", &name.to_ascii_lowercase()].concat()).unwrap_or(rest.len());
                    rest = &rest[end..];
                }
            }
        }
    }
    tokens
}

/// Where a tag that begins the text ends: at the first `>` outside its quoted values.
fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (at, character) in text.char_indices() {
        match (quote, character) {
            (None, '>') => return at,
            (None, '"' | '\'') => quote = Some(character),
            (Some(open), close) if open == close => quote = None,
            _ => {}
        }
    }
    text.len()
}

/// The value of an attribute among a tag's attributes, its character references resolved.
pub fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    loop {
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
        if found.eq_ignore_ascii_case(name) {
            return Some(decode(value));
        }
        rest = next;
    }
}

/// Text with its character references resolved; one that is not known stays as written.
pub fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|end| *end <= 10);
        let character = end.and_then(|end| {
            let name = &rest[1..end];
            match name.strip_prefix('#') {
                Some(number) => {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    code.and_then(char::from_u32)
                }
                None => ENTITIES.iter().find(|(known, _)| *known == name).map(|(_, character)| *character),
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

/// Whether an element stands within a line of text rather than as a block of its own.
pub fn is_inline(name: &str) -> bool {
    INLINE.iter().any(|inline| name.eq_ignore_ascii_case(inline))
}

/// The words of a fragment of markup: its text without its tags, each run of white space one space.
pub fn text(fragment: &str) -> String {
    let mut joined = String::new();
    for token in tokens(fragment) {
        match token {
            Token::Text(text) => joined.push_str(&decode(text)),
            Token::Raw(text) => joined.push_str(text),
            Token::Open { name, .. } | Token::Close(name) if is_inline(name) => {}
            Token::Open { .. } | Token::Close(_) => joined.push(' '),
        }
    }
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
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
            Token::Close("script"),
            Token::Raw("<raw>"),
        ];
        assert_eq!(tokens(page), expected, "no declaration, no comment, no script's code; a quoted > ends no tag");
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
    }

    #[test]
    fn character_references() {
        assert_eq!(
            decode("Tom &amp; Zo&euml;&#8217;s caf&eacute; &#x2014; &lt;here&gt;"),
            "Tom & Zo&euml;\u{2019}s caf\u{E9} \u{2014} <here>"
        );
        assert_eq!(decode("AT&T & co"), "AT&T & co", "an ampersand that begins no reference stays");
        assert_eq!(text("<p>One  <em>two</em>\n three&nbsp;four</p>"), "One two three four", "the words of a fragment");
    }
}
