use std::path::Path;
use std::{fs, io};

use voyagex_funcore::codec::base64;
use voyagex_funcore::codec::checksum::cksum;

use crate::port::Port;

/// The bytes of a file one command line carries: 48 KiB make 64 KiB of base64, under the 128 KiB Linux allows an argument.
const CHUNK: usize = 48 * 1024;

/// Writes the local file to a path on the Kindle.
pub fn push(port: &mut Port, local: &Path, remote: &str) -> io::Result<()> {
    write(port, &fs::read(local)?, remote)
}

/// Writes bytes to a path on the Kindle: beside the place, checked there, then moved into it; the path's directory is made.
pub fn write(port: &mut Port, bytes: &[u8], remote: &str) -> io::Result<()> {
    let staged = format!("{remote}.new");
    port.shell(&format!("mkdir -p \"$(dirname {remote})\" && : > {staged}"))?;
    for chunk in bytes.chunks(CHUNK) {
        port.shell(&format!("echo {} | base64 -d >> {staged}", base64::encode(chunk)))?;
    }
    let sum = port.shell(&format!("cksum < {staged}"))?;
    if sum != [sum_line(bytes)] {
        return Err(io::Error::other(format!("{remote}: arrived as {sum:?}")));
    }
    port.shell(&format!("mv -f {staged} {remote} && sync")).map(drop)
}

/// The text of a file on the Kindle; a file that is not there is empty.
pub fn read(port: &mut Port, remote: &str) -> io::Result<String> {
    let printed = port.shell(&format!("[ ! -f {remote} ] || base64 {remote}"))?;
    let bytes =
        base64::decode(&printed.concat()).ok_or_else(|| io::Error::other(format!("{remote}: did not arrive whole")))?;
    String::from_utf8(bytes).map_err(|_| io::Error::other(format!("{remote}: is no text")))
}

/// Makes the Kindle's directory hold the local directory's files and no others, and returns how many it pushed and removed.
pub fn sync(port: &mut Port, local: &Path, remote: &str) -> io::Result<(usize, usize)> {
    let listed = port.shell(&format!(
        "mkdir -p {remote} && cd {remote} && for f in *; do [ -f \"$f\" ] && cksum \"$f\"; done; true"
    ))?;
    let (mut pushed, mut removed) = (0, 0);
    let mut files: Vec<_> = fs::read_dir(local)?.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
    files.sort();
    files.retain(|file| file.is_file());
    let name_of = |file: &Path| file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for file in &files {
        let name = name_of(file);
        if !listed.contains(&format!("{} {name}", sum_line(&fs::read(file)?))) {
            push(port, file, &format!("{remote}/{name}"))?;
            pushed += 1;
        }
    }
    // A line of `cksum` holds the sum, the size and the name.
    for name in listed.iter().filter_map(|line| line.splitn(3, ' ').nth(2)) {
        if !files.iter().any(|file| name_of(file) == name) {
            port.shell(&format!("rm -f '{remote}/{name}'"))?;
            removed += 1;
        }
    }
    Ok((pushed, removed))
}

/// What `cksum` prints for these bytes read from its standard input.
fn sum_line(bytes: &[u8]) -> String {
    format!("{} {}", cksum(bytes), bytes.len())
}
