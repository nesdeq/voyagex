use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{env, mem, thread};

use voyagex_funcore::console::{Reply, Request, Verdict};

const DEVICES: &str = "/dev";
/// The names macOS and Linux give a CDC ACM serial port.
const NAMES: [&str; 2] = ["cu.usbmodem", "ttyACM"];
/// Names the port where more than one is plugged in.
const PORT_VARIABLE: &str = "VX_PORT";
/// How long a probe waits for its answer before the next one is sent.
const PROBE_WAIT: Duration = Duration::from_secs(1);

/// What the console answered a request with.
pub struct Answer {
    pub printed: Vec<String>,
    pub verdict: Verdict,
}

/// The Kindle's console on its USB serial port.
pub struct Port {
    file: File,
    received: Vec<u8>,
}

impl Port {
    /// Opens the one console that is plugged in, or the one `VX_PORT` names.
    pub fn open() -> io::Result<Self> {
        let path = match env::var_os(PORT_VARIABLE) {
            Some(path) => PathBuf::from(path),
            None => {
                let mut ports: Vec<PathBuf> = fs::read_dir(DEVICES)?
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .filter(|path| {
                        let name = path.file_name().unwrap_or_default().as_encoded_bytes();
                        NAMES.iter().any(|prefix| name.starts_with(prefix.as_bytes()))
                    })
                    .collect();
                match (ports.pop(), ports.is_empty()) {
                    (Some(port), true) => port,
                    (None, _) => {
                        return Err(io::Error::other("no console: is the Kindle plugged in and running voyagex?"));
                    }
                    (Some(_), false) => {
                        return Err(io::Error::other(format!("several serial ports: name one in {PORT_VARIABLE}")));
                    }
                }
            }
        };
        let file = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY).open(&path)?;
        // SAFETY: all zeroes is a `termios`, and the three calls only read or fill the one handed to them.
        let status = unsafe {
            let mut settings: libc::termios = mem::zeroed();
            match libc::tcgetattr(file.as_raw_fd(), &mut settings) {
                0 => {
                    libc::cfmakeraw(&mut settings);
                    libc::tcsetattr(file.as_raw_fd(), libc::TCSANOW, &settings)
                }
                status => status,
            }
        };
        match status {
            0 => Ok(Self { file, received: Vec::new() }),
            _ => Err(io::Error::last_os_error()),
        }
    }

    /// Waits until a console is plugged in and its session answers, as after a reboot.
    pub fn wait() -> Self {
        loop {
            if let Ok(mut port) = Self::open()
                && port.wait_ready().is_ok()
            {
                return port;
            }
            thread::sleep(PROBE_WAIT);
        }
    }

    /// Sends the request and waits for its answer.
    pub fn ask(&mut self, request: &Request) -> io::Result<Answer> {
        self.send(request)?;
        self.answer(None)?.ok_or_else(|| io::Error::other("the console closed"))
    }

    /// Runs a command line in the Kindle's shell and returns what it printed, or fails with it.
    pub fn shell(&mut self, command: &str) -> io::Result<Vec<String>> {
        let answer = self.ask(&Request::Shell(command))?;
        match answer.verdict {
            Verdict::Taken => Ok(answer.printed),
            verdict => Err(io::Error::other(format!("{verdict:?}: {}", answer.printed.join("\n")))),
        }
    }

    /// Waits until a session answers, as after a restart, when requests sent too early are lost.
    pub fn wait_ready(&mut self) -> io::Result<()> {
        let mut probe = 0u32;
        loop {
            let token = format!("ready{probe}");
            while self.read_within(Some(Duration::ZERO))? {}
            self.received.clear();
            self.send(&Request::Shell(&format!("echo {token}")))?;
            if self.answer(Some(PROBE_WAIT))?.is_some_and(|answer| answer.printed == [token]) {
                return Ok(());
            }
            probe = probe.wrapping_add(1);
        }
    }

    fn send(&mut self, request: &Request) -> io::Result<()> {
        self.file.write_all(format!("{request}\n").as_bytes())
    }

    /// Reads lines up to a verdict, or gives up once `wait` has passed with none.
    fn answer(&mut self, wait: Option<Duration>) -> io::Result<Option<Answer>> {
        let deadline = wait.map(|wait| Instant::now() + wait);
        let mut printed = Vec::new();
        loop {
            while let Some(end) = self.received.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.received.drain(..=end).collect();
                match Reply::parse(&String::from_utf8_lossy(&line[..end])) {
                    Some(Reply::Output(text)) => printed.push(text.to_owned()),
                    Some(Reply::Verdict(verdict)) => return Ok(Some(Answer { printed, verdict })),
                    None => {}
                }
            }
            let left = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
            if left.is_some_and(|left| left.is_zero()) || !self.read_within(left)? {
                return Ok(None);
            }
        }
    }

    /// Reads what the port has into `received`, waiting at most `wait` for it, and tells whether anything came.
    fn read_within(&mut self, wait: Option<Duration>) -> io::Result<bool> {
        let mut poll = libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let wait_ms = wait.map_or(-1, |wait| wait.as_millis().try_into().unwrap_or(i32::MAX));
        // SAFETY: `poll` is one valid pollfd for the call to fill.
        match unsafe { libc::poll(&mut poll, 1, wait_ms) } {
            -1 => Err(io::Error::last_os_error()),
            0 => Ok(false),
            _ => {
                let mut chunk = [0; 4096];
                let count = self.file.read(&mut chunk)?;
                self.received.extend_from_slice(&chunk[..count]);
                Ok(count > 0)
            }
        }
    }
}
