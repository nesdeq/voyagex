/// The version of voyagex.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The directory on the Kindle's userstore that holds the binary, its start script, its flags and its log.
pub const HOME: &str = "/mnt/base-us/voyagex";
/// The loop device under the userstore: a sync of a file ends in its memory, and only its own sync on the flash.
pub const STORE: &str = "/dev/loop/0";
/// The binary's name in `HOME`.
pub const BINARY: &str = "voyagex";
/// The start script's name in `HOME`.
pub const START: &str = "start.sh";
/// The name in `HOME` of the script the DHCP client runs.
pub const DHCP: &str = "dhcp.sh";
/// The name in `HOME` of the count `device/start.sh` keeps of the boots in a row nobody reached a session in.
pub const TRIES: &str = "tries";
/// The log's name in `HOME`.
pub const LOG: &str = "log";
/// The name in `HOME` of the directory of the strikes.
pub const FONTS: &str = "fonts";
/// The name in `HOME` of the directory of the hyphenation patterns, and the names of the patterns and of their exceptions in it.
pub const HYPHEN: &str = "hyphen";
pub const PATTERNS: &str = "hyph-en-us.pat.txt";
pub const EXCEPTIONS: &str = "hyph-en-us.hyp.txt";

/// How a session ends in order; its status tells `device/start.sh` what comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// The binary on the userstore runs anew, as after a push.
    Restart,
    Reboot,
    Poweroff,
    /// The Kindle restarts into Amazon's interface and stays with it.
    Stock,
}

impl Ending {
    pub const ALL: [Self; 4] = [Self::Restart, Self::Reboot, Self::Poweroff, Self::Stock];

    /// A status of its own for each ending, above those the shell (1, 2) and a failed Rust main (1) give by themselves.
    pub fn status(self) -> u8 {
        match self {
            Self::Restart => 3,
            Self::Reboot => 4,
            Self::Poweroff => 5,
            Self::Stock => 6,
        }
    }
}

/// Whether somebody has reached the session: its first input or console request shows that it can be left or replaced.
#[derive(Default)]
pub struct Proof {
    is_given: bool,
}

impl Proof {
    /// Notes an input or a request, and tells whether it is the session's first.
    pub fn give(&mut self) -> bool {
        !core::mem::replace(&mut self.is_given, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_stable() {
        let statuses: Vec<u8> = Ending::ALL.iter().map(|ending| ending.status()).collect();
        assert_eq!(statuses, [3, 4, 5, 6], "start.sh acts on these numbers");
    }

    #[test]
    fn proof_given_once() {
        let mut proof = Proof::default();
        assert!(proof.give(), "the first input proves the session");
        assert!(!proof.give(), "a later one proves nothing new");
    }
}
