use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::base::lines::FIELD_MOST;
use crate::codec::Flaw;
use crate::codec::inflate::gunzip;

const SECURE: &str = "https://";
const PLAIN: &str = "http://";
const SECURE_PORT: u16 = 443;
const PLAIN_PORT: u16 = 80;
/// What the parts of a query that tell where a reader came from begin with.
const TRACKER: &str = "utm_";
const LINE_END: &str = "\r\n";
/// The program by its name, in the form servers know programs by that read pages as browsers do.
const AGENT: &str = concat!("Mozilla/5.0 (compatible; voyagex/", env!("CARGO_PKG_VERSION"), ")");
/// The headers every request carries where it is given no other of the name: who asks, and what it can read.
const OWN: [(&str, &str); 5] = [
    ("User-Agent", AGENT),
    (
        "Accept",
        "text/html,application/xhtml+xml,application/rss+xml,application/xml;q=0.9,text/plain;q=0.8,image/jpeg,image/png,*/*;q=0.5",
    ),
    ("Accept-Language", "en,*;q=0.5"),
    ("Accept-Encoding", "gzip"),
    ("Connection", "close"),
];
/// The status of an answer that holds what was asked for.
pub const OK: u16 = 200;
/// The statuses of answers that end with their head, whatever length it tells (RFC 9112, 6.3).
const BARE: [u16; 2] = [204, 304];
/// The statuses that send the client to another address.
const REDIRECTS: [u16; 5] = [301, 302, 303, 307, 308];
/// An answer of this many bytes or more, as it is sent or unpacked, is no page and no picture: a fourteenth of the Kindle's free memory, for a link may lead to anything.
pub const MOST: usize = 32 << 20;

/// A host's name without its `www.`.
pub fn site(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

/// An address without the blanks a page may write around and within it: tabs and line breaks are none of it, a space takes its percent form (WHATWG URL, 4.4).
fn unbroken(address: &str) -> String {
    address.trim().replace(['\t', '\n', '\r'], "").replace(' ', "%20")
}

/// A path from the root without the segments `.` and `..`, which only lead through its folders (RFC 3986, 5.2.4).
fn straight(path: &str) -> String {
    let mut way: Vec<&str> = Vec::new();
    for segment in path.split('/').skip(1) {
        match segment {
            "." => {}
            ".." => drop(way.pop()),
            segment => way.push(segment),
        }
    }
    if path.ends_with("/.") || path.ends_with("/..") {
        way.push("");
    }
    ["/", &way.join("/")].concat()
}

/// A path as a request names it: a byte that is no printable sign of ASCII in its percent form (RFC 3986, 2.1).
fn target(path: &str) -> String {
    let written =
        |byte: u8| if byte.is_ascii_graphic() { char::from(byte).to_string() } else { format!("%{byte:02X}") };
    path.bytes().map(written).collect()
}

/// Where a request goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub is_secure: bool,
    pub host: String,
    pub port: u16,
    /// The path with its query, beginning with a slash.
    pub path: String,
}

