use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// How deep values may lie in one another: the limit of serde_json, which keeps a hostile text from the stack's end.
const DEEPEST: usize = 128;

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    /// The members in the order they are written.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// An object of these members.
    pub fn object<const N: usize>(members: [(&str, Value); N]) -> Self {
        Self::Object(members.into_iter().map(|(name, value)| (name.into(), value)).collect())
    }

    pub fn text(text: &str) -> Self {
        Self::Text(text.into())
    }

    /// An object's member of a name.
    pub fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(members) => members.iter().find(|(member, _)| member == name).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }

    pub fn as_number(&self) -> Option<f64> {
        if let Self::Number(number) = self { Some(*number) } else { None }
    }

    /// A list's values; any other value has none.
    pub fn items(&self) -> &[Self] {
        if let Self::List(items) = self { items } else { &[] }
    }

    /// The value as JSON text.
    pub fn write(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool(flag) => format!("{flag}"),
            Self::Number(number) => format!("{number}"),
            Self::Text(text) => quoted(text),
            Self::List(items) => format!("[{}]", items.iter().map(Self::write).collect::<Vec<_>>().join(",")),
            Self::Object(members) => {
                let member = |(name, value): &(String, Self)| format!("{}:{}", quoted(name), value.write());
                format!("{{{}}}", members.iter().map(member).collect::<Vec<_>>().join(","))
            }
        }
    }
}

/// A text between quotes, with what JSON does not take as it is written as an escape.
fn quoted(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            control if (control as u32) < 0x20 => quoted.push_str(&format!("\\u{:04x}", control as u32)),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// The value a text is; none where it is not one JSON value and nothing else.
pub fn parse(text: &str) -> Option<Value> {
    let mut reader = Reader { rest: text };
    let value = reader.value(0)?;
    reader.rest.trim_start().is_empty().then_some(value)
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    /// Takes a word off the text's front where it stands there.
    fn take(&mut self, word: &str) -> Option<()> {
        self.rest = self.rest.strip_prefix(word)?;
        Some(())
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        self.rest = self.rest.trim_start();
        match self.rest.chars().next()? {
            _ if depth > DEEPEST => None,
            'n' => self.take("null").map(|()| Value::Null),
            't' => self.take("true").map(|()| Value::Bool(true)),
            'f' => self.take("false").map(|()| Value::Bool(false)),
            '"' => self.string().map(Value::Text),
            '[' => {
                self.take("[")?;
                let mut items = Vec::new();
                while self.close(']', !items.is_empty())? {
                    items.push(self.value(depth + 1)?);
                }
                Some(Value::List(items))
            }
            '{' => {
                self.take("{")?;
                let mut members = Vec::new();
                while self.close('}', !members.is_empty())? {
                    self.rest = self.rest.trim_start();
                    let name = self.string()?;
                    self.rest = self.rest.trim_start();
                    self.take(":")?;
                    members.push((name, self.value(depth + 1)?));
                }
                Some(Value::Object(members))
            }
            _ => {
                let is_of_number = |character: char| character.is_ascii_digit() || "+-.eE".contains(character);
                let end = self.rest.find(|character| !is_of_number(character)).unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                number.parse().ok().map(Value::Number)
            }
        }
    }

    /// Whether a list or an object goes on: takes its closing mark, or the comma that parts a further value from those before.
    fn close(&mut self, mark: char, has_values: bool) -> Option<bool> {
        self.rest = self.rest.trim_start();
        if let Some(rest) = self.rest.strip_prefix(mark) {
            self.rest = rest;
            return Some(false);
        }
        if has_values {
            self.take(",")?;
        }
        Some(true)
    }

    fn string(&mut self) -> Option<String> {
        self.take("\"")?;
        let mut text = String::new();
        loop {
            let end = self.rest.find(['"', '\\'])?;
            text.push_str(&self.rest[..end]);
            let is_escape = self.rest[end..].starts_with('\\');
            self.rest = &self.rest[end + 1..];
            if !is_escape {
                return Some(text);
            }
            let escape = self.rest.chars().next()?;
            self.rest = &self.rest[escape.len_utf8()..];
            text.push(match escape {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' => '\u{8}',
                'f' => '\u{C}',
                '"' | '\\' | '/' => escape,
                'u' => {
                    let unit = self.unit()?;
                    // A character beyond the first plane comes as two units, a high one and then a low one.
                    let code = match unit {
                        0xD800..0xDC00 => {
                            self.take("\\u")?;
                            let low = self.unit()?.checked_sub(0xDC00).filter(|low| *low < 0x400)?;
                            0x10000 + ((unit - 0xD800) << 10) + low
                        }
                        unit => unit,
                    };
                    char::from_u32(code)?
                }
                _ => return None,
            });
        }
    }

    /// Takes four hexadecimal digits off the text's front, as a number.
    fn unit(&mut self) -> Option<u32> {
        let (digits, rest) = self.rest.split_at_checked(4)?;
        self.rest = rest;
        digits.bytes().all(|digit| digit.is_ascii_hexdigit()).then(|| u32::from_str_radix(digits, 16).ok())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_every_kind() {
        let value = parse(" {\"a\": [1, -2.5e1, true, null], \"b\": {\"c\": \"d\"}, \"e\": []} ").expect("a value");
        let numbers: Vec<Option<f64>> =
            value.get("a").map_or(&[][..], Value::items).iter().map(Value::as_number).collect();
        assert_eq!(numbers, [Some(1.0), Some(-25.0), None, None], "a list's values in order");
        assert_eq!(
            value.get("b").and_then(|b| b.get("c")).and_then(Value::as_text),
            Some("d"),
            "an object in an object"
        );
        assert_eq!(
            (value.get("e").map(Value::items), value.get("f")),
            (Some(&[][..]), None),
            "an empty list, no member"
        );
        assert_eq!(parse("\"x\"").as_ref().and_then(Value::as_text), Some("x"), "a text alone is a value");
    }

    #[test]
    fn texts_with_escapes() {
        let text = parse(r#""a\"b\\c\/d\né😀\t""#);
        assert_eq!(text.as_ref().and_then(Value::as_text), Some("a\"b\\c/d\n\u{E9}\u{1F600}\t"));
        assert_eq!(parse(r#""\ud83d""#), None, "half of a pair is no character");
        assert_eq!(parse(r#""\q""#), None, "an escape that does not exist");
    }

    #[test]
    fn what_is_no_value_is_refused() {
        for text in ["", "{", "[1,]x", "[1 2]", "{\"a\" 1}", "nul", "1 2", "\"open", "{,}"] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(parse(&"[".repeat(200)), None, "lists in lists past the limit");
    }

    #[test]
    fn written_values_read_back() {
        let value = Value::object([
            ("model", Value::text("a \"quoted\"\nline\u{1}")),
            ("count", Value::Number(25000.0)),
            ("store", Value::Bool(false)),
            ("list", Value::List(Vec::from([Value::Null, Value::Number(0.5)]))),
        ]);
        let written = value.write();
        assert_eq!(
            written,
            "{\"model\":\"a \\\"quoted\\\"\\nline\\u0001\",\"count\":25000,\"store\":false,\"list\":[null,0.5]}"
        );
        assert_eq!(parse(&written), Some(value), "what is written is read as what it was");
    }
}
