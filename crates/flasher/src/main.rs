mod fonts;
mod port;
mod push;
mod setup;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs, io};

use voyagex_funcore::codec::{HELD_MOST, base64, inflate, png};
use voyagex_funcore::console::{Request, Verdict};
use voyagex_funcore::domain::library::LIBRARY;
use voyagex_funcore::gfx;
use voyagex_funcore::session::{self, Ending};

use crate::port::Port;

const USAGE: &str = "\
usage: vx COMMAND
  flash             build voyagex, push it and its start script, make the Kindle's strikes the baked ones, restart the session
  fonts             bake the strikes from the fonts scripts/fetchfonts.sh fetched
  shot FILE.png     write what the Kindle's screen shows as a PNG file
  sh COMMAND...     run a command line in the Kindle's shell
  push FILE PATH    write a file to a path on the Kindle
  tap X Y           tap the screen at a pixel
  swipe X1 Y1 X2 Y2 swipe from one pixel to another
  key NAME          press a key: next, previous or power
  fetch             start an edition's fetch
  wifi add SSID     add a network the Kindle may join; the passphrase is asked for
  wifi list         list the networks the Kindle knows
  wifi forget SSID  forget a network
  clock             set the Kindle's clocks and zone to this computer's
  key openai        ask for the OpenAI API key and keep it
  export DIR        copy the library to a directory, less the files that are there already
  log               print the log of this boot's sessions
  wait              wait until a console is plugged in and answers, as after a reboot
  restart           run the binary on the Kindle anew
  reboot            restart the Kindle
  poweroff          switch the Kindle off
  stock             restart the Kindle into Amazon's interface, which then stays
  install DRIVE     copy voyagex and its boot hook's installer to the Kindle's USB drive, mounted at DRIVE";

const DEVICE_TARGET: &str = "armv7-unknown-linux-musleabihf";
const DEVICE_FILES: &str = "device";
const JOB: &str = "voyagex.conf";
const INSTALLER: &str = "install.sh";
/// The script Amazon's `;log runme` runs, at the drive's root.
const RUNME: &str = "RUNME.sh";
/// The file in voyagex's directory whose presence has the Kindle boot voyagex.
const FLAG: &str = "boot";

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    match run(&arguments) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("vx: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &[String]) -> io::Result<ExitCode> {
    let home = |name: &str| format!("{}/{name}", session::HOME);
    match arguments {
        [command] if command == "flash" => {
            let root = workspace()?;
            let binary = build(&root)?;
            let mut port = Port::open()?;
            push::push(&mut port, &binary, &home(session::BINARY))?;
            for script in [session::START, session::DHCP] {
                push::push(&mut port, &root.join(DEVICE_FILES).join(script), &home(script))?;
            }
            for (local, remote) in [(fonts::STRIKES, session::FONTS), (session::HYPHEN, session::HYPHEN)] {
                let local = root.join(local);
                if local.is_dir() {
                    let (pushed, removed) = push::sync(&mut port, &local, &home(remote))?;
                    println!("{remote}: {pushed} pushed, {removed} removed");
                }
            }
            end(&mut port, Ending::Restart)
        }
        [command] if command == "fonts" => fonts::bake(&workspace()?).map(|()| ExitCode::SUCCESS),
        [command, file] if command == "shot" => shot(Path::new(file)).map(|()| ExitCode::SUCCESS),
        [command, words @ ..] if command == "sh" && !words.is_empty() => {
            let answer = Port::open()?.ask(&Request::Shell(&words.join(" ")))?;
            answer.printed.iter().for_each(|line| println!("{line}"));
            Ok(match answer.verdict {
                Verdict::Taken => ExitCode::SUCCESS,
                Verdict::Failed(Some(status)) => ExitCode::from(u8::try_from(status).unwrap_or(u8::MAX)),
                Verdict::Failed(None) | Verdict::Refused => ExitCode::FAILURE,
            })
        }
        [command, local, remote] if command == "push" => {
            push::push(&mut Port::open()?, Path::new(local), remote).map(|()| ExitCode::SUCCESS)
        }
        [command, directory] if command == "export" => {
            let (copied, kept) = push::export(&mut Port::open()?, &home(LIBRARY), Path::new(directory))?;
            println!("{copied} files copied, {kept} there already");
            Ok(ExitCode::SUCCESS)
        }
        [command] if command == "log" => {
            let printed = Port::open()?.shell(&format!("cat {}", home(session::LOG)))?;
            printed.iter().for_each(|line| println!("{line}"));
            Ok(ExitCode::SUCCESS)
        }
        [command] if command == "wait" => {
            Port::wait();
            Ok(ExitCode::SUCCESS)
        }
        [command, drive] if command == "install" => install(Path::new(drive)).map(|()| ExitCode::SUCCESS),
        [command, words @ ..] if command == "wifi" => match setup::wifi(&mut Port::open()?, words)? {
            true => Ok(ExitCode::SUCCESS),
            false => usage(),
        },
        [command, name] if command == "key" && name == "openai" => {
            setup::openai(&mut Port::open()?).map(|()| ExitCode::SUCCESS)
        }
        [command] if command == "clock" => {
            let mut port = Port::open()?;
            setup::clock(&mut port)?;
            end(&mut port, Ending::Restart)
        }
        words => {
            let line = words.join(" ");
            match Request::parse(&line) {
                Some(Request::End(ending)) => end(&mut Port::open()?, ending),
                Some(request @ (Request::Input(_) | Request::Fetch)) => {
                    let answer = Port::open()?.ask(&request)?;
                    Ok(if answer.verdict == Verdict::Taken { ExitCode::SUCCESS } else { ExitCode::FAILURE })
                }
                _ => usage(),
            }
        }
    }
}

