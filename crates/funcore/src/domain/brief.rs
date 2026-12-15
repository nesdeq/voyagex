use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::domain::library;
use crate::domain::settings::{Language, Settings};
use crate::format::json::{self, Value};
use crate::format::markdown;

/// The path in the home of the OpenAI API key.
pub const KEY: &str = "secrets/openai";
/// Where a brief is asked for, and the kind of what is sent there.
pub const ENDPOINT: &str = "https://api.openai.com/v1/responses";
pub const JSON: &str = "application/json";
/// The tokens a request may spend on thinking and its answer: what OpenAI's reasoning guide advises to reserve.
const MOST_TOKENS: f64 = 25_000.0;
const OK: u16 = 200;
const SCHEMA: &str = "brief";
const INSTRUCTIONS: &str = "You write a brief of the article the user sends, for a reader who may never read the article itself. Write as an analyst: plain declarative sentences, no praise, no filler, and nothing the article does not say. thesis: the article's claim in one sentence. points: its argument in four to six points, one sentence each. evidence: the facts, numbers and studies the argument rests on. contested: what in it is disputed, weak or left out. matters: why it matters, in two sentences. quotes: two or three passages copied from the article word for word, in the article's own language. Write everything but the quotes in ";

/// How a part of a brief is set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Set {
    Text,
    /// A list of at least and at most this many items; without bounds where both are 0.
    Items(usize, usize),
    Quotes(usize, usize),
}

/// The parts of a brief in the order they are shown: the answer's field, its heading in English and in German, and how it is set.
const PARTS: [(&str, [&str; 2], Set); 6] = [
    ("thesis", ["Thesis", "These"], Set::Text),
    ("points", ["Points", "Punkte"], Set::Items(4, 6)),
    ("evidence", ["Evidence", "Belege"], Set::Items(0, 0)),
    ("contested", ["Contested", "Umstritten"], Set::Items(0, 0)),
    ("matters", ["Why it matters", "Warum es z\u{E4}hlt"], Set::Text),
    ("quotes", ["Quotes", "Zitate"], Set::Quotes(2, 3)),
];

/// The schema the answer is held to: every part a member, texts as strings, lists as arrays of strings.
fn schema() -> Value {
    let text = || Value::object([("type", Value::text("string"))]);
    let part = |set: Set| match set {
        Set::Text => text(),
        Set::Items(least, most) | Set::Quotes(least, most) => {
            let mut members = Vec::from([("type".to_string(), Value::text("array")), ("items".into(), text())]);
            if most > 0 {
                members.push(("minItems".into(), Value::Number(least as f64)));
                members.push(("maxItems".into(), Value::Number(most as f64)));
            }
            Value::Object(members)
        }
    };
    Value::object([
        ("type", Value::text("object")),
        ("properties", Value::Object(PARTS.iter().map(|(field, _, set)| (field.to_string(), part(*set))).collect())),
        ("required", Value::List(PARTS.iter().map(|(field, _, _)| Value::text(field)).collect())),
        ("additionalProperties", Value::Bool(false)),
    ])
}

/// The headers and the body of the request for a brief of an article's file, with the owner's key.
pub fn request(key: &str, settings: &Settings, article: &str) -> (Vec<(String, String)>, Vec<u8>) {
    let (fields, text) = library::split(article).unwrap_or_default();
    let field = |name: &str| fields.iter().find(|(key, _)| *key == name).map_or("", |(_, value)| value);
    let input = format!(
        "Title: {}\nAuthor: {}\nSource: {}\nPublished: {}\n\n{text}",
        field("title"),
        field("author"),
        field("source"),
        field("published")
    );
    let format = Value::object([
        ("type", Value::text("json_schema")),
        ("name", Value::text(SCHEMA)),
        ("strict", Value::Bool(true)),
        ("schema", schema()),
    ]);
    let body = Value::object([
        ("model", Value::text(&settings.model)),
        ("instructions", Value::text(&[INSTRUCTIONS, settings.language.name(), "."].concat())),
        ("input", Value::text(&input)),
        ("reasoning", Value::object([("effort", Value::text(settings.effort))])),
        ("text", Value::object([("format", format)])),
        ("max_output_tokens", Value::Number(MOST_TOKENS)),
        ("store", Value::Bool(false)),
    ]);
    let headers = Vec::from([("Authorization".to_string(), format!("Bearer {}", key.trim()))]);
    (headers, body.write().into_bytes())
}

