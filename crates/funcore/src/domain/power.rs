/// The seconds without an input after which the Kindle sleeps: the idle time of Amazon's own power daemon.
pub const IDLE_SECONDS: u64 = 600;
/// The time of day, hours and minutes on the zone's clocks, the edition is fetched at.
pub const EDITION: (i64, i64) = (6, 30);
/// The frontlight's level after a boot, of 4095.
pub const BOOT_LIGHT: u16 = 512;
/// The CPU governor Amazon's own configuration names.
pub const GOVERNOR: &str = "ondemand";

/// The limits of Amazon's boot, below which the Kindle does not run.
const LEAST_PERCENT: u32 = 4;
const LEAST_MILLIVOLTS: u32 = 3460;

/// What the battery and the charger report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    pub percent: u32,
    pub millivolts: u32,
    pub is_cabled: bool,
}

impl Supply {
    /// Reads the battery's `uevent` file and the charger's `connected` file.
    pub fn parse(battery: &str, cable: &str) -> Option<Self> {
        let field = |name: &str| {
            let (_, value) = battery.lines().filter_map(|line| line.split_once('=')).find(|(key, _)| *key == name)?;
            value.trim().parse().ok()
        };
        Some(Self {
            percent: field("POWER_SUPPLY_CAPACITY")?,
            millivolts: field("POWER_SUPPLY_VOLTAGE_NOW")?,
            is_cabled: cable.trim() == "1",
        })
    }

    /// Whether the battery is too low to go on and nothing charges it.
    pub fn is_spent(&self) -> bool {
        !self.is_cabled && (self.percent < LEAST_PERCENT || self.millivolts < LEAST_MILLIVOLTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BATTERY: &str = "POWER_SUPPLY_NAME=max77696-battery\nPOWER_SUPPLY_STATUS=Full\nPOWER_SUPPLY_VOLTAGE_NOW=4318\nPOWER_SUPPLY_VOLTAGE_AVG=4319\nPOWER_SUPPLY_CAPACITY=99\n";

    #[test]
    fn supply_of_the_kindle_files() {
        let supply = Supply::parse(BATTERY, "1\n").expect("the files as the Kindle writes them");
        assert_eq!(supply, Supply { percent: 99, millivolts: 4318, is_cabled: true }, "each value from its line");
        assert_eq!(Supply::parse("POWER_SUPPLY_CAPACITY=99\n", "0\n"), None, "a file without the voltage is not read");
    }

    #[test]
    fn spent_below_the_limits_of_the_boot() {
        let full = Supply { percent: 99, millivolts: 4318, is_cabled: false };
        assert!(!full.is_spent(), "a full battery");
        assert!(!Supply { percent: 4, millivolts: 3460, ..full }.is_spent(), "at the limits it still runs");
        assert!(Supply { percent: 3, ..full }.is_spent(), "below 4 percent");
        assert!(Supply { millivolts: 3459, ..full }.is_spent(), "below 3460 mV");
        assert!(!Supply { percent: 0, is_cabled: true, ..full }.is_spent(), "on the cable it charges");
    }
}
