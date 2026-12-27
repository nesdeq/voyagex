use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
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
        let mut answer = |verdict| writeln!(replies, "{}", Reply::Verdict(verdict));
        // How the answer was written, and what the main loop is handed once it is sent.
        let (written, message) = match Request::parse(&line) {
            Some(Request::Input(input)) => {
                let (taken, held) = mpsc::channel::<()>();
                if messages.send(Message::Input(input, taken)).is_err() {
                    return false;
                }
                // The input is answered once the interface has taken it and let go of its end, with what it changed shown.
                let _ = held.recv();
                (answer(Verdict::Taken), None)
            }
            Some(Request::Shell(command)) => (run(command, &mut replies), Some(Message::Request)),
            Some(Request::Fetch) => (answer(Verdict::Taken), Some(Message::Fetch)),
            Some(Request::End(ending)) => (answer(Verdict::Taken), Some(Message::End(ending))),
            None => (answer(Verdict::Refused), Some(Message::Request)),
        };
        let sent = written.and_then(|()| replies.flush());
        // A session that is ending answers nothing more: its answer would be taken for the next session's.
        let is_over = matches!(message, Some(Message::End(_)));
        let is_gone = message.is_some_and(|message| messages.send(message).is_err());
        if is_gone || is_over {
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
    let output = Command::new(SHELL).arg("-c").arg(script).stdin(Stdio::null()).stderr(Stdio::inherit()).output();
    let ended = sys::report(output.map_err(sys::named(SHELL))).map(|output| (output.stdout, output.status.code()));
    let (printed, status) = ended.unwrap_or_default();
    for line in String::from_utf8_lossy(&printed).lines() {
        writeln!(replies, "{}", Reply::Output(line))?;
    }
    writeln!(replies, "{}", Reply::Verdict(Verdict::of_status(status)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{ErrorKind, Read};
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::Receiver;
    use std::thread::JoinHandle;
    use voyagex_funcore::session::Ending;

    /// The host's end of a port that is served, with what the main loop is handed and whether the console goes on.
    fn served() -> (UnixStream, Receiver<Message>, JoinHandle<bool>) {
        let (host, port) = UnixStream::pair().expect("a pair of sockets");
        let (sender, messages) = mpsc::channel();
        let console = thread::spawn(move || serve(File::from(OwnedFd::from(port)), &sender));
        (host, messages, console)
    }

    fn answer(host: &UnixStream, lines: usize) -> Vec<String> {
        BufReader::new(host).lines().take(lines).map(|line| line.expect("a line")).collect()
    }

    #[test]
    fn requests_are_answered_and_handed_on() {
        let (mut host, messages, console) = served();
        let mut ask = |line: &str, lines: usize| {
            writeln!(host, "{line}").expect("a request is sent");
            (answer(&host, lines), messages.recv().expect("a message"))
        };
        assert!(matches!(ask("fetch", 1), (told, Message::Fetch) if told == ["ok"]));
        assert!(
            matches!(ask("sh echo one; echo two >&2; exit 3", 3), (told, Message::Request) if told == ["|one", "|two", "failed 3"])
        );
        let strange = ask("sh printf 'a\\377b\\n'", 2);
        assert!(matches!(strange, (told, Message::Request) if told == ["|a\u{FFFD}b", "ok"]), "a byte that is no text");
        let unrun = ask("sh a\0b", 1);
        assert!(
            matches!(unrun, (told, Message::Request) if told == ["failed"]),
            "a command that no shell can be given"
        );
        assert!(matches!(ask("halt", 1), (told, Message::Request) if told == ["unknown command"]));
        drop(host);
        assert!(console.join().expect("the console ends"), "a host that leaves may come again");
    }

    #[test]
    fn input_is_answered_once_it_is_taken() {
        let (mut host, messages, _console) = served();
        writeln!(host, "tap 1 2").expect("a request is sent");
        let Ok(Message::Input(_, taken)) = messages.recv() else { panic!("an input") };
        host.set_nonblocking(true).expect("a socket that does not wait");
        assert_eq!(host.read(&mut [0; 8]).expect_err("no answer yet").kind(), ErrorKind::WouldBlock);
        host.set_nonblocking(false).expect("a socket that waits");
        drop(taken);
        assert_eq!(answer(&host, 1), ["ok"]);
    }

    #[test]
    fn nothing_is_answered_after_the_end() {
        let (mut host, messages, console) = served();
        write!(host, "restart\nfetch\n").expect("two requests are sent");
        assert!(!console.join().expect("the console ends"));
        assert!(matches!(messages.recv(), Ok(Message::End(Ending::Restart))));
        let mut told = String::new();
        host.read_to_string(&mut told).expect("what the port was sent");
        assert_eq!((told.as_str(), messages.try_iter().count()), ("ok\n", 0));
    }
}
