use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustls::{ClientConfig, ClientConnection, RootCertStore, Stream};
use voyagex_funcore::net::http::{self, Response, Url};
use voyagex_funcore::net::sntp;

use crate::sys;

/// A server that neither takes nor sends anything for this long is given up.
pub const STALL: Duration = Duration::from_secs(30);
/// An answer of this many bytes or more is no page and no picture: a fourteenth of the Kindle's free memory, for a link may lead to anything.
const MOST: u64 = 32 << 20;

/// What every HTTPS request of a fetch shares: the trust anchors and the ciphers.
pub struct Client {
    config: Arc<ClientConfig>,
}

impl Client {
    pub fn new() -> io::Result<Self> {
        let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let config = ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self { config: Arc::new(config) })
    }

    /// Sends a request of a method to an address over a connection of its own and returns the answer, which the server may take `patience` to begin.
    pub fn send(
        &self,
        method: &str,
        url: &Url,
        headers: &[(String, String)],
        body: Option<(&str, &[u8])>,
        patience: Duration,
    ) -> Result<Response, Lost> {
        let named = |what: &str, error: io::Error| io::Error::new(error.kind(), format!("{url}: {what}: {error}"));
        let unsent = |error: io::Error| Lost::Unsent(named("not sent", error));
        let headers: Vec<(&str, &str)> = headers.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        let request = http::request(method, url, &headers, body);
        let address = (url.host.as_str(), url.port).to_socket_addrs().map_err(unsent)?.next();
        let address = address.ok_or_else(|| unsent(io::Error::other("the name has no address")))?;
        let mut socket = TcpStream::connect_timeout(&address, STALL).map_err(unsent)?;
        socket.set_read_timeout(Some(patience)).and_then(|()| socket.set_write_timeout(Some(STALL))).map_err(unsent)?;
        let mut answer = Vec::new();
        let read = if url.is_secure {
            let name = url.host.clone().try_into().map_err(|error| unsent(io::Error::other(error)))?;
            let session = ClientConnection::new(self.config.clone(), name);
            let mut session = session.map_err(|error| unsent(io::Error::other(error)))?;
            let mut stream = Stream::new(&mut session, &mut socket);
            stream.write_all(&request).map_err(unsent)?;
            match stream.take(MOST).read_to_end(&mut answer) {
                // Many servers close without the TLS farewell; what came is then the answer.
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof && !answer.is_empty() => Ok(()),
                read => read.map(drop),
            }
        } else {
            socket.write_all(&request).map_err(unsent)?;
            socket.take(MOST).read_to_end(&mut answer).map(drop)
        };
        let unanswered = |error: io::Error| Lost::Unanswered(named("no answer", error));
        read.map_err(unanswered)?;
        if answer.len() as u64 >= MOST {
            return Err(unanswered(io::Error::other("the answer is too long")));
        }
        Response::parse(&answer).map_err(|_| unanswered(io::Error::other("the answer is no HTTP response")))
    }
}

/// A request that brought no answer, with why: lost before it was sent whole, or after.
pub enum Lost {
    Unsent(io::Error),
    Unanswered(io::Error),
}

/// Asks a time server for the time and sets the system's clock and the hardware clock by it.
pub fn set_clock() -> io::Result<()> {
    let socket = UdpSocket::bind(("0.0.0.0", 0))?;
    socket.set_read_timeout(Some(STALL))?;
    socket.connect((sntp::SERVER, sntp::PORT))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let request = sntp::request(now.as_secs() as i64, now.subsec_micros());
    socket.send(&request)?;
    let mut answer = [0; sntp::PACKET];
    let length = socket.recv(&mut answer)?;
    let (seconds, micros) = sntp::parse(&answer[..length], &request)
        .ok_or_else(|| io::Error::other("the time server's answer is not one"))?;
    let time = libc::timespec { tv_sec: seconds as _, tv_nsec: (micros * 1000) as _ };
    // SAFETY: the call reads the one timespec handed to it.
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &time) } != 0 {
        return Err(io::Error::last_os_error());
    }
    sys::run("hwclock", &["-u", "-w"]).map(drop)
}