impl Url {
    /// The address a text is, without the place within the page it may name after a `#`; one longer than a field is none.
    pub fn parse(text: &str) -> Option<Self> {
        let text = unbroken(text);
        let text = text.split('#').next().filter(|text| text.len() <= FIELD_MOST)?;
        let (is_secure, rest) = match text.strip_prefix(SECURE) {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix(PLAIN)?),
        };
        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (authority, if is_secure { SECURE_PORT } else { PLAIN_PORT }),
        };
        let (path, query) = path.split_at(path.find('?').unwrap_or(path.len()));
        let path = [&straight(path), query].concat();
        (!host.is_empty()).then(|| Self { is_secure, host: host.to_ascii_lowercase(), port, path })
    }

    /// The address a reference names from this one: whole, from the host's root, beside this path, or this page with a query of its own or none (RFC 3986, 5.2.2).
    pub fn join(&self, reference: &str) -> Option<Self> {
        let reference = unbroken(reference);
        let reference = reference.split('#').next().unwrap_or_default();
        let scheme = if self.is_secure { SECURE } else { PLAIN };
        // A colon in the first segment ends a scheme (RFC 3986, 4.2).
        if reference.split(['/', '?']).next().is_some_and(|first| first.contains(':')) {
            return Self::parse(reference);
        }
        if let Some(rest) = reference.strip_prefix("//") {
            return Self::parse(&[scheme, rest].concat());
        }
        let before = match reference.chars().next() {
            None => &self.path,
            Some('/') => "",
            Some('?') => self.pathname(),
            Some(_) => &self.path[..self.pathname().rfind('/').map_or(0, |at| at + 1)],
        };
        Self::parse(&format!("{scheme}{}{before}{reference}", self.authority()))
    }

    /// The path without its query.
    pub fn pathname(&self) -> &str {
        self.path.split_once('?').map_or(&self.path, |(path, _)| path)
    }

    /// The same address over HTTPS, where it named the plain port.
    pub fn secured(self) -> Self {
        if self.port == PLAIN_PORT { Self { is_secure: true, port: SECURE_PORT, ..self } } else { self }
    }

    pub fn site(&self) -> &str {
        site(&self.host)
    }

    /// The host with the port, where that is not the scheme's own.
    fn authority(&self) -> Cow<'_, str> {
        match self.port == if self.is_secure { SECURE_PORT } else { PLAIN_PORT } {
            true => Cow::Borrowed(&self.host),
            false => Cow::Owned(format!("{}:{}", self.host, self.port)),
        }
    }

    /// What tells the page from every other: its address without the scheme, the `www.`, a closing slash and the trackers.
    pub fn key(&self) -> String {
        let (path, query) = self.path.split_once('?').unwrap_or((&self.path, ""));
        let named: Vec<&str> = query.split('&').filter(|part| !part.is_empty() && !part.starts_with(TRACKER)).collect();
        let mark = if named.is_empty() { "" } else { "?" };
        format!("{}{}{mark}{}", site(&self.authority()), path.trim_end_matches('/'), named.join("&"))
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}{}", if self.is_secure { SECURE } else { PLAIN }, self.authority(), self.path)
    }
}

/// The bytes of a request of one connection: the method's line, the headers every request carries, the given ones, and the body with its type.
pub fn request(method: &str, url: &Url, headers: &[(&str, &str)], body: Option<(&str, &[u8])>) -> Vec<u8> {
    let mut text = format!("{method} {} HTTP/1.1{LINE_END}Host: {}{LINE_END}", target(&url.path), url.authority());
    let is_given = |name: &str| headers.iter().any(|(given, _)| given.eq_ignore_ascii_case(name));
    for (name, value) in OWN.iter().filter(|(name, _)| !is_given(name)).chain(headers) {
        text += &format!("{name}: {value}{LINE_END}");
    }
    if let Some((kind, body)) = body {
        text += &format!("Content-Type: {kind}{LINE_END}Content-Length: {}{LINE_END}", body.len());
    }
    let mut bytes = (text + LINE_END).into_bytes();
    bytes.extend_from_slice(body.map_or(&[], |(_, body)| body));
    bytes
}

/// What a server answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// The body as it was meant: its chunks joined, its compression undone.
    pub body: Vec<u8>,
}