fn usage() -> io::Result<ExitCode> {
    eprintln!("{USAGE}");
    Ok(ExitCode::FAILURE)
}

/// Asks the console to end the session, and after a restart waits for the new one.
fn end(port: &mut Port, ending: Ending) -> io::Result<ExitCode> {
    let answer = port.ask(&Request::End(ending))?;
    if answer.verdict == Verdict::Taken && ending == Ending::Restart {
        port.wait_ready()?;
    }
    Ok(if answer.verdict == Verdict::Taken { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// Reads the Kindle's framebuffer and writes what it shows as a PNG file.
fn shot(file: &Path) -> io::Result<()> {
    const FRAMEBUFFER: &str = "/sys/class/graphics/fb0";
    let mut port = Port::open()?;
    let facts = port.shell(&format!("cat {FRAMEBUFFER}/stride {FRAMEBUFFER}/modes"))?;
    let unread = || io::Error::other(format!("the framebuffer tells {facts:?}"));
    let [stride, mode, ..] = facts.as_slice() else { return Err(unread()) };
    let stride: usize = stride.parse().map_err(|_| unread())?;
    let (width, height) = gfx::parse_mode(mode).ok_or_else(unread)?;
    let packed = port.shell(&format!("dd if=/dev/fb0 bs={stride} count={height} 2>/dev/null | gzip -1 | base64"))?;
    let unpacked = base64::decode(&packed.concat()).and_then(|packed| inflate::gunzip(&packed, HELD_MOST).ok());
    let rows = unpacked.ok_or_else(|| io::Error::other("the framebuffer did not arrive whole"))?;
    let pixels: Vec<u8> = rows.chunks(stride).flat_map(|row| &row[..width.min(row.len())]).copied().collect();
    fs::write(file, png::encode(width, height, &pixels))
}

/// The workspace the current directory lies in.
fn workspace() -> io::Result<PathBuf> {
    let current = env::current_dir()?;
    let root = current.ancestors().find(|directory| directory.join(DEVICE_FILES).join(session::START).is_file());
    root.map(Path::to_path_buf).ok_or_else(|| io::Error::other("run vx inside the voyagex workspace"))
}

/// Builds the device's binary and returns its path.
fn build(root: &Path) -> io::Result<PathBuf> {
    let arguments = ["build", "--release", "-p", "voyagex-impshell", "--target", DEVICE_TARGET];
    match Command::new("cargo").args(arguments).current_dir(root).status()?.success() {
        true => Ok(root.join("target").join(DEVICE_TARGET).join("release").join(session::BINARY)),
        false => Err(io::Error::other("the build failed")),
    }
}

/// Copies what the Kindle boots voyagex from to its USB drive, with the installer of the boot hook and the flag.
fn install(drive: &Path) -> io::Result<()> {
    let root = workspace()?;
    let binary = build(&root)?;
    let device = root.join(DEVICE_FILES);
    let home = drive.join(Path::new(session::HOME).file_name().unwrap_or_default());
    fs::create_dir_all(&home)?;
    let copies = [
        (binary, home.join(session::BINARY)),
        (device.join(session::START), home.join(session::START)),
        (device.join(session::DHCP), home.join(session::DHCP)),
        (device.join(JOB), home.join(JOB)),
        (device.join(INSTALLER), drive.join(RUNME)),
    ];
    for (from, to) in copies {
        fs::write(&to, fs::read(from)?)?;
        forget_sidecar(&to);
    }
    let flag = home.join(FLAG);
    fs::write(&flag, [])?;
    forget_sidecar(&flag);
    Ok(())
}

/// Removes the `._` file macOS writes beside a file on a FAT drive to hold its attributes.
fn forget_sidecar(file: &Path) {
    if let (Some(directory), Some(name)) = (file.parent(), file.file_name()) {
        let _ = fs::remove_file(directory.join(format!("._{}", name.to_string_lossy())));
    }
}
