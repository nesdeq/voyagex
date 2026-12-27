use core::fmt;

use crate::input::Input;
use crate::session::Ending;

const SHELL: &str = "sh ";
const FETCH: &str = "fetch";
const OUTPUT: char = '|';
const TAKEN: &str = "ok";
const FAILED: &str = "failed";
const REFUSED: &str = "unknown command";

/// A line the host sends the console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// End the session.
    End(Ending),
    /// Run a command line in the device's shell and send back what it prints.
    Shell(&'a str),
    /// Feed the interface an input, as the panel or a key would.
    Input(Input),
    /// Start an edition's fetch.
    Fetch,
}

impl<'a> Request<'a> {
    pub fn parse(line: &'a str) -> Option<Self> {
        let line = line.trim();
        let ending = Ending::ALL.into_iter().find(|ending| verb(*ending) == line);
        let shell = || line.strip_prefix(SHELL).map(Self::Shell);
        let fetch = || (line == FETCH).then_some(Self::Fetch);
        ending.map(Self::End).or_else(shell).or_else(fetch).or_else(|| Input::parse(line).map(Self::Input))
    }
}

impl fmt::Display for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::End(ending) => f.write_str(verb(*ending)),
            Self::Shell(command) => write!(f, "{SHELL}{command}"),
            Self::Input(input) => input.fmt(f),
            Self::Fetch => f.write_str(FETCH),
        }
    }
}

fn verb(ending: Ending) -> &'static str {
    match ending {
        Ending::Restart => "restart",
        Ending::Reboot => "reboot",
        Ending::Poweroff => "poweroff",
        Ending::Stock => "stock",
    }
}

/// A line the console answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply<'a> {
    /// A line a shell command printed; any number of them come before the verdict.
    Output(&'a str),
    /// The line that ends the answer to a request.
    Verdict(Verdict),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The request is done, a shell command with status 0.
    Taken,
    /// The shell command ended with this status; with none a signal ended it, or it did not start.
    Failed(Option<i32>),
    /// The line was no request.
    Refused,
}

impl Verdict {
    /// The verdict on a shell command by its exit status.
    pub fn of_status(status: Option<i32>) -> Self {
        match status {
            Some(0) => Self::Taken,
            status => Self::Failed(status),
        }
    }
}

impl<'a> Reply<'a> {
    pub fn parse(line: &'a str) -> Option<Self> {
        let failed = |status: &str| match status.trim() {
            "" => Some(None),
            status => status.parse().ok().map(Some),
        };
        match line.strip_prefix(OUTPUT) {
            Some(printed) => Some(Self::Output(printed)),
            None if line == TAKEN => Some(Self::Verdict(Verdict::Taken)),
            None if line == REFUSED => Some(Self::Verdict(Verdict::Refused)),
            None => line.strip_prefix(FAILED).and_then(failed).map(|status| Self::Verdict(Verdict::Failed(status))),
        }
    }
}

impl fmt::Display for Reply<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(printed) => write!(f, "{OUTPUT}{printed}"),
            Self::Verdict(Verdict::Taken) => f.write_str(TAKEN),
            Self::Verdict(Verdict::Failed(Some(status))) => write!(f, "{FAILED} {status}"),
            Self::Verdict(Verdict::Failed(None)) => f.write_str(FAILED),
            Self::Verdict(Verdict::Refused) => f.write_str(REFUSED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::keys::Key;

    #[test]
    fn request_round_trip() {
        let requests = [
            (Request::End(Ending::Restart), "restart"),
            (Request::End(Ending::Reboot), "reboot"),
            (Request::End(Ending::Poweroff), "poweroff"),
            (Request::End(Ending::Stock), "stock"),
            (Request::Shell("cat /proc/version"), "sh cat /proc/version"),
            (Request::Input(Input::Key(Key::Power)), "key power"),
            (Request::Fetch, "fetch"),
        ];
        for (request, line) in requests {
            assert_eq!(request.to_string(), line, "the line start.sh's rescue reads too");
            assert_eq!(Request::parse(line), Some(request), "a line reads back as what wrote it");
        }
    }

    #[test]
    fn lines_that_are_no_request() {
        assert_eq!(
            Request::parse(" restart\r"),
            Some(Request::End(Ending::Restart)),
            "a terminal's line end is no part"
        );
        assert_eq!(Request::parse("sh"), None, "a shell request names a command");
        assert_eq!(Request::parse("halt"), None, "another word is refused");
        assert_eq!(Request::parse(""), None, "an empty line is refused");
    }

    #[test]
    fn reply_round_trip() {
        let replies = [
            (Reply::Output("ok"), "|ok"),
            (Reply::Output(""), "|"),
            (Reply::Verdict(Verdict::Taken), "ok"),
            (Reply::Verdict(Verdict::Failed(Some(127))), "failed 127"),
            (Reply::Verdict(Verdict::Failed(None)), "failed"),
            (Reply::Verdict(Verdict::Refused), "unknown command"),
        ];
        for (reply, line) in replies {
            assert_eq!(reply.to_string(), line, "the line start.sh's rescue writes too");
            assert_eq!(Reply::parse(line), Some(reply), "a line reads back as what wrote it");
        }
        assert_eq!(Reply::parse("failed soon"), None, "a status is a number");
        assert_eq!(Reply::parse("noise"), None, "any other line is no reply");
    }

    #[test]
    fn verdict_of_a_status() {
        assert_eq!(Verdict::of_status(Some(0)), Verdict::Taken, "status 0 is a command that succeeded");
        assert_eq!(Verdict::of_status(Some(2)), Verdict::Failed(Some(2)), "another status is told");
        assert_eq!(Verdict::of_status(None), Verdict::Failed(None), "a signal leaves no status");
    }
}