impl Response {
    /// Reads everything a connection that the server closed has carried; what it says before its answer is passed over (RFC 9110, 15.2).
    pub fn parse(mut sent: &[u8]) -> Result<Self, Flaw> {
        let mut response = loop {
            let end = sent.windows(4).position(|window| window == b"\r\n\r\n").ok_or(Flaw)?;
            let response = Self::of_head(&sent[..end])?;
            sent = &sent[end + 4..];
            if response.status >= OK {
                break response;
            }
        };
        let is = |name: &str, value: &str| response.header(name).is_some_and(|given| given.eq_ignore_ascii_case(value));
        let body = if BARE.contains(&response.status) {
            Cow::Borrowed(&[][..])
        } else if is("Transfer-Encoding", "chunked") {
            Cow::Owned(unchunk(sent)?)
        } else {
            Cow::Borrowed(match response.header("Content-Length").map(|length| length.parse::<usize>()) {
                Some(length) => sent.get(..length.map_err(|_| Flaw)?).ok_or(Flaw)?,
                None => sent,
            })
        };
        let is_packed = is("Content-Encoding", "gzip") && !body.is_empty();
        response.body = if is_packed { gunzip(&body, MOST)? } else { body.into_owned() };
        Ok(response)
    }

    /// An answer without its body, from its status line and its headers.
    fn of_head(head: &[u8]) -> Result<Self, Flaw> {
        let head = core::str::from_utf8(head).map_err(|_| Flaw)?;
        let mut lines = head.split(LINE_END);
        let status =
            lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|status| status.parse().ok()).ok_or(Flaw)?;
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().into(), value.trim().into()))
            .collect();
        Ok(Self { status, headers, body: Vec::new() })
    }

    /// The first header of a name, whatever its letters' case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(given, _)| given.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    /// Where the answer sends a request that was made to this address.
    pub fn redirect(&self, from: &Url) -> Option<Url> {
        REDIRECTS.contains(&self.status).then(|| from.join(self.header("Location")?)).flatten()
    }
}

