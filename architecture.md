# Architecture

voyagex runs a Kindle Voyage as one static Rust binary on Amazon's kernel. Amazon's early boot brings the drivers up; voyagex takes the device before Amazon's interface starts and keeps it. A computer on the USB cable reaches it through a serial console and the host tool `vx`.

Device facts were read on a Voyage with firmware 5.13.6 on 2026-12-15 and from Amazon's published kernel source ([linux-3.0.35-lab126](https://github.com/katadelos/linux-3.0.35-lab126)). What was not exercised is listed under [Unverified](#unverified).

## The law

Functional core, imperative shell (Gary Bernhardt, "Boundaries", 2012).

| Layer | Location | Contains | Never contains |
|---|---|---|---|
| Kernel and Amazon's boot | the Kindle's own partitions | drivers, `/dev`, mounted filesystems, the display with its waveform loaded | anything of ours but `/etc/upstart/voyagex.conf` |
| impshell | `crates/impshell`, the `voyagex` binary | system calls, file descriptors, mappings, threads, waits; `ioctl` numbers and kernel structs; paths under `/dev`, `/sys`, `/proc` | a decision based on a value: a format, a protocol, a state machine, on-screen text |
| funcore | `crates/funcore`, `no_std`, no dependencies, no `unsafe` | every decision and format: pictures, the console's lines, a session's endings, records Linux hands over (evdev) | a system call, a file descriptor, a thread, a clock read |
| flasher | `crates/flasher`, the host tool `vx` | the serial port, file transfer, the build | a second copy of a format funcore owns |

Rules for every change:

- **A pure core.** funcore takes values and returns values, and is tested on the host.
- **Every decision in the core.** impshell branches only on the outcome of an effect it just made, or on a value funcore returned to tell it what to do. Where its next step depends on anything else, funcore returns that step as an enum and impshell matches on it, one effect per arm.
- **Every format in the core.** Console lines, file formats and log lines that report funcore's values are made by funcore. impshell's own text is a log line that names an effect and its error.
- **One home for each concept.** A new piece of code extends the module that owns its concept; no second type, parser or code path does the same job. `device/start.sh` holds two deliberate twins, each named in a comment beside it: the session statuses and the console's lines, so that the rescue works without the binary.
- **Names and comments.** Short technical names for what a thing is or does. No comment by default; one line for a why the code cannot show.

## Device