/// The brief as Markdown from what the API answered a request for one of an article's file, or why there is none.
pub fn brief(status: u16, answer: &str, settings: &Settings, article: &str) -> Result<String, String> {
    let answer = json::parse(answer);
    let told = |path: &[&str]| {
        let found = path.iter().try_fold(answer.as_ref()?, |value, name| value.get(name));
        found.and_then(Value::as_text).map(String::from)
    };
    if status != OK {
        return Err(match told(&["error", "message"]) {
            Some(message) => format!("OpenAI answered {status}: {message}"),
            None => format!("OpenAI answered {status}."),
        });
    }
    let answer = answer.as_ref().ok_or("OpenAI's answer is not read.")?;
    if let Some(reason) = told(&["incomplete_details", "reason"]) {
        return Err(format!("The answer was cut short: {reason}."));
    }
    let parts = answer.get("output").map_or(&[][..], Value::items).iter().flat_map(|item| {
        item.get("content").map_or(&[][..], Value::items).iter().map(|part| {
            (
                part.get("type").and_then(Value::as_text),
                part.get("text").or(part.get("refusal")).and_then(Value::as_text),
            )
        })
    });
    let mut written = None;
    for part in parts {
        match part {
            (Some("output_text"), Some(text)) => written = Some(text),
            (Some("refusal"), Some(refusal)) => return Err(format!("The model refused: {refusal}")),
            _ => {}
        }
    }
    let parts = written.and_then(json::parse).ok_or("OpenAI's answer holds no brief.")?;
    let (_, text) = library::split(article).unwrap_or_default();
    let article: Vec<String> = markdown::parse(text).into_iter().map(|block| block.text).collect();
    let headings = usize::from(settings.language == Language::German);
    let mut markdown = String::new();
    for (field, heading, set) in PARTS {
        let part = parts.get(field);
        let items = part.map_or(&[][..], Value::items).iter().filter_map(Value::as_text);
        let body = match set {
            Set::Text => part.and_then(Value::as_text).unwrap_or_default().trim().to_string(),
            Set::Items(..) => items.map(|item| format!("- {}\n", item.trim())).collect(),
            // A passage the article does not hold letter for letter is no quote of it.
            Set::Quotes(..) => items
                .map(str::trim)
                .filter(|quote| !quote.is_empty() && article.iter().any(|block| block.contains(quote)))
                .map(|quote| format!("> {quote}\n\n"))
                .collect(),
        };
        if !body.trim().is_empty() {
            markdown += &format!("## {}\n\n{}\n\n", heading[headings], body.trim_end());
        }
    }
    if markdown.is_empty() {
        return Err("OpenAI's answer holds no brief.".into());
    }
    let tokens = |path: &[&str]| path.iter().try_fold(answer, |value, name| value.get(name)).and_then(Value::as_number);
    let (taken, given) = (tokens(&["usage", "input_tokens"]), tokens(&["usage", "output_tokens"]));
    let thought = tokens(&["usage", "output_tokens_details", "reasoning_tokens"]);
    let count = |tokens: Option<f64>| tokens.unwrap_or(0.0) as u64;
    Ok(format!(
        "{markdown}*{}, {}: {} tokens in, {} out, {} of them thinking*\n",
        settings.model,
        settings.effort,
        count(taken),
        count(given),
        count(thought)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARTICLE: &str = "---\ntitle: The Long Way Round\nsource: aeon\nauthor: A. Writer\npublished: 2026-12-14\n---\n\nRivers are *slow* arguments.\n\nThey win by patience, one grain at a time.\n";

    fn answer(parts: &Value) -> String {
        let text = Value::object([("type", Value::text("output_text")), ("text", Value::text(&parts.write()))]);
        let message = Value::object([("type", Value::text("message")), ("content", Value::List(Vec::from([text])))]);
        let thinking = Value::object([("type", Value::text("reasoning")), ("summary", Value::List(Vec::new()))]);
        let details = Value::object([("reasoning_tokens", Value::Number(1800.0))]);
        let usage = Value::object([
            ("input_tokens", Value::Number(5120.0)),
            ("output_tokens", Value::Number(2210.0)),
            ("output_tokens_details", details),
        ]);
        Value::object([
            ("status", Value::text("completed")),
            ("output", Value::List(Vec::from([thinking, message]))),
            ("usage", usage),
        ])
        .write()
    }

    fn list(items: &[&str]) -> Value {
        Value::List(items.iter().map(|item| Value::text(item)).collect())
    }

    #[test]
    fn request_for_a_brief() {
        let (headers, body) = request(" sk-test\n", &Settings::default(), ARTICLE);
        assert_eq!(headers, [("Authorization".to_string(), "Bearer sk-test".to_string())], "the key, trimmed");
        let body = json::parse(&String::from_utf8(body).expect("text")).expect("a JSON body");
        let text = |name: &str| body.get(name).and_then(Value::as_text);
        assert_eq!(text("model"), Some("gpt-6.1-terra"));
        assert!(text("instructions").is_some_and(|text| text.ends_with("in English.")), "the language of the setting");
        assert_eq!(
            text("input"),
            Some(
                "Title: The Long Way Round\nAuthor: A. Writer\nSource: aeon\nPublished: 2026-12-14\n\nRivers are *slow* arguments.\n\nThey win by patience, one grain at a time.\n"
            ),
            "what the article is, then its text"
        );
        assert_eq!(
            body.get("reasoning").and_then(|reasoning| reasoning.get("effort")).and_then(Value::as_text),
            Some("high")
        );
        assert_eq!(body.get("max_output_tokens").and_then(Value::as_number), Some(25_000.0));
        assert_eq!(body.get("store"), Some(&Value::Bool(false)), "nothing is kept at OpenAI");
        let format = body.get("text").and_then(|text| text.get("format")).expect("the answer's form");
        assert_eq!(
            (format.get("type"), format.get("strict")),
            (Some(&Value::text("json_schema")), Some(&Value::Bool(true)))
        );
        let schema = format.get("schema").expect("a schema");
        assert_eq!(schema.get("required").map(|required| required.items().len()), Some(6), "every part is required");
        assert_eq!(schema.get("additionalProperties"), Some(&Value::Bool(false)), "and nothing else is taken");
        let points = schema.get("properties").and_then(|properties| properties.get("points")).expect("the points");
        assert_eq!(
            (points.get("minItems"), points.get("maxItems")),
            (Some(&Value::Number(4.0)), Some(&Value::Number(6.0)))
        );
    }

    #[test]
    fn brief_of_an_answer() {
        let parts = Value::object([
            ("thesis", Value::text("Rivers win slowly.")),
            ("points", list(&["One.", "Two.", "Three.", "Four."])),
            ("evidence", list(&["A grain at a time."])),
            ("contested", list(&[])),
            ("matters", Value::text("It matters. Twice.")),
            ("quotes", list(&["They win by patience", "Rivers are slow arguments.", "Never said."])),
        ]);
        let brief = brief(200, &answer(&parts), &Settings::default(), ARTICLE).expect("a brief");
        let expected = "## Thesis\n\nRivers win slowly.\n\n## Points\n\n- One.\n- Two.\n- Three.\n- Four.\n\n## Evidence\n\n- A grain at a time.\n\n## Why it matters\n\nIt matters. Twice.\n\n## Quotes\n\n> They win by patience\n\n> Rivers are slow arguments.\n\n*gpt-6.1-terra, high: 5120 tokens in, 2210 out, 1800 of them thinking*\n";
        assert_eq!(
            brief, expected,
            "each part under its heading, an empty one left out, a quote the article lacks dropped"
        );
        let german = Settings { language: Language::German, ..Settings::default() };
        let brief = super::brief(200, &answer(&parts), &german, ARTICLE).expect("a brief");
        assert!(brief.starts_with("## These\n\n") && brief.contains("## Warum es z\u{E4}hlt\n\n"), "German headings");
    }

    #[test]
    fn why_there_is_no_brief() {
        let settings = Settings::default();
        let refused =
            "{\"error\": {\"message\": \"Incorrect API key provided.\", \"type\": \"invalid_request_error\"}}";
        assert_eq!(
            brief(401, refused, &settings, ARTICLE),
            Err("OpenAI answered 401: Incorrect API key provided.".into()),
            "the status with the API's message"
        );
        assert_eq!(brief(503, "<html>", &settings, ARTICLE), Err("OpenAI answered 503.".into()), "or without one");
        let cut =
            "{\"status\": \"incomplete\", \"incomplete_details\": {\"reason\": \"max_output_tokens\"}, \"output\": []}";
        assert_eq!(
            brief(200, cut, &settings, ARTICLE),
            Err("The answer was cut short: max_output_tokens.".into()),
            "an answer the limit cut"
        );
        let no = "{\"status\": \"completed\", \"output\": [{\"type\": \"message\", \"content\": [{\"type\": \"refusal\", \"refusal\": \"No.\"}]}]}";
        assert_eq!(brief(200, no, &settings, ARTICLE), Err("The model refused: No.".into()));
        assert_eq!(brief(200, "{}", &settings, ARTICLE), Err("OpenAI's answer holds no brief.".into()));
        assert_eq!(brief(200, "not JSON", &settings, ARTICLE), Err("OpenAI's answer is not read.".into()));
    }
}
