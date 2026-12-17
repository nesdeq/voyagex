use alloc::format;
use alloc::vec;
use alloc::vec::Vec;

use crate::domain::job::Job;
use crate::domain::work::{Made, Outcome, Step, Work};
use crate::net::wpa::{self, Network};

const NO_WIFI: &str = "Wi-Fi did not come up.";
const REFUSED: &str = "The network did not take the Kindle in.";

/// A look for the networks in reach.
pub struct Scan;

impl Work for Scan {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        let found = match outcome {
            Outcome::Begun => return vec![Step::Log("scan begins".into()), Step::Scan],
            Outcome::Scanned(Some(results)) => Ok(wpa::seen(results)),
            _ => Err(NO_WIFI.into()),
        };
        let count = found.as_ref().map_or(0, Vec::len);
        vec![Step::Log(format!("scan ends: {count} networks")), Step::Over(Job::Scan, found.map(Made::Networks))]
    }
}

/// A network being tried, whether it takes the Kindle in.
pub struct Join(pub Network);

impl Work for Join {
    fn step(&mut self, outcome: Outcome) -> Vec<Step> {
        let (told, made) = match outcome {
            Outcome::Begun => return vec![Step::Log("join begins".into()), Step::Try(self.0.clone())],
            Outcome::Joined(true) => ("joined", Ok(Made::Nothing)),
            _ => ("not joined", Err(REFUSED.into())),
        };
        vec![Step::Log(format!("join ends: {told}")), Step::Over(Job::Join(self.0.clone()), made)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_hands_on_what_was_seen() {
        let results = "bssid / frequency / signal level / flags / ssid\n00:11:22:33:44:55\t2437\t-71\t[ESS]\tCafe\n";
        assert_eq!(Scan.step(Outcome::Begun), [Step::Log("scan begins".into()), Step::Scan]);
        let seen = Made::Networks(wpa::seen(results));
        let ended = [Step::Log("scan ends: 1 networks".into()), Step::Over(Job::Scan, Ok(seen))];
        assert_eq!(Scan.step(Outcome::Scanned(Some(results))), ended);
        let failed = Step::Over(Job::Scan, Err(NO_WIFI.into()));
        assert_eq!(Scan.step(Outcome::Scanned(None)).last(), Some(&failed), "a driver that did not come up");
    }

    #[test]
    fn join_tells_whether_the_network_took_the_kindle_in() {
        let cafe = Network { ssid: "Cafe".into(), passphrase: "correct horse".into() };
        let mut join = Join(cafe.clone());
        assert_eq!(join.step(Outcome::Begun).last(), Some(&Step::Try(cafe.clone())), "this network and no other");
        for (is_joined, ended) in [(true, Ok(Made::Nothing)), (false, Err(REFUSED.into()))] {
            assert_eq!(join.step(Outcome::Joined(is_joined)).last(), Some(&Step::Over(Job::Join(cafe.clone()), ended)));
        }
    }
}
