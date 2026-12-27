use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{fs, io, process, thread};

use voyagex_funcore::net::dhcp;
use voyagex_funcore::net::wpa::{self, Network};
use voyagex_funcore::session;

use crate::sys;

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
/// The time Amazon's board code gives the slot to power down. The kernel probes the empty slot for a third of a second after an unload and after a suspend, and a load that meets that fails or hangs.
const SETTLE: Duration = Duration::from_secs(1);
/// When the kernel last began to probe the slot.
static PROBED: Mutex<Option<Instant>> = Mutex::new(None);

/// Notes that the kernel begins to probe the slot now.
pub fn probed() {
    *PROBED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// Waits until the slot has settled since it was last probed, which may be just now where the session does not know.
fn settle() {
    let probed = *PROBED.lock().unwrap_or_else(PoisonError::into_inner);
    thread::sleep(probed.map_or(SETTLE, |at| SETTLE.saturating_sub(at.elapsed())));
}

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

/// The supplicant's control socket, under a name of its own that the supplicant answers to.
struct Control {
    socket: UnixDatagram,
    name: String,
}

impl Control {
    /// Loads the driver, starts the supplicant with these networks and has it tell of its events.
    fn open(networks: &[Network]) -> io::Result<Self> {
        // A session that ended beside its work has left the supplicant running, which would refuse another.
        if Path::new(ADDRESS).exists() {
            leave();
        }
        settle();
        sys::run("modprobe", &[&[MODULE], &MODULE_ARGUMENTS[..]].concat())?;
        let is_ready = || fs::read_to_string(ADDRESS).is_ok_and(|address| wpa::is_ready(&address));
        wait_for("the Wi-Fi driver", DRIVER_WAIT, is_ready)?;
        fs::write(CONFIG, wpa::config(networks)).map_err(sys::at(Path::new(CONFIG)))?;
        sys::run(SUPPLICANT, &["-B", "-i", INTERFACE, "-D", DRIVER, "-c", CONFIG])?;

        let name = format!("/var/run/voyagex-wpa-{}", process::id());
        let _ = fs::remove_file(&name);
        let socket = UnixDatagram::bind(&name).map_err(sys::at(Path::new(&name)))?;
        let control = Self { socket, name };
        let remote = Path::new(wpa::CONTROL).join(INTERFACE);
        wait_for("the supplicant's socket", LINK_WAIT, || control.socket.connect(&remote).is_ok())?;
        control.ask(wpa::ATTACH)?;
        Ok(control)
    }

    /// Takes the supplicant's messages until one is as wanted and returns it, and fails with what did not come once the wait is over.
    fn message(&self, what: &str, is_wanted: impl Fn(&str) -> bool) -> io::Result<String> {
        let deadline = Instant::now() + LINK_WAIT;
        let mut bytes = [0; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, what));
            }
            self.socket.set_read_timeout(Some(left))?;
            let Ok(length) = self.socket.recv(&mut bytes) else { continue };
            let message = String::from_utf8_lossy(&bytes[..length]);
            if is_wanted(&message) {
                return Ok(message.into_owned());
            }
        }
    }

    /// Sends a request and returns the reply to it.
    fn ask(&self, request: &str) -> io::Result<String> {
        self.socket.send(request.as_bytes())?;
        self.message("the supplicant did not reply", wpa::is_reply)
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.name);
    }
}

/// Joins one of the networks that is in range and takes a lease; returns the address.
pub fn join(networks: &[Network]) -> io::Result<String> {
    if !networks.iter().any(Network::can_be_joined) {
        return Err(io::Error::other("no network is known that can be joined"));
    }
    Control::open(networks)?.message("no network took the Kindle in", wpa::is_joined)?;

    let script = Path::new(session::HOME).join(session::DHCP);
    fs::copy(&script, DHCP_SCRIPT).map_err(sys::at(&script))?;
    let printed = sys::run(DHCP_CLIENT, &["-i", INTERFACE, "-s", DHCP_SCRIPT, "-n", "-q", "-f"])?;
    dhcp::address(&printed).map(String::from).ok_or_else(|| io::Error::other("the network gave no address"))
}

/// Looks for the networks in range and returns the supplicant's list of them, which is empty where none shows within the wait: the Kindle's supplicant tells nothing of a scan's end.
pub fn scan() -> io::Result<String> {
    let control = Control::open(&[])?;
    let deadline = Instant::now() + LINK_WAIT;
    control.ask(wpa::SCAN)?;
    loop {
        let list = control.ask(wpa::SCAN_RESULTS)?;
        if !wpa::seen(&list).is_empty() || Instant::now() >= deadline {
            return Ok(list);
        }
        thread::sleep(POLL);
    }
}

/// Lets go of the network, unloads the driver and waits for the slot to settle; an interface that never came up has nothing to let go of.
pub fn leave() {
    if Path::new(ADDRESS).exists() {
        sys::report(sys::run("killall", &[SUPPLICANT]));
        sys::report(sys::run("ifconfig", &[INTERFACE, "down"]));
    }
    sys::report(sys::run("modprobe", &["-r", MODULE]));
    probed();
    settle();
}
