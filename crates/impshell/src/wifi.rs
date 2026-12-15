use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io, process, thread};

use voyagex_funcore::net::dhcp;
use voyagex_funcore::net::wpa::{self, Event};
use voyagex_funcore::session;

use crate::{storage, sys};

const INTERFACE: &str = "wlan0";
const ADDRESS: &str = "/sys/class/net/wlan0/address";
/// The module and the arguments Amazon's own job loads it with.
const MODULE: &str = "ath6kl_sdio";
const MODULE_ARGUMENTS: [&str; 3] = [
    "recovery_enable=1",
    "suspend_mode=1",
    "board_data_file=/opt/ar6k/target/AR6003/hw2.1.1/bin/AR6003_wfo_calfile.bin",
];
const SUPPLICANT: &str = "wpa_supplicant";
const DRIVER: &str = "nl80211";
const CONFIG: &str = "/var/run/voyagex-wpa.conf";
const DHCP_CLIENT: &str = "udhcpc";
/// The script the DHCP client runs: a copy in memory, for the userstore runs nothing.
const DHCP_SCRIPT: &str = "/var/tmp/voyagex-dhcp.sh";
const POLL: Duration = Duration::from_millis(100);
/// How long Amazon's own job waits for the driver: ten tries two seconds apart.
const DRIVER_WAIT: Duration = Duration::from_secs(20);
/// Two rounds of the supplicant's scan (5 s) and authentication (10 s).
const LINK_WAIT: Duration = Duration::from_secs(30);
/// The time Amazon's board code gives the slot to power down: the kernel still probes the emptied slot when an unload returns, and a load must not meet that.
const SETTLE: Duration = Duration::from_secs(1);

/// Waits until a check holds, looking every `POLL`, and fails with what was waited for once the wait is over.
fn wait_for(what: &str, wait: Duration, mut holds: impl FnMut() -> bool) -> io::Result<()> {
    let deadline = Instant::now() + wait;
    while !holds() {
        if Instant::now() >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{what}: not within {} s", wait.as_secs())));
        }
        thread::sleep(POLL);
    }
    Ok(())
}

/// Loads the driver, joins a known network that is in range and takes a lease; returns the address.
pub fn join() -> io::Result<String> {
    let networks = wpa::networks(&storage::text(wpa::SECRETS)?);
    if networks.is_empty() {
        return Err(io::Error::other("no network is known: add one with vx wifi add"));
    }
    sys::run("modprobe", &[&[MODULE], &MODULE_ARGUMENTS[..]].concat())?;
    let is_ready = || fs::read_to_string(ADDRESS).is_ok_and(|address| wpa::is_ready(&address));
    wait_for("the Wi-Fi driver", DRIVER_WAIT, is_ready)?;
    fs::write(CONFIG, wpa::config(&networks)).map_err(sys::at(Path::new(CONFIG)))?;
    sys::run(SUPPLICANT, &["-B", "-i", INTERFACE, "-D", DRIVER, "-c", CONFIG])?;

    let remote = Path::new(wpa::CONTROL).join(INTERFACE);
    let local = format!("/var/run/voyagex-wpa-{}", process::id());
    let _ = fs::remove_file(&local);
    let control = UnixDatagram::bind(&local).map_err(sys::at(Path::new(&local)))?;
    let joined = link(&control, &remote);
    let _ = fs::remove_file(&local);
    joined?;

    let script = Path::new(session::HOME).join(session::DHCP);
    fs::copy(&script, DHCP_SCRIPT).map_err(sys::at(&script))?;
    let printed = sys::run(DHCP_CLIENT, &["-i", INTERFACE, "-s", DHCP_SCRIPT, "-n", "-q", "-f"])?;
    dhcp::address(&printed).map(String::from).ok_or_else(|| io::Error::other("the network gave no address"))
}

/// Waits on the supplicant's control socket until the link to a network stands.
fn link(control: &UnixDatagram, remote: &Path) -> io::Result<()> {
    wait_for("the supplicant's socket", LINK_WAIT, || control.connect(remote).is_ok())?;
    control.send(wpa::ATTACH.as_bytes())?;
    let deadline = Instant::now() + LINK_WAIT;
    let mut message = [0; 4096];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "no known network took the Kindle in"));
        }
        control.set_read_timeout(Some(left))?;
        let Ok(length) = control.recv(&mut message) else { continue };
        match wpa::event(&String::from_utf8_lossy(&message[..length])) {
            Event::Connected => return Ok(()),
            Event::WrongKey => return Err(io::Error::other("the network refused the passphrase")),
            Event::Disconnected | Event::Scanned | Event::Other => {}
        }
    }
}

/// Lets go of the network, unloads the driver and waits for the slot to settle; an interface that never came up has nothing to let go of.
pub fn leave() {
    if Path::new(ADDRESS).exists() {
        sys::report(sys::run("killall", &[SUPPLICANT]));
        sys::report(sys::run("ifconfig", &[INTERFACE, "down"]));
    }
    sys::report(sys::run("modprobe", &["-r", MODULE]));
    thread::sleep(SETTLE);
}
