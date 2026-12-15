use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::domain::work::{Outcome, Step, Work};
use crate::net::wpa::{self, Network};

const NO_WIFI: &str = "Wi-Fi did not come up.";
const REFUSED: &str = "The network did not take the Kindle in.";

/// A look for the networks in reach: a state machine that asks for one effect at a time.
#[derive(Default)]
pub struct Scan {
    /// The supplicant's list, once it came.
    results: Option<String>,
}

impl Work for Scan {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Begun => vec![Step::Log("scan begins".into()), Step::Scan],
            Outcome::Scanned(results) => {
                self.results = results.map(String::from);
                vec![Step::Leave]
            }
            Outcome::Left { .. } => {
                let found = self.results.take().ok_or_else(|| String::from(NO_WIFI));
                let count = found.as_ref().map_or(0, |results| wpa::seen(results).len());
                vec![Step::Log(format!("scan ends: {count} networks")), Step::Done(found)]
            }
            _ => vec![Step::Leave],
        }
    }
}

/// A network being tried, whether it takes the Kindle in: a state machine that asks for one effect at a time.
pub struct Join {
    network: Network,
    is_joined: bool,
}

impl Join {
    pub fn new(network: Network) -> Self {
        Self { network, is_joined: false }
    }
}

impl Work for Join {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        match outcome {
            Outcome::Begun => vec![Step::Log("join begins".into()), Step::Try(self.network.clone())],
            Outcome::Joined(is_joined) => {
                self.is_joined = is_joined;
                vec![Step::Leave]
            }
            Outcome::Left { .. } => {
                let (told, made) = match self.is_joined {
                    true => ("joined", Ok(String::new())),
                    false => ("not joined", Err(REFUSED.into())),
                };
                vec![Step::Log(format!("join ends: {told}")), Step::Done(made)]
            }
            _ => vec![Step::Leave],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Outcome = Outcome::Left { now: 0 };

    #[test]
    fn scan_hands_on_what_was_seen() {
        let results = "bssid / frequency / signal level / flags / ssid\n00:11:22:33:44:55\t2437\t-71\t[ESS]\tCafe\n";
        let mut scan = Scan::default();
        assert_eq!(scan.step(Outcome::Begun), [Step::Log("scan begins".into()), Step::Scan]);
        assert_eq!(scan.step(Outcome::Scanned(Some(results))), [Step::Leave]);
        let ended = [Step::Log("scan ends: 1 networks".into()), Step::Done(Ok(results.into()))];
        assert_eq!(scan.step(LEFT), ended);
        let mut scan = Scan::default();
        scan.step(Outcome::Scanned(None));
        assert_eq!(scan.step(LEFT).last(), Some(&Step::Done(Err(NO_WIFI.into()))), "a driver that did not come up");
    }

    #[test]
    fn join_tells_whether_the_network_took_the_kindle_in() {
        let cafe = Network { ssid: "Cafe".into(), passphrase: "correct horse".into() };
        for (is_joined, ended) in [(true, Ok(String::new())), (false, Err(REFUSED.into()))] {
            let mut join = Join::new(cafe.clone());
            assert_eq!(join.step(Outcome::Begun).last(), Some(&Step::Try(cafe.clone())), "this network and no other");
            assert_eq!(join.step(Outcome::Joined(is_joined)), [Step::Leave]);
            assert_eq!(join.step(LEFT).last(), Some(&Step::Done(ended)));
        }
    }
}