/// The bytes of a chunked body.
fn unchunk(mut sent: &[u8]) -> Result<Vec<u8>, Flaw> {
    let mut body = Vec::new();
    loop {
        let end = sent.windows(2).position(|window| window == b"\r\n").ok_or(Flaw)?;
        let line = core::str::from_utf8(&sent[..end]).map_err(|_| Flaw)?;
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).map_err(|_| Flaw)?;
        if size == 0 {
            return Ok(body);
        }
        let (chunk, rest) = sent[end + 2..].split_at_checked(size).ok_or(Flaw)?;
        body.extend_from_slice(chunk);
        sent = rest.get(2..).ok_or(Flaw)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_where_they_lead() {
        let url = Url::parse("https://Example.org/feed/?page=2").expect("an address");
        assert_eq!(url, Url { is_secure: true, host: "example.org".into(), port: 443, path: "/feed/?page=2".into() });
        assert_eq!(url.to_string(), "https://example.org/feed/?page=2", "it reads back");
        assert_eq!(Url::parse("http://host:8080").map(|url| url.to_string()).as_deref(), Some("http://host:8080/"));
        assert_eq!(Url::parse("ftp://host/"), None, "another scheme");
        let to = |location: &str| url.join(location).map(|url| url.to_string());
        assert_eq!(to("https://other.org/a").as_deref(), Some("https://other.org/a"), "a whole address");
        assert_eq!(to("//cdn.org/a").as_deref(), Some("https://cdn.org/a"), "a host with this scheme");
        assert_eq!(to("/top").as_deref(), Some("https://example.org/top"), "from the root");
        assert_eq!(to("next").as_deref(), Some("https://example.org/feed/next"), "beside this path");
        assert_eq!(to("/a#notes").as_deref(), Some("https://example.org/a"), "a place within the page is not sent");
        assert_eq!(to("/a-\r\n\tb").as_deref(), Some("https://example.org/a-b"), "nor a break within an address");
        assert_eq!(to(" /a b\n").as_deref(), Some("https://example.org/a%20b"), "nor a blank around or within it");
        let broken = Url::parse("https://example.org/a-\n\nb").map(|url| url.to_string());
        assert_eq!(broken.as_deref(), Some("https://example.org/a-b"));
        let long = |more: usize| ["https://example.org/", &"a".repeat(FIELD_MOST - 20 + more)].concat();
        assert_eq!([0, 1].map(|more| Url::parse(&long(more)).is_some()), [true, false], "one that no field holds");
        assert_eq!(url.join(&"a".repeat(FIELD_MOST)), None, "whole or not");
    }

    /// The examples of RFC 3986, 5.4, without what stands after a `#`.
    #[test]
    fn references_lead_where_their_rule_has_them() {
        let from = Url::parse("http://a/b/c/d;p?q").expect("an address");
        for (reference, path) in [
            ("g", "/b/c/g"),
            ("./g", "/b/c/g"),
            ("g/", "/b/c/g/"),
            ("/g", "/g"),
            ("?y", "/b/c/d;p?y"),
            ("g?y", "/b/c/g?y"),
            ("#s", "/b/c/d;p?q"),
            ("g?y#s", "/b/c/g?y"),
            (";x", "/b/c/;x"),
            ("g;x?y#s", "/b/c/g;x?y"),
            ("", "/b/c/d;p?q"),
            (".", "/b/c/"),
            ("./", "/b/c/"),
            ("..", "/b/"),
            ("../", "/b/"),
            ("../g", "/b/g"),
            ("../..", "/"),
            ("../../g", "/g"),
            ("../../../g", "/g"),
            ("/./g", "/g"),
            ("/../g", "/g"),
            ("g.", "/b/c/g."),
            ("..g", "/b/c/..g"),
            ("./../g", "/b/g"),
            ("./g/.", "/b/c/g/"),
            ("g/../h", "/b/c/h"),
            ("g;x=1/../y", "/b/c/y"),
            ("g?y/../x", "/b/c/g?y/../x"),
        ] {
            let to = from.join(reference).map(|url| url.to_string());
            assert_eq!(to, Some(format!("http://a{path}")), "{reference}");
        }
        assert_eq!(from.join("//g").map(|url| url.to_string()).as_deref(), Some("http://g/"));
        assert_eq!(["g:h", "http:g", "data:image/png;base64,/9j/"].map(|other| from.join(other)), [None, None, None]);
        let whole = Url::parse("https://example.org/a/../b/./c?d=/../e").map(|url| url.to_string());
        assert_eq!(whole.as_deref(), Some("https://example.org/b/c?d=/../e"), "a whole address holds them too");
    }

    #[test]
    fn addresses_of_one_page_have_one_key() {
        let key = |text: &str| Url::parse(text).map(|url| url.key());
        let page = key("https://www.example.org/essays/a");
        assert_eq!(page.as_deref(), Some("example.org/essays/a"));
        for other in [
            "http://example.org/essays/a/",
            "https://Example.org/essays/a?utm_source=rss&utm_medium=feed",
            " https://example.org/essays/a#comments\n",
        ] {
            assert_eq!(key(other), page, "{other}");
        }
        assert_eq!(
            key("https://example.org/?p=12&utm_source=rss").as_deref(),
            Some("example.org?p=12"),
            "a page told by its query"
        );
        let ports = ["http://www.example.org:8080/a", "https://example.org:443/a"].map(key);
        assert_eq!(ports.each_ref().map(Option::as_deref), [Some("example.org:8080/a"), Some("example.org/a")]);
        let plain = Url::parse("http://example.org/a").expect("an address");
        assert_eq!(plain.secured().to_string(), "https://example.org/a");
    }

    #[test]
    fn request_bytes() {
        let url = Url::parse("https://example.org/a").expect("an address");
        let get = String::from_utf8(request("GET", &url, &[("If-None-Match", "\"x\"")], None)).expect("text");
        let own: String = OWN.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
        let expected = format!("GET /a HTTP/1.1\r\nHost: example.org\r\n{own}If-None-Match: \"x\"\r\n\r\n");
        assert_eq!(get, expected, "the line, the host, the headers of every request, then the given one");
        let odd = Url::parse("https://example.org:8443/a").expect("an address");
        let odd = String::from_utf8(request("GET", &odd, &[], None)).expect("text");
        assert!(odd.contains("\r\nHost: example.org:8443\r\n"), "a port of its own is named: {odd}");
        let odd = Url::parse("https://example.org/caf\u{E9} b?q=\u{1}%20").expect("an address");
        let odd = String::from_utf8(request("GET", &odd, &[], None)).expect("text");
        assert!(odd.starts_with("GET /caf%C3%A9%20b?q=%01%20 HTTP/1.1\r\n"), "what no line can carry is told: {odd}");
        let post =
            String::from_utf8(request("POST", &url, &[("User-Agent", "other")], Some(("application/json", b"{}"))))
                .expect("text");
        assert!(
            post.contains("User-Agent: other\r\n") && !post.contains(AGENT),
            "a given header takes the place of ours"
        );
        assert!(
            post.ends_with("Content-Type: application/json\r\nContent-Length: 2\r\n\r\n{}"),
            "the body with its type and length"
        );
    }

    #[test]
    fn responses_of_each_framing() {
        let plain =
            Response::parse(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nETag: \"v1\"\r\n\r\nhello, and what follows")
                .expect("a response");
        assert_eq!((plain.status, plain.body.as_slice(), plain.header("etag")), (200, &b"hello"[..], Some("\"v1\"")));
        let chunked = Response::parse(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;x=y\r\n world\r\n0\r\n\r\n",
        );
        assert_eq!(chunked.map(|response| response.body).as_deref(), Ok(&b"hello world"[..]), "the chunks joined");
        let endless = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\nhello\r\n", usize::MAX);
        assert_eq!(Response::parse(endless.as_bytes()), Err(Flaw), "a chunk longer than what was sent");
        let closed = Response::parse(b"HTTP/1.0 200 OK\r\n\r\nto the end");
        assert_eq!(
            closed.map(|response| response.body).as_deref(),
            Ok(&b"to the end"[..]),
            "without a length the body runs to the end"
        );
        let gzip: [u8; 27] =
            [31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 43, 203, 175, 76, 76, 79, 173, 0, 0, 113, 46, 226, 151, 7, 0, 0, 0];
        let mut bytes = b"HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\n\r\n".to_vec();
        bytes.extend_from_slice(&gzip);
        assert_eq!(
            Response::parse(&bytes).map(|response| response.body).as_deref(),
            Ok(&b"voyagex"[..]),
            "compression undone"
        );
        assert_eq!(
            Response::parse(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nshort"),
            Err(Flaw),
            "a body cut short"
        );
        assert_eq!(Response::parse(b"HTTP/1.1 200 OK\r\n"), Err(Flaw), "a head that never ends");
    }

    #[test]
    fn answers_that_end_with_their_head() {
        let read = |answer: &[u8]| Response::parse(answer).map(|response| (response.status, response.body));
        for told in ["Content-Length: 51234", "Transfer-Encoding: chunked", "Content-Encoding: gzip"] {
            let answer = |status: &str| read(format!("HTTP/1.1 {status}\r\n{told}\r\n\r\n").as_bytes());
            assert_eq!(answer("304 Not Modified"), Ok((304, Vec::new())), "{told} is what the page has");
            assert_eq!(answer("204 No Content"), Ok((204, Vec::new())), "{told}");
        }
        let early = "HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n".repeat(2);
        let answer = [&early, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"].concat();
        assert_eq!(read(answer.as_bytes()), Ok((200, b"ok".to_vec())), "what is said before the answer is none");
        assert_eq!(read(early.as_bytes()), Err(Flaw), "nor is it one by itself");
    }

    #[test]
    fn redirects() {
        let from = Url::parse("https://example.org/a").expect("an address");
        let moved = Response::parse(b"HTTP/1.1 302 Found\r\nLocation: /b\r\n\r\n").expect("a response");
        assert_eq!(moved.redirect(&from).map(|url| url.to_string()).as_deref(), Some("https://example.org/b"));
        let found = Response::parse(b"HTTP/1.1 200 OK\r\nLocation: /b\r\n\r\n").expect("a response");
        assert_eq!(found.redirect(&from), None, "only a redirect's status sends on");
    }
}
