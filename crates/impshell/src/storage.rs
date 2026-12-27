use std::ffi::CString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::{fs, io, mem};

use voyagex_funcore::session;

use crate::sys;

/// The suffix of a file that is being written beside its place.
const STAGED: &str = ".new";

fn home(path: &str) -> PathBuf {
    Path::new(session::HOME).join(path)
}

/// The bytes of a file in the home; a file that is not there holds none.
pub fn read(path: &str) -> io::Result<Vec<u8>> {
    let path = home(path);
    match fs::read(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        read => read.map_err(sys::at(&path)),
    }
}

/// The text of a file in the home, empty where it is not there.
pub fn text(path: &str) -> io::Result<String> {
    read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Writes a file in the home beside its place, moves it into it, and returns once it is on the flash.
pub fn write(path: &str, bytes: &[u8]) -> io::Result<()> {
    let (path, staged) = (home(path), home(&[path, STAGED].concat()));
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(sys::at(directory))?;
    }
    let written = fs::write(&staged, bytes).map_err(sys::at(&staged));
    let moved = written.and_then(|()| fs::rename(&staged, &path).map_err(sys::at(&path)));
    // A full store is given back what a file that did not fit took of it.
    moved.inspect_err(|_| drop(fs::remove_file(&staged)))?;
    for synced in [path.as_path(), Path::new(session::STORE)] {
        File::open(synced).and_then(|file| file.sync_all()).map_err(sys::at(synced))?;
    }
    Ok(())
}

/// Writes files in the home, all of them or none.
pub fn keep(files: &[(String, Vec<u8>)]) -> io::Result<()> {
    for (at, (path, bytes)) in files.iter().enumerate() {
        if let Err(error) = write(path, bytes) {
            for (path, _) in &files[..at] {
                sys::report(delete(path));
            }
            return Err(error);
        }
    }
    Ok(())
}

pub fn delete(path: &str) -> io::Result<()> {
    let path = home(path);
    fs::remove_file(&path).map_err(sys::at(&path))
}

/// The bytes the home's filesystem has free, and how many it holds.
pub fn space() -> io::Result<(u64, u64)> {
    let home = CString::new(session::HOME)?;
    // SAFETY: all zeroes is a `statvfs`, and the call fills the one handed to it for a path that ends in a zero.
    let (status, stat) = unsafe {
        let mut stat: libc::statvfs = mem::zeroed();
        (libc::statvfs(home.as_ptr(), &mut stat), stat)
    };
    /// The bytes of blocks of a size, both in the widths the platform counts them in.
    fn bytes(blocks: impl Into<u64>, size: impl Into<u64>) -> u64 {
        blocks.into() * size.into()
    }
    match status {
        0 => Ok((bytes(stat.f_bavail, stat.f_frsize), bytes(stat.f_blocks, stat.f_frsize))),
        _ => Err(sys::at(Path::new(session::HOME))(io::Error::last_os_error())),
    }
}

/// The files under a directory of the home, each by its path from the home; a directory that is not there holds none.
pub fn list(directory: &str) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    let mut directories = vec![home(directory)];
    while let Some(directory) = directories.pop() {
        let entries = match fs::read_dir(&directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            entries => entries.map_err(sys::at(&directory))?,
        };
        for entry in entries {
            let entry = entry.map_err(sys::at(&directory))?;
            let path = entry.path();
            match entry.file_type().map_err(sys::at(&path))?.is_dir() {
                true => directories.push(path),
                false => {
                    files.extend(path.strip_prefix(session::HOME).ok().map(|path| path.to_string_lossy().into_owned()))
                }
            }
        }
    }
    files.sort();
    Ok(files)
}
