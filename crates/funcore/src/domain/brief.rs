use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::base::text;
use crate::domain::job::Job;
use crate::domain::library::{self, AUTHOR, File, PUBLICATION, PUBLISHED, SOURCE, TITLE};
use crate::domain::settings::{Language, Settings};
use crate::domain::work::{Made, NO_NETWORK, NOT_KEPT, Outcome, Step, Work};
use crate::format::json::{self, Value};
use crate::format::markdown::{self, Kind};
use crate::net::http::{OK, Url};

/// The path in the home of the OpenAI API key.
pub const KEY: &str = "secrets/openai";
/// Where a brief is asked for, and the kind of what is sent there.
pub const ENDPOINT: &str = "https://api.openai.com/v1/responses";
pub const JSON: &str = "application/json";
/// Where the models are listed, and the least major version of those that write briefs.
const MODELS: &str = "https://api.openai.com/v1/models";
const LEAST_MAJOR: u32 = 6;
/// The tokens a request may spend on thinking and its answer: what OpenAI's reasoning guide advises to reserve.
const MOST_TOKENS: f64 = 25_000.0;
/// The seconds OpenAI may take to begin its answer: the time after which its own clients give a request up.
const PATIENCE: u64 = 600;
const SCHEMA: &str = "brief";
const NO_KEY: &str = "No OpenAI key is kept. Give one from the computer: vx key openai";
const NO_ANSWER: &str = "OpenAI did not answer.";
const UNREAD: &str = "OpenAI\u{2019}s answer is not read.";
const EMPTY: &str = "OpenAI\u{2019}s answer holds no brief.";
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

/// The header that carries the owner's key.
fn authorization(key: &str) -> Vec<(String, String)> {
    Vec::from([("Authorization".to_string(), format!("Bearer {}", key.trim()))])
}

/// What is said of an answer whose status is not 200: the status, with the API's message where it gives one, as its error or within it.
fn refusal(status: u16, answer: &str) -> String {
    let answer = json::parse(answer);
    let error = answer.as_ref().and_then(|answer| answer.get("error"));
    let message = error.and_then(|error| error.get("message").unwrap_or(error).as_text());
    match message {
        Some(message) => format!("OpenAI answered {status}: {message}"),
        None => format!("OpenAI answered {status}."),
    }
}

/// The ids of a model list that read `gpt-MAJOR[.MINOR]-NAME` from the least major version on, the newest version first.
pub fn models(answer: &str) -> Vec<String> {
    let version = |id: &str| {
        let (number, name) = id.strip_prefix("gpt-")?.split_once('-')?;
        let (major, minor) = number.split_once('.').unwrap_or((number, "0"));
        let version = (major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?);
        (version.0 >= LEAST_MAJOR && !name.is_empty()).then_some(version)
    };
    let answer = json::parse(answer);
    let listed = answer.as_ref().and_then(|answer| answer.get("data")).map_or(&[][..], Value::items);
    let ids = listed.iter().filter_map(|model| model.get("id")?.as_text());
    let mut found: Vec<((u32, u32), &str)> = ids.filter_map(|id| Some((version(id)?, id))).collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    found.into_iter().map(|(_, id)| id.into()).collect()
}

