use alloc::string::String;
use alloc::vec::Vec;

use crate::domain::edition::Order;
use crate::domain::job::Job;

/// What the interface has asked of the network.
#[derive(Default)]
pub struct Jobs {
    /// What runs, what was asked for last at the end.
    pub running: Vec<Job>,
    /// What was given up and is not told to be over yet.
    stopped: Vec<Job>,
    /// What failed when it last ran, each with why.
    pub failed: Vec<(Job, String)>,
    /// Whether the network may be in use: from the first piece of work until the shell tells that it is quiet.
    pub is_online: bool,
}

impl Jobs {
    /// Notes that a job starts, of which nothing is told any more from before; false where it runs already.
    pub fn start(&mut self, job: &Job) -> bool {
        if self.running.iter().any(|running| running.replaces(job)) {
            return false;
        }
        self.failed.retain(|(failed, _)| !failed.replaces(job));
        self.running.push(job.clone());
        self.is_online = true;
        true
    }

    /// Notes that an order is given up, whose end the shell tells all the same.
    pub fn stop(&mut self, order: &Order) {
        let is_it = |job: &mut Job| matches!(job, Job::Fetch(running) if running == order);
        self.stopped.extend(self.running.extract_if(.., is_it));
    }

    /// Notes that a job is over, and why where it failed; one that was given up is over without a word.
    pub fn end(&mut self, job: &Job, why: Option<&str>) {
        if let Some(at) = self.stopped.iter().position(|stopped| stopped == job) {
            self.stopped.remove(at);
            return;
        }
        self.running.retain(|running| running != job);
        self.failed.retain(|(failed, _)| !failed.replaces(job));
        self.failed.extend(why.map(|why| (job.clone(), why.into())));
    }

    /// Notes that the network is quiet, which it is not for work that was asked for since and is not over yet.
    pub fn quiet(&mut self) {
        self.is_online = !(self.running.is_empty() && self.stopped.is_empty());
    }

    /// The orders for the lists of these addresses.
    pub fn lists(&self, is_meant: impl Fn(&str) -> bool) -> Vec<Order> {
        let order = |job: &Job| match job {
            Job::Fetch(order) if order.list().is_some_and(&is_meant) => Some(order.clone()),
            _ => None,
        };
        self.running.iter().filter_map(order).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_runs_once_and_is_told_of_until_it_runs_again() {
        let (mut jobs, edition) = (Jobs::default(), Job::Fetch(Order::Edition));
        assert!(jobs.start(&edition) && !jobs.start(&edition) && jobs.start(&Job::Scan));
        jobs.end(&Job::Scan, Some("Nothing in reach."));
        assert_eq!((jobs.running.len(), jobs.failed.len()), (1, 1));
        assert!(jobs.start(&Job::Scan) && jobs.failed.is_empty());
        jobs.end(&Job::Scan, None);
        jobs.quiet();
        assert!(jobs.is_online, "the edition still runs");
        jobs.stop(&Order::Edition);
        jobs.quiet();
        assert!(jobs.is_online && jobs.running.is_empty(), "what was given up is not over yet");
        assert!(jobs.start(&edition), "but can be asked for again");
        jobs.end(&edition, Some("Nothing in reach."));
        assert_eq!((jobs.running.len(), jobs.failed.len()), (1, 0), "the first end is that of what was given up");
        jobs.end(&edition, None);
        jobs.quiet();
        assert!(!jobs.is_online && jobs.running.is_empty());
    }

    #[test]
    fn lists_by_their_addresses() {
        let list = |url: &str| Order::List { url: url.into(), is_new: true };
        let mut jobs = Jobs::default();
        for order in [Order::Edition, list("https://tetw.org/a"), list("https://tetw.org/b")] {
            jobs.start(&Job::Fetch(order));
        }
        assert_eq!(jobs.lists(|url| url.ends_with('b')), [list("https://tetw.org/b")]);
        assert_eq!(jobs.lists(|_| true).len(), 2, "and no other order");
    }
}
