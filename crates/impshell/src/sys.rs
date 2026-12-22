use std::fmt::Display;
use std::fs::File;
use std::io;
use std::marker::PhantomData;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const WRITE: u32 = 1;
const READ: u32 = 2;

const fn request<T>(direction: u32, kind: u8, number: u8) -> u32 {
    direction << 30 | (size_of::<T>() as u32) << 16 | (kind as u32) << 8 | number as u32
}

/// The number of an `_IOW` request that hands the kernel a `T`.
pub const fn write_request<T>(kind: u8, number: u8) -> u32 {
    request::<T>(WRITE, kind, number)
}

/// The number of an `_IOWR` request that hands the kernel a `T` and takes it back.
pub const fn write_read_request<T>(kind: u8, number: u8) -> u32 {
    request::<T>(WRITE | READ, kind, number)
}

/// The number of a request for which the kernel reads or fills a `T`.
pub struct Request<T>(u32, PhantomData<fn(&mut T)>);

impl<T> Request<T> {
    /// # Safety
    /// The kernel takes for the number a pointer to a structure laid out as `T`.
    pub const unsafe fn new(number: u32) -> Self {
        Self(number, PhantomData)
    }
}

pub fn ioctl<T>(file: &File, request: &Request<T>, argument: &mut T) -> io::Result<()> {
    // SAFETY: who made the request vouched that the kernel takes a `T` for it.
    match unsafe { libc::ioctl(file.as_raw_fd(), request.0 as _, std::ptr::from_mut(argument)) } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// The clock's time, in seconds since 1970 and microseconds.
pub fn clock() -> (i64, u32) {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (time.as_secs() as i64, time.subsec_micros())
}

/// Names what an effect failed on.
pub fn named(what: impl Display) -> impl FnOnce(io::Error) -> io::Error {
    move |error| io::Error::new(error.kind(), format!("{what}: {error}"))
}

/// Names the path an effect failed on.
pub fn at(path: &Path) -> impl FnOnce(io::Error) -> io::Error {
    named(path.display())
}

/// Logs the error of an effect the session goes on without.
pub fn report<T>(outcome: io::Result<T>) -> Option<T> {
    outcome.inspect_err(|error| eprintln!("{error}")).ok()
}

/// Runs a program to its end and returns what it printed; a status other than 0 is an error that names the program.
pub fn run(program: &str, arguments: &[&str]) -> io::Result<String> {
    let output = Command::new(program).args(arguments).stdin(Stdio::null()).stderr(Stdio::inherit()).output();
    let output = output.map_err(named(program))?;
    match output.status.success() {
        true => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        false => Err(io::Error::other(format!("{program} {}: {}", arguments.join(" "), output.status))),
    }
}
