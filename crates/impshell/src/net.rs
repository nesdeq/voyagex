use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustls::{ClientConfig, ClientConnection, RootCertStore, Stream};
use voyagex_funcore::net::http::{self, Response, Url};
use voyagex_funcore::net::sntp;

use crate::sys;

/// A server that neither takes nor sends anything for this long is given up.
const STALL: Duration = Duration::from_secs(30);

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

    /// Gets an address with these headers over a connection of its own and returns the answer.
    pub fn get(&self, url: &Url, headers: &[(String, String)]) -> io::Result<Response> {
        let named = |error: io::Error| io::Error::new(error.kind(), format!("{url}: {error}"));
        let headers: Vec<(&str, &str)> = headers.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        let request = http::request("GET", url, &headers, None);
        let address = (url.host.as_str(), url.port).to_socket_addrs().map_err(named)?.next();
        let address = address.ok_or_else(|| named(io::Error::other("the name has no address")))?;
        let mut socket = TcpStream::connect_timeout(&address, STALL).map_err(named)?;
        socket.set_read_timeout(Some(STALL)).and_then(|()| socket.set_write_timeout(Some(STALL))).map_err(named)?;
        let mut answer = Vec::new();
        if url.is_secure {
            let name = url.host.clone().try_into().map_err(|error| named(io::Error::other(error)))?;
            let mut session =
                ClientConnection::new(self.config.clone(), name).map_err(|error| named(io::Error::other(error)))?;
            let mut stream = Stream::new(&mut session, &mut socket);
            stream.write_all(&request).map_err(named)?;
            match stream.read_to_end(&mut answer) {
                // Many servers close without the TLS farewell; what came is then the answer.
                Err(error) if error.kind() == io::ErrorKind::UnexpectedEof && !answer.is_empty() => {}
                read => drop(read.map_err(named)?),
            }
        } else {
            socket.write_all(&request).map_err(named)?;
            socket.read_to_end(&mut answer).map_err(named)?;
        }
        Response::parse(&answer).map_err(|_| named(io::Error::other("the answer is no HTTP response")))
    }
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