| Part | Interface | Facts |
|---|---|---|
| SoC | | i.MX 6SoloLite, one Cortex-A9 with NEON and VFPv3, 396 or 996 MHz, 512 MB RAM |
| Kernel | | `3.0.35-lab126 #2 PREEMPT` of 2021-04-08: modules without version checks, no kexec, no IPv6, no devtmpfs |
| Display | `/dev/fb0`, `mxc_epdc_fb` | 1072x1448 visible, stride 1088, one gray byte per pixel (0 is black), rotate 3. A picture shows on `MXCFB_SEND_UPDATE` (`_IOW('F', 0x2E)`, the 72-byte `mxcfb_update_data` with Amazon's two histogram waveforms); `MXCFB_WAIT_FOR_UPDATE_COMPLETE` (`_IOWR('F', 0x2F)`) returns when it is up |
| Touch | `/dev/input/event1`, `cyttsp4_mt` | multi-touch protocol B: `ABS_MT_SLOT`, `ABS_MT_TRACKING_ID`, `ABS_MT_POSITION_X` and `_Y` in display pixels, `BTN_TOUCH` |
| Page keys | `/dev/input/event2`, `fsr_keypad` | four pressure sensors, two a side, `KEY_PAGEUP` (104) and `KEY_PAGEDOWN` (109). By default the upper ones send the first and the lower ones the second; voyagex writes `2` to `/sys/bus/platform/devices/fsr_keypad.0/key_mapping`, with which the left side sends the first and the right side the second. The driver sends keys, each with a haptic click, only after `KEYPAD_IOCTL_EVENT_ENABLE` (`_IOW('B', 0x03, u32)`) on `/dev/keypad`, which impshell does at start. A squeeze also shows up as a touch within 13 px of the screen's edge |
| Power key | `/dev/input/event0`, `max77696-onkey` | `KEY_POWER` (116); wakes the Kindle from suspend, and the waking press arrives as an event. Held for 12 s (the board file's `manual_reset_time`) it restarts the Kindle whatever runs |
| Power key's lamp | `/sys/bus/platform/devices/max77696-leds.0/ctrl` (green), `max77696-leds.1` (amber) | the kernel's own: on a cable green above 95 %, below that left to the charger chip; off the cable green for 2 s at a press of the power key. A suspend cancels its going out, so voyagex writes `0` before each suspend off the cable |
| Frontlight | `/sys/class/backlight/max77696-bl/brightness` | 0 to 4095, 512 after boot |
| Battery | `/sys/class/power_supply/max77696-battery/uevent` | capacity in percent, mV, mA, temperature |
| Cable | `/sys/devices/system/wario_charger/wario_charger0/connected` | 1 while a USB cable is plugged in, 0 without |
| Suspend | `/sys/power/state` | `mem` suspends to RAM; the alarm or the power key wakes, and the waking press arrives as an event dated before the write returns. The picture stays on the panel. Off the cable every suspend is taken. On a computer's USB port the write mostly fails with `EBUSY` once the power chip has raised an interrupt in this boot (the power key, an alarm), each try dropping the console for a second; after one alarm's wake the next suspend was taken |
| Alarm | `/sys/class/rtc/rtc0/wakealarm` | a second of UTC; the kernel refuses a new alarm while one stands, so `0` is written first |
| Clocks | `/dev/rtc0`, `/dev/rtc1` (MAX77696), `/dev/rtc2` (SNVS) | `rtc0` runs with the system clock |
| CPU frequency | `/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor` | `performance` from Amazon's `system` job; voyagex writes `ondemand` at start |
| Watchdog | none in userspace | 60 s hardware watchdog that the kernel itself pings every 15 s: it catches a hung kernel, not a hung session |
| USB | modules `g_file_storage`, `g_serial`, `g_ether` on `arcotg_udc` | one gadget at a time |
| Wi-Fi | modules `ath6kl_sdio`, `cfg80211` (AR6003, nl80211) | Amazon loads them with `recovery_enable=1 suspend_mode=1 board_data_file=/opt/ar6k/target/AR6003/hw2.1.1/bin/AR6003_wfo_calfile.bin`; `wlan0` appears about 1 s after the load and is ready once `/sys/class/net/wlan0/address` is no longer all zeroes. `wpa_supplicant -D nl80211` (`v2.0-devel-3.4.0.158`, whose binary holds no `CTRL-EVENT-SCAN-RESULTS`) and busybox `udhcpc` join a network without any of Amazon's daemons. The load powers the chip and has the kernel find it as an SDIO card on `mmc1`; the unload cuts the power and returns once one of its looks, 100 ms apart and ten at most, finds the slot unpowered, while the kernel still probes the emptied slot at four clock rates (0.33 s in the boot log). It probes the slot in the same way as it comes out of a suspend, and powers the chip for it: a load 0.07 s into that ended with `device power already on` and `could not enable wifi chip`. voyagex loads the driver no sooner than 1 s after an unload or a suspend, the time Amazon's board code gives the slot ([Unverified](#unverified)) |
| Haptics, light sensor, cover sensor | `/dev/haptic`, `/dev/als`, `/dev/hall` | present |

Storage, eMMC `mmcblk0`:

| Partition | Holds | Size |
|---|---|---|
| p1 | `/`, ext3, mounted read-only | 448 MB, 73 MB free |
| p2 | Amazon's diagnostics system | 64 MB |
| p3 | `/var/local`, ext3 | 62 MB, 44 MB free |
| p4 | the userstore: FAT32 behind `/dev/loop/0` on `/mnt/base-us` (`noexec`), and again through Amazon's FUSE layer on `/mnt/us`; the Kindle's USB drive | 3.04 GiB |

`/var` and `/tmp` are one 64 MB tmpfs; binaries run from it.

A sync of a file on the userstore, or one `sync`, ends in the page cache of `mmcblk0p4` behind the loop device: the kernel's FAT driver sends no flush, and the loop device writes through that cache. A sync of `/dev/loop/0` itself sends one. *Measured* by the sectors written to `mmcblk0p4`: none after `fsync FILE`, a rename and `sync`, all after `fsync /dev/loop/0`. So whatever is to outlast a forced restart is synced as a file and then as `session::STORE`.

Waveform modes the driver takes in `waveform_mode` (it maps each to the panel's waveform file): `INIT` 0, `DU` 1, `GC16` 2, `GC16_FAST` 3, `A2` 4, `GL16` 5, `GL16_FAST` 6, `DU4` 7, `REAGL` 8, `REAGLD` 9, `GL4` 10, `GL16_INV` 11, `AUTO` 257. `update_mode` is 0 for partial, 1 for full. A partial `GC16` update is driven as `GL16` on this SoC.

## Boot

Amazon's upstart 0.6.6 stays process 1. Its jobs on this device start in this order:

1. `system`: tmpfs `/dev` and `/var`, udev.
2. `modules`, `filesystems_var_local`: USB host and FUSE modules, `/var/local`.
3. `display` and `touch`: load `mxc_epdc_fb` and show the boot picture; load touch, page keys and haptics.
4. `filesystems_userstore`: mounts the userstore and loads `g_file_storage`.
5. `battery`: waits or powers off below 4 % or 3460 mV.
6. `system_setup`, `devcap`.
7. `dbus`, then everything of Amazon's interface: lipc, powerd, volumd, wifid, X, the Java framework.

`/etc/upstart/voyagex.conf` (`device/voyagex.conf`) is a task that starts on `starting dbus`. Upstart holds `dbus` at `starting` until the task ends, so nothing from step 7 on starts while it runs. The task runs `voyagex/start.sh` from the userstore if `voyagex/boot` is there, and ends at once if not. `start.sh` never returns in a boot it takes; Amazon's interface starts only where the flag is missing or the script cannot run, which leaves Amazon's USB drive as the way to repair either.

Beside voyagex run upstart, `udevd`, `syslog-ng`, a getty on the serial pads and Amazon's FUSE layer. `start.sh` stops Amazon's `early_progress` (the boot animation, which would draw over the screen for as long as `dbus` waits) and `cron` (its jobs tend daemons that do not run). 441 MB of RAM are free. Since none of Amazon's daemons run, nothing but voyagex handles the power key, sleep, the frontlight, charging, USB and Wi-Fi.

`start.sh` (the upstart job reaches it about 14 s after the kernel starts):

1. Counts the boot in `voyagex/tries`.
2. Stops `early_progress` and `cron`, unloads `g_file_storage`, loads `g_serial`.
3. Runs sessions: copies `voyagex/voyagex` to `/var/tmp` (the userstore is `noexec`) and runs it, then acts on its exit status.

| Status | `session::Ending` | `start.sh` |
|---|---|---|
| 3 | `Restart` | runs the binary on the userstore anew |
| 4 | `Reboot` | `reboot` |
| 5 | `Poweroff` | `poweroff` |
| 6 | `Stock` | removes `voyagex/boot`, then `reboot`: Amazon's interface from then on |
| any other | none: a crash, a kill, a failed start | the rescue |

**The rescue** is a loop of `start.sh` that answers the console's requests in the binary's place, with a line on the screen that says so. `vx flash` works against it as against a session, and `restart` leaves it. It takes over in two cases: a session ended with a status that is none of the four, or `voyagex/tries` passed 3.

**The count.** `start.sh` raises `voyagex/tries` at every boot; the binary removes it at the session's first input event or console request (`session::Proof`), and `start.sh` removes it at an ending in order. Three boots in a row in which nobody reached a session, as after a build that hangs and is restarted by force, give the fourth boot to the rescue.

## Console

The USB port is a CDC ACM serial port (`g_serial`, `/dev/ttyGS0` on the Kindle, `/dev/cu.usbmodem*` on macOS, `/dev/ttyACM*` on Linux). `funcore::console` owns its lines:

| Host sends | Kindle answers |
|---|---|
| `sh COMMAND` | each line the command prints as `\|LINE`, then `ok` for status 0, `failed STATUS` for any other, `failed` where it did not start or a signal ended it |
| `restart`, `reboot`, `poweroff`, `stock` | `ok`, then the session ends with that ending |
| `tap X Y`, `swipe X1 Y1 X2 Y2`, `key next\|previous\|power` | `ok`, once the interface has taken the input as from the panel or a key and the panel shows what it changed; before the suspend, where the input puts the Kindle to sleep |
| `fetch` | `ok`, and the worker is asked for an edition's fetch, unless one runs |
| anything else | `unknown command` |

A thread of the binary answers the port and runs shell commands itself, so a busy main loop does not stop the console. It opens the port anew when the host leaves; the console comes back after a replug and after a suspend. After a request to end the session it answers nothing more, so that no answer of an ending session is taken for the next one's. A request sent while no session runs is lost, so `vx` probes with `sh echo TOKEN` until a session answers.

The console is a root shell for whoever holds the cable.

## Files

```
crates/funcore    decisions and formats; tested on the host
crates/funcore/assets/pictures  the pictures the decoders' tests read, written by scripts/testpictures.py
crates/impshell   the voyagex binary: sys (ioctl, programs), display, input, power, storage, wifi, net (sockets, TLS), worker (the thread that does all work on the network), console, app (the main loop), main
crates/flasher    vx: port (serial console), push (file transfer), fonts (the strikes' baker), setup (networks, the clock, the API key), main (commands)
device/           voyagex.conf (the upstart job), start.sh, dhcp.sh (run by the DHCP client), install.sh, uninstall.sh
tools/rustc-remap the compiler wrapper that keeps this computer's paths out of what is built
scripts/gates.sh  the gates
scripts/fetchfonts.sh  downloads the fonts and their licenses into fonts/src
scripts/fetchhyphen.sh downloads the hyphenation patterns and their license into hyphen/
scripts/testpictures.py  writes the decoders' test pictures and the fixture lead image; run with uv
fonts/            the fetched fonts (src) and the strikes baked from them (strikes); not in the repository
hyphen/           the fetched hyphenation patterns; not in the repository
fixtures/         articles of filler text in the library's form, one with a drawn lead image, one a pick and one an old text with fixed lines, an index in which one is begun and one finished, and lists of the archives, for the host renderer and for trying the reader
docs/screenshots  the README's pictures, all from the host renderer
```

On the Kindle's userstore, in `voyagex/`: `voyagex` (the binary), `start.sh`, `dhcp.sh`, `voyagex.conf` (the job as installed), `boot` (the flag), `tries` (the count), `log` and `log.1` (this boot's sessions and the boot's before), `fonts/` (the strikes), `hyphen/` (the patterns), `library/` (the articles, their pictures and their briefs), `state/` (`settings`, `index`, `feeds`, `edition`, `archive/` with the archives' lists that were looked at), `secrets/` (`networks`: the Wi-Fi networks' names and passphrases; `openai`: the API key; both in the clear). On its root filesystem: `/etc/upstart/voyagex.conf`, nothing else.

## Build

Any macOS or Linux with rustup builds everything; `rust-toolchain.toml` pins Rust 1.99.1 and the device's target. The toolchain's own linker and its copy of musl link the binary, so there is no C toolchain, no VM and no SDK.

```
cargo build --release -p voyagex-impshell --target armv7-unknown-linux-musleabihf
```

The result is one static ELF of about 2.5 MB, most of it TLS, at `target/armv7-unknown-linux-musleabihf/release/voyagex`. It is built for the Cortex-A9 and optimized as one program at link time, which takes 8 % off its size and 3 % off its computing time. NEON is off: measured on the Kindle, it takes 15 % off decryption, adds 4 % to page layout and gains nothing over all.

The strikes are built once and after a change to a look's faces or sizes: `scripts/fetchfonts.sh`, then `cargo vx fonts`. The patterns are fetched once: `scripts/fetchhyphen.sh`.

`cargo run --release -p voyagex-funcore --example shot -- DIRECTORY [SIZE]` walks the interface through the fixture library in every theme on the computer and writes each screen as a PNG, at the text size `SIZE` (`Smallest` to `Largest`, `Medium` unless it is given).

## Flash and control

`cargo vx COMMAND` runs the host tool, built optimized (an alias in `.cargo/config.toml`).

| Command | Does |
|---|---|
| `vx flash` | builds, pushes the binary and `start.sh` over the console, makes the Kindle's `fonts/` and `hyphen/` hold the baked strikes and the fetched patterns and no others, restarts the session; about 2 s with all of it up to date |
| `vx fonts` | bakes every face at the sizes the looks set it at from `fonts/src` into `fonts/strikes`; about 23 s |
| `vx shot FILE.png` | reads the framebuffer and writes what the screen shows as a PNG; about 2 s |
| `vx sh COMMAND...` | runs a command line in the Kindle's shell and exits with its status |
| `vx push FILE PATH` | writes a file to a path on the Kindle |
| `vx tap X Y`, `vx swipe X1 Y1 X2 Y2`, `vx key next\|previous\|power` | feeds the interface an input and returns once the panel shows what it changed, so that a `vx shot` after it sees it; `key power` puts the Kindle to sleep, and the console is gone until it wakes |
| `vx fetch` | starts an edition's fetch; `vx log` shows how it goes |
| `vx wifi add SSID`, `vx wifi list`, `vx wifi forget SSID` | edits the networks the Kindle may join; `add` asks for the passphrase without showing it, or reads it from a pipe |
| `vx key openai` | asks for the OpenAI API key without showing it, or reads it from a pipe, and keeps it in `secrets/openai` |
| `vx export DIR` | copies the library to a directory of the computer, less the files that are there with the same size and checksum, and checks each that arrives |
| `vx clock` | sets the Kindle's clocks to the computer's, keeps the computer's zone rule in `state/settings`, restarts the session |
| `vx log` | prints the log of this boot's sessions |
| `vx wait` | waits until a console is plugged in and answers |
| `vx restart`, `reboot`, `poweroff`, `stock` | ends the session that way; a reboot answers on the console again after about 25 s |
| `vx install DRIVE` | copies the binary, `start.sh`, the job, the flag and the hook's installer to the Kindle's USB drive |

A push sends the file as base64 in `sh` requests to a `.new` file beside its place, compares `cksum` and size, moves it into place and syncs it to the flash. A pushed `start.sh` takes effect at the next boot, since the running one reads from a copy in memory.

**First install**, once per Kindle. It needs the WatchThis jailbreak with its hotfix, which adds the search-bar command `;log runme` that runs `RUNME.sh` from the drive as root.

1. With the Kindle showing as a USB drive: `cargo vx install /Volumes/Kindle`, then eject.
2. On the Kindle, type `;log runme` in the search bar. `device/install.sh` writes `/etc/upstart/voyagex.conf` and restarts into voyagex.

**From Amazon's interface back to voyagex** (after `vx stock`): `cargo vx install` again and restart the Kindle; the hook is still installed, so nothing is typed. **Uninstall:** copy `device/uninstall.sh` to the drive as `RUNME.sh` and run `;log runme`.

| Failure | What happens | Way out |
|---|---|---|
| the binary crashes or does not start | the rescue, at once | `vx flash` |
| the binary hangs, its console dead | nothing, until the Kindle is restarted by force three times; then the rescue | `vx flash` |
| a command run over the console hangs | the console is dead and the interface goes on | hold the power key for 12 s; the Kindle boots into voyagex |
| the Wi-Fi driver's load or unload hangs | the worker never goes on: nothing is fetched, and the Kindle stays awake under its sleep screen | hold the power key for 12 s |
| `start.sh` is broken or missing | the task ends, Amazon's interface boots | `vx install` on the USB drive, restart |
| the kernel hangs | the hardware watchdog resets the Kindle | |

## Gates

`scripts/gates.sh` runs them all and fails where one fails:

```
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p voyagex-impshell --target armv7-unknown-linux-musleabihf -- -D warnings
cargo fmt --all -- --check
cargo build --release -p voyagex-impshell --target armv7-unknown-linux-musleabihf
```

## Unverified

- The `poweroff` and `stock` endings: they run Amazon's `poweroff` and `reboot` as the verified `reboot` ending does.
- A restart forced by holding the power key while the interface itself hangs. With a hung console command and the interface alive, it was followed by a normal boot into voyagex with the library, the index and the settings intact.
- What hangs when the Wi-Fi driver is loaded a third of a second after its unload. A shell script on the console did that and its third load never returned; the kernel's log of it is lost. The sources say why it can: `wifi_card_enable` switches the chip's power on while `mmc_rescan` may still be probing the slot the unload emptied. Amazon's own job bounds each load and unload to 120 s and reboots after that; voyagex waits 1 s after an unload and bounds neither.
- The load of the Wi-Fi driver 1 s after an alarm's wake. One 0.87 s after a wake by the power key succeeded.
- How the Kindle's `wpa_supplicant` prints the bytes past ASCII of a network's name in `SCAN_RESULTS`. voyagex reads `\xNN` back, as the current release writes them; a build that puts `_` in their place hides the name, and such a network is then joined only after `vx wifi add`.
- Why the first request after joining a network now and then ends in the TLS handshake (3 of 9 first requests, none of about 470 later ones). Such a request is sent once more; the one time that has happened so far, it was answered.
- Why a suspend is refused on a computer's USB port: the kernel returns `EBUSY` where a wake-capable interrupt is pending as it enters the suspend, and which one is pending was not found. A charger without a computer behind it was not tried.
- How a page turn looks on the panel: the `REAGL` updates are taken by the driver, and nobody has yet judged by eye the traces they leave or whether a full refresh every 6 turns is the right count.
- The light sensor and the cover sensor, and haptics other than the page keys' own click.
- Sessions longer than two days. In 39 hours of one boot `syslog-ng` wrote 348 KB of the tmpfs's 64 MB, and the battery stayed at 92 % over a night of 10.5 hours.
- `vx` on Linux.
