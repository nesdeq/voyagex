use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::codec::Flaw;
use crate::codec::inflate::gunzip;

const SECURE: &str = "https://";
const PLAIN: &str = "http://";
const SECURE_PORT: u16 = 443;
const PLAIN_PORT: u16 = 80;
const LINE_END: &str = "\r\n";
const AGENT: &str = concat!("voyagex/", env!("CARGO_PKG_VERSION"));
/// The statuses that send the client to another address.
const REDIRECTS: [u16; 5] = [301, 302, 303, 307, 308];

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
    pub fn parse(text: &str) -> Option<Self> {
        let (is_secure, rest) = match text.strip_prefix(SECURE) {
            Some(rest) => (true, rest),
            None => (false, text.strip_prefix(PLAIN)?),
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(at) => rest.split_at(at),
            None => (rest, ""),
        };
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (authority, if is_secure { SECURE_PORT } else { PLAIN_PORT }),
        };
        let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        (!host.is_empty()).then(|| Self { is_secure, host: host.to_ascii_lowercase(), port, path })
    }

    /// The address a `Location` header names from this one: whole, from the host's root, or beside this path.
    pub fn join(&self, location: &str) -> Option<Self> {
        let scheme = if self.is_secure { SECURE } else { PLAIN };
        if location.starts_with(SECURE) || location.starts_with(PLAIN) {
            Self::parse(location)
        } else if let Some(rest) = location.strip_prefix("//") {
            Self::parse(&format!("{scheme}{rest}"))
        } else if location.starts_with('/') {
            Some(Self { path: location.into(), ..self.clone() })
        } else {
            let folder = self
                .path
                .split(['?', '#'])
                .next()
                .and_then(|path| path.rsplit_once('/'))
                .map_or("", |(folder, _)| folder);
            Some(Self { path: format!("{folder}/{location}"), ..self.clone() })
        }
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (scheme, usual) = if self.is_secure { (SECURE, SECURE_PORT) } else { (PLAIN, PLAIN_PORT) };
        match self.port == usual {
            true => write!(f, "{scheme}{}{}", self.host, self.path),
            false => write!(f, "{scheme}{}:{}{}", self.host, self.port, self.path),
        }
    }
}

/// The bytes of a request of one connection: the method's line, the headers every request carries, the given ones, and the body with its type.
pub fn request(method: &str, url: &Url, headers: &[(&str, &str)], body: Option<(&str, &[u8])>) -> Vec<u8> {
    let mut text = format!("{method} {} HTTP/1.1{LINE_END}Host: {}{LINE_END}", url.path, url.host);
    let own = [("User-Agent", AGENT), ("Accept-Encoding", "gzip"), ("Connection", "close")];
    let is_given = |name: &str| headers.iter().any(|(given, _)| given.eq_ignore_ascii_case(name));
    for (name, value) in own.iter().filter(|(name, _)| !is_given(name)).chain(headers) {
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
    /// Reads everything a connection that the server closed has carried.
    pub fn parse(bytes: &[u8]) -> Result<Self, Flaw> {
        let end = bytes.windows(4).position(|window| window == b"\r\n\r\n").ok_or(Flaw)?;
        let head = core::str::from_utf8(&bytes[..end]).map_err(|_| Flaw)?;
        let mut lines = head.split(LINE_END);
        let status =
            lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|status| status.parse().ok()).ok_or(Flaw)?;
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().into(), value.trim().into()))
            .collect();
        let mut response = Self { status, headers, body: Vec::new() };
        let sent = &bytes[end + 4..];
        let is = |name: &str, value: &str| response.header(name).is_some_and(|given| given.eq_ignore_ascii_case(value));
        let body = if is("Transfer-Encoding", "chunked") {
            unchunk(sent)?
        } else {
            match response.header("Content-Length").map(|length| length.parse::<usize>()) {
                Some(length) => sent.get(..length.map_err(|_| Flaw)?).ok_or(Flaw)?.to_vec(),
                None => sent.to_vec(),
            }
        };
        response.body = if is("Content-Encoding", "gzip") && !body.is_empty() { gunzip(&body)? } else { body };
        Ok(response)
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
        let chunk = sent.get(end + 2..end + 2 + size).ok_or(Flaw)?;
        body.extend_from_slice(chunk);
        sent = sent.get(end + 2 + size + 2..).ok_or(Flaw)?;
    }
}

/// The cookies a session holds, each a name and its value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cookies(Vec<(String, String)>);

impl Cookies {
    /// Reads a `Cookie` header's value.
    pub fn parse(header: &str) -> Self {
        let pair = |pair: &str| pair.trim().split_once('=').map(|(name, value)| (name.into(), value.into()));
        Self(header.split(';').filter_map(pair).collect())
    }

    /// Takes in the cookies an answer sets, each in place of the one of its name.
    pub fn take(&mut self, response: &Response) {
        let set = response.headers.iter().filter(|(name, _)| name.eq_ignore_ascii_case("Set-Cookie"));
        for (name, value) in set.filter_map(|(_, value)| value.split(';').next()?.trim().split_once('=')) {
            self.0.retain(|(held, _)| held != name);
            self.0.push((name.into(), value.into()));
        }
    }

    /// The `Cookie` header's value, where there is any cookie.
    pub fn header(&self) -> Option<String> {
        let pairs: Vec<String> = self.0.iter().map(|(name, value)| format!("{name}={value}")).collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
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
    }

    #[test]
    fn request_bytes() {
        let url = Url::parse("https://example.org/a").expect("an address");
        let get = String::from_utf8(request("GET", &url, &[("If-None-Match", "\"x\"")], None)).expect("text");
        let expected = format!(
            "GET /a HTTP/1.1\r\nHost: example.org\r\nUser-Agent: {AGENT}\r\nAccept-Encoding: gzip\r\nConnection: close\r\nIf-None-Match: \"x\"\r\n\r\n"
        );
        assert_eq!(get, expected, "the line, the host, the headers of every request, then the given one");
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
    fn redirects_and_cookies() {
        let from = Url::parse("https://example.org/a").expect("an address");
        let moved = Response::parse(
            b"HTTP/1.1 302 Found\r\nLocation: /b\r\nSet-Cookie: id=7; Path=/\r\nSet-Cookie: lang=en\r\n\r\n",
        )
        .expect("a response");
        assert_eq!(moved.redirect(&from).map(|url| url.to_string()).as_deref(), Some("https://example.org/b"));
        let found = Response::parse(b"HTTP/1.1 200 OK\r\nLocation: /b\r\n\r\n").expect("a response");
        assert_eq!(found.redirect(&from), None, "only a redirect's status sends on");
        let mut cookies = Cookies::parse("id=1; theme=dark");
        cookies.take(&moved);
        assert_eq!(
            cookies.header().as_deref(),
            Some("theme=dark; id=7; lang=en"),
            "a set cookie takes the place of its name's"
        );
        assert_eq!(Cookies::default().header(), None, "no cookies, no header");
    }
}
