const LEASE: &str = "lease ";

/// The address `device/dhcp.sh` reports once a lease stands, in a line like `lease 192.0.2.20 192.0.2.1 192.0.2.1`.
pub fn address(printed: &str) -> Option<&str> {
    let lease = printed.lines().rev().find_map(|line| line.strip_prefix(LEASE))?;
    lease.split(' ').next().filter(|address| !address.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_line() {
        let printed = "udhcpc (v1.17.1) started\nSending discover...\nlease 192.0.2.20 192.0.2.1 192.0.2.1\n";
        assert_eq!(address(printed), Some("192.0.2.20"), "the address of the lease");
        assert_eq!(address("Sending discover...\nNo lease, failing\n"), None, "no lease, no address");
    }
}
