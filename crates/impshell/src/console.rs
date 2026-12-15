use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::{mem, thread};

use voyagex_funcore::console::{Reply, Request, Verdict};

use crate::{Message, sys};

const DEVICE: &str = "/dev/ttyGS0";
const SHELL: &str = "/bin/sh";
/// Sends what the command writes as errors the way of what it prints.
const SHELL_PRELUDE: &str = "exec 2>&1\n";

/// Starts the thread that answers the requests the USB serial port receives.
pub fn start(messages: Sender<Message>) -> io::Result<()> {
    let mut port = open()?;
    thread::Builder::new().name("console".into()).spawn(move || {
        while serve(port, &messages) {
            port = match open() {
                Ok(port) => port,
                Err(error) => return eprintln!("{error}"),
            };
        }
    })?;
    Ok(())
}

fn open() -> io::Result<File> {
    let path = Path::new(DEVICE);
    let port = OpenOptions::new().read(true).write(true).open(path).map_err(sys::at(path))?;
    // SAFETY: all zeroes is a `termios`, and the three calls only read or fill the one handed to them.
    let status = unsafe {
        let mut settings: libc::termios = mem::zeroed();
        match libc::tcgetattr(port.as_raw_fd(), &mut settings) {
            0 => {
                libc::cfmakeraw(&mut settings);
                libc::tcsetattr(port.as_raw_fd(), libc::TCSANOW, &settings)
            }
            status => status,
        }
    };
    match status {
        0 => Ok(port),
        _ => Err(sys::at(path)(io::Error::last_os_error())),
    }
}

/// Answers the port's lines until its host leaves, which hangs the port up, and tells whether the console goes on.
fn serve(port: File, messages: &Sender<Message>) -> bool {
    for line in BufReader::new(&port).lines() {
        let Ok(line) = line else { return true };
        let mut replies = BufWriter::new(&port);
        let request = Request::parse(&line);
        let written = match request {
            Some(Request::End(_) | Request::Input(_) | Request::Fetch) => {
                writeln!(replies, "{}", Reply::Verdict(Verdict::Taken))
            }
            Some(Request::Shell(command)) => run(command, &mut replies),
            None => writeln!(replies, "{}", Reply::Verdict(Verdict::Refused)),
        };
        let sent = written.and_then(|()| replies.flush());
        let message = match request {
            Some(Request::End(ending)) => Message::End(ending),
            Some(Request::Input(input)) => Message::Input(input),
            Some(Request::Fetch) => Message::Fetch,
            Some(Request::Shell(_)) | None => Message::Request,
        };
        // A session that is ending answers nothing more: its answer would be taken for the next session's.
        if messages.send(message).is_err() || matches!(request, Some(Request::End(_))) {
            return false;
        }
        if sent.is_err() {
            return true;
        }
    }
    true
}

/// Runs the command line in the shell and writes what it printed, then how it ended.
fn run(command: &str, replies: &mut impl Write) -> io::Result<()> {
    let script = [SHELL_PRELUDE, command].concat();
    let output = Command::new(SHELL).arg("-c").arg(script).stdin(Stdio::null()).stderr(Stdio::inherit()).output()?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        writeln!(replies, "{}", Reply::Output(line))?;
    }
    writeln!(replies, "{}", Reply::Verdict(Verdict::of_status(output.status.code())))
}