/// The headers and the body of the request for a brief of an article's file, with the owner's key.
pub fn request(key: &str, settings: &Settings, article: &str) -> (Vec<(String, String)>, Vec<u8>) {
    let article = File::parse(article).unwrap_or_default();
    let told = |name: &str| article.field(name);
    let source = if told(PUBLICATION).is_empty() { told(SOURCE) } else { told(PUBLICATION) };
    let input = format!(
        "Title: {}\nAuthor: {}\nSource: {source}\nPublished: {}\n\n{}",
        told(TITLE),
        told(AUTHOR),
        told(PUBLISHED),
        article.body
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
    (authorization(key), body.write().into_bytes())
}

/// The brief as Markdown from what the API answered a request for one of an article's file, or why there is none.
pub fn brief(status: u16, answer: &str, settings: &Settings, article: &str) -> Result<String, String> {
    if status != OK {
        return Err(refusal(status, answer));
    }
    let answer = json::parse(answer);
    let answer = answer.as_ref().ok_or(UNREAD)?;
    let cut = answer.get("incomplete_details").and_then(|details| details.get("reason")?.as_text());
    if let Some(reason) = cut {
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
    let parts = written.and_then(json::parse).ok_or(EMPTY)?;
    let article = File::parse(article).unwrap_or_default();
    let article: Vec<String> = markdown::parse(article.body).into_iter().map(|block| block.text).collect();
    let headings = usize::from(settings.language == Language::German);
    let mut markdown = String::new();
    for (field, heading, set) in PARTS {
        let part = parts.get(field);
        let items = part.map_or(&[][..], Value::items).iter().filter_map(Value::as_text);
        let body = match set {
            Set::Text => part.and_then(Value::as_text).unwrap_or_default().trim().to_string(),
            Set::Items(..) => items.map(|item| markdown::write(Kind::Item, &text::line(item)) + "\n").collect(),
            // A passage the article does not hold letter for letter is no quote of it.
            Set::Quotes(..) => items
                .map(str::trim)
                .filter(|quote| !quote.is_empty() && article.iter().any(|block| block.contains(quote)))
                .map(|quote| markdown::write(Kind::Quote, &markdown::escape(&text::line(quote))) + "\n\n")
                .collect(),
        };
        if !body.trim().is_empty() {
            markdown += &format!("## {}\n\n{}\n\n", heading[headings], body.trim_end());
        }
    }
    if markdown.is_empty() {
        return Err(EMPTY.into());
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

/// What is wanted of OpenAI.
enum Wanted {
    /// The brief of an article, from its file and its path.
    Brief { settings: Settings, article: String, path: String },
    /// The models that write briefs.
    Models,
}

/// Something being asked of OpenAI: a state machine that asks for one effect at a time.
pub struct Request {
    key: String,
    wanted: Wanted,
}

impl Request {
    /// The request for a brief of the article at a path, from the key's file, the settings' file and the article's.
    pub fn brief(key: &str, settings: &str, article: &str, path: &str) -> Self {
        let (settings, article, path) = (Settings::parse(settings), article.into(), path.into());
        Self { key: key.trim().into(), wanted: Wanted::Brief { settings, article, path } }
    }

    /// The request for the models, from the key's file.
    pub fn models(key: &str) -> Self {
        Self { key: key.trim().into(), wanted: Wanted::Models }
    }

    /// The step that sends it.
    fn sent(&self) -> Option<Step> {
        match &self.wanted {
            Wanted::Brief { settings, article, .. } => {
                let (headers, body) = request(&self.key, settings, article);
                Some(Step::Post { url: Url::parse(ENDPOINT)?, headers, kind: JSON, body, patience: PATIENCE })
            }
            Wanted::Models => Some(Step::Get { url: Url::parse(MODELS)?, headers: authorization(&self.key) }),
        }
    }

    /// The steps that end it, with what it brought or why it brought nothing.
    fn ended(&self, made: Result<Made, String>) -> Vec<Step> {
        let (name, job) = match &self.wanted {
            Wanted::Brief { path, .. } => ("brief ends", Job::Brief(path.clone())),
            Wanted::Models => ("models", Job::Models),
        };
        let told = match &made {
            Ok(Made::Models(ids)) => format!("{} models", ids.len()),
            Ok(_) => "written".into(),
            Err(why) => why.clone(),
        };
        vec![Step::Log(format!("{name}: {told}")), Step::Over(job, made)]
    }
}

impl Work for Request {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        let answer = match outcome {
            Outcome::Begun if self.key.is_empty() => Err(NO_KEY.into()),
            Outcome::Begun => {
                let told = if matches!(self.wanted, Wanted::Models) { "models asked for" } else { "brief begins" };
                return vec![Step::Log(told.into()), Step::Join];
            }
            Outcome::Joined(is_joined) => match is_joined.then(|| self.sent()).flatten() {
                Some(step) => return vec![step],
                None => Err(NO_NETWORK.into()),
            },
            Outcome::Got(Some(response)) => Ok((response.status, String::from_utf8_lossy(&response.body))),
            Outcome::Kept(true) => return self.ended(Ok(Made::Nothing)),
            Outcome::Kept(false) => Err(NOT_KEPT.into()),
            _ => Err(String::from(NO_ANSWER)),
        };
        self.ended(match &self.wanted {
            Wanted::Brief { settings, article, path } => {
                match answer.and_then(|(status, answer)| brief(status, &answer, settings, article)) {
                    Ok(markdown) => {
                        let path = library::brief_path(path).unwrap_or_default();
                        return vec![Step::Keep(vec![(path, markdown.into_bytes())])];
                    }
                    Err(why) => Err(why),
                }
            }
            Wanted::Models => answer.and_then(|(status, answer)| match status {
                OK => Ok(Made::Models(models(&answer))),
                status => Err(refusal(status, &answer)),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::http::Response;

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
        let picked = ARTICLE.replace("source: aeon\n", "source: 3quarks\npublication: The Review\n");
        let (_, sent) = request("sk-test", &Settings::default(), &picked);
        assert!(String::from_utf8_lossy(&sent).contains("Source: The Review\\n"), "a picked one by where it appeared");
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
    fn quotes_keep_the_articles_signs() {
        let (said, poem) = ("2 * 3 * 4 <sup> \\", "One\n\n> two");
        let written = [(Kind::Paragraph, &*markdown::escape(said)), (Kind::Fixed, poem)];
        let body = written.map(|(kind, text)| markdown::write(kind, text)).join("\n\n");
        let article = ["---\ntitle: A\n---\n\n", &body].concat();
        let parts = Value::object([("points", list(&["*One*\n\n- two"])), ("quotes", list(&[said, poem]))]);
        let brief = brief(200, &answer(&parts), &Settings::default(), &article).expect("a brief");
        let blocks = markdown::parse(&brief);
        let read: Vec<(Kind, &str)> = blocks.iter().map(|block| (block.kind, block.text.as_str())).collect();
        assert_eq!(read[1], (Kind::Item, "One - two"), "a point is one line, whose marks are the model's");
        assert_eq!(read[3..5], [(Kind::Quote, said), (Kind::Quote, "One > two")]);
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
        assert_eq!(
            brief(403, "{\"error\": \"Missing scopes: api.model.read.\"}", &settings, ARTICLE),
            Err("OpenAI answered 403: Missing scopes: api.model.read.".into()),
            "which a restricted key gets as the error itself"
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
        assert_eq!(brief(200, "{}", &settings, ARTICLE), Err(EMPTY.into()));
        assert_eq!(brief(200, "not JSON", &settings, ARTICLE), Err(UNREAD.into()));
    }

    const PATH: &str = "library/aeon/2026-12-14-the-long-way-round.md";

    #[test]
    fn request_runs_to_a_written_brief() {
        let mut request = Request::brief("sk-test\n", "", ARTICLE, PATH);
        assert_eq!(request.step(Outcome::Begun), [Step::Log("brief begins".into()), Step::Join]);
        let steps = request.step(Outcome::Joined(true));
        let [Step::Post { url, headers, kind, patience, .. }] = steps.as_slice() else { panic!("a post: {steps:?}") };
        assert_eq!((url.to_string().as_str(), *kind, *patience), (ENDPOINT, JSON, 600), "to OpenAI, with ten minutes");
        assert_eq!(headers[0].1, "Bearer sk-test");
        let parts = Value::object([("thesis", Value::text("Rivers win slowly."))]);
        let answered = Response { status: 200, headers: Vec::new(), body: answer(&parts).into_bytes() };
        let steps = request.step(Outcome::Got(Some(&answered)));
        let [Step::Keep(files)] = steps.as_slice() else { panic!("a brief's file: {steps:?}") };
        let [(path, bytes)] = files.as_slice() else { panic!("one file: {files:?}") };
        assert_eq!(path, "library/aeon/2026-12-14-the-long-way-round.brief.md", "the brief goes beside its article");
        assert!(String::from_utf8_lossy(bytes).starts_with("## Thesis\n\nRivers win slowly.\n\n"));
        let over = Step::Over(Job::Brief(PATH.into()), Ok(Made::Nothing));
        let ended = [Step::Log("brief ends: written".into()), over];
        assert_eq!(request.step(Outcome::Kept(true)), ended, "and is told by its article once it is written");
    }

    #[test]
    fn request_ends_with_why_it_failed() {
        let ended = |key: &str, outcome: Outcome| Request::brief(key, "", ARTICLE, PATH).step(outcome);
        let why = |cause: &str| {
            [Step::Log(format!("brief ends: {cause}")), Step::Over(Job::Brief(PATH.into()), Err(cause.into()))]
        };
        assert_eq!(ended("", Outcome::Begun), why(NO_KEY), "without a key nothing is asked");
        assert_eq!(ended("sk-test", Outcome::Joined(false)), why(NO_NETWORK), "without a network nothing is sent");
        assert_eq!(ended("sk-test", Outcome::Got(None)), why(NO_ANSWER), "an answer that never came");
        assert_eq!(ended("sk-test", Outcome::Kept(false)), why(NOT_KEPT), "a brief whose file was not written");
    }

    #[test]
    fn models_that_write_briefs() {
        let listed = "{\"object\": \"list\", \"data\": [{\"id\": \"gpt-6.1-terra\"}, {\"id\": \"gpt-5.5-pro\"}, {\"id\": \"gpt-6.3-astra\"}, {\"id\": \"gpt-7-luna\"}, {\"id\": \"gpt-6.1-sol\"}, {\"id\": \"text-embedding-9\"}, {\"id\": \"gpt-6.1\"}]}";
        assert_eq!(
            models(listed),
            ["gpt-7-luna", "gpt-6.3-astra", "gpt-6.1-sol", "gpt-6.1-terra"],
            "from version 6 on, the newest first, a version's models by name; no other kind of id"
        );
        assert!(models("not JSON").is_empty());

        let mut asked = Request::models("sk-test\n");
        assert_eq!(asked.step(Outcome::Begun).last(), Some(&Step::Join));
        let steps = asked.step(Outcome::Joined(true));
        let [Step::Get { url, headers }] = steps.as_slice() else { panic!("a request: {steps:?}") };
        assert_eq!((url.to_string().as_str(), headers[0].1.as_str()), (MODELS, "Bearer sk-test"));
        let ended = |key: &str, outcome: Outcome| Request::models(key).step(outcome).pop();
        let over = |found: Result<Vec<String>, &str>| {
            Some(Step::Over(Job::Models, found.map(Made::Models).map_err(String::from)))
        };
        let answered = Response { status: 200, headers: Vec::new(), body: listed.as_bytes().to_vec() };
        assert_eq!(ended("sk-test", Outcome::Got(Some(&answered))), over(Ok(models(listed))));
        assert_eq!(ended("", Outcome::Begun), over(Err(NO_KEY)), "without a key nothing is asked");
        let no = Response { status: 401, headers: Vec::new(), body: b"{\"error\": {\"message\": \"No.\"}}".to_vec() };
        let refused = ended("sk-test", Outcome::Got(Some(&no)));
        assert_eq!(refused, over(Err("OpenAI answered 401: No.")), "the API's refusal is told");
        assert_eq!(ended("sk-test", Outcome::Got(None)), over(Err(NO_ANSWER)));
    }
}
