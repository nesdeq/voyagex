use std::path::{Component, Path};
use std::{fs, io};

use voyagex_funcore::codec::base64;
use voyagex_funcore::codec::checksum::cksum;
use voyagex_funcore::session;

use crate::port::Port;

/// The bytes of a file one command line carries: 48 KiB make 64 KiB of base64, under the 128 KiB Linux allows an argument.
const CHUNK: usize = 48 * 1024;

/// Writes the local file to a path on the Kindle.
pub fn push(port: &mut Port, local: &Path, remote: &str) -> io::Result<()> {
    write(port, &fs::read(local)?, remote)
}

/// Writes bytes to a path on the Kindle: beside the place, checked there, then moved into it and synced; the path's directory is made.
pub fn write(port: &mut Port, bytes: &[u8], remote: &str) -> io::Result<()> {
    let (place, staged) = (word(remote), word(&format!("{remote}.new")));
    port.shell(&format!("mkdir -p \"$(dirname {place})\" && : > {staged}"))?;
    for chunk in bytes.chunks(CHUNK) {
        port.shell(&format!("echo {} | base64 -d >> {staged}", base64::encode(chunk)))?;
    }
    let sum = port.shell(&format!("cksum < {staged}"))?;
    if sum != [sum_line(bytes)] {
        return Err(io::Error::other(format!("{remote}: arrived as {sum:?}")));
    }
    port.shell(&format!("mv -f {staged} {place} && fsync {place} {}", session::STORE)).map(drop)
}

/// The bytes of a file on the Kindle; a file that is not there has none.
fn pull(port: &mut Port, remote: &str) -> io::Result<Vec<u8>> {
    let printed = port.shell(&format!("[ ! -f {0} ] || base64 {0}", word(remote)))?;
    base64::decode(&printed.concat()).ok_or_else(|| io::Error::other(format!("{remote}: did not arrive whole")))
}

/// The text of a file on the Kindle; a file that is not there is empty.
pub fn read(port: &mut Port, remote: &str) -> io::Result<String> {
    String::from_utf8(pull(port, remote)?).map_err(|_| io::Error::other(format!("{remote}: is no text")))
}

/// Copies the files under the Kindle's directory into the local one, less those that are there already, and returns how many it copied and how many were there.
pub fn export(port: &mut Port, remote: &str, local: &Path) -> io::Result<(usize, usize)> {
    let listed =
        port.shell(&format!("cd {} && find . -type f | while read -r f; do cksum \"$f\"; done", word(remote)))?;
    let (mut copied, mut kept) = (0, 0);
    for line in &listed {
        let unread = || io::Error::other(format!("{remote}: lists {line:?}"));
        let (sum, name) = summed(line).ok_or_else(unread)?;
        let name = name.trim_start_matches("./");
        let is_below = Path::new(name).components().all(|part| matches!(part, Component::Normal(_)));
        let file = if is_below { local.join(name) } else { return Err(unread()) };
        if fs::read(&file).is_ok_and(|bytes| sum_line(&bytes) == sum) {
            kept += 1;
            continue;
        }
        let bytes = pull(port, &format!("{remote}/{name}"))?;
        if sum_line(&bytes) != sum {
            return Err(io::Error::other(format!("{name}: arrived as {}", sum_line(&bytes))));
        }
        fs::create_dir_all(file.parent().unwrap_or(local))?;
        fs::write(&file, bytes)?;
        copied += 1;
    }
    Ok((copied, kept))
}

/// Makes the Kindle's directory hold the local directory's files, but for hidden ones, and no others, and returns how many it pushed and removed.
pub fn sync(port: &mut Port, local: &Path, remote: &str) -> io::Result<(usize, usize)> {
    let listed = port.shell(&format!(
        "mkdir -p {0} && cd {0} && for f in * .[!.]*; do [ -f \"$f\" ] && cksum \"$f\"; done; true",
        word(remote)
    ))?;
    let (mut pushed, mut removed) = (0, 0);
    let name_of = |file: &Path| file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut files: Vec<_> = fs::read_dir(local)?.filter_map(|entry| entry.ok().map(|entry| entry.path())).collect();
    files.sort();
    files.retain(|file| file.is_file() && !name_of(file).starts_with('.'));
    for file in &files {
        let (name, sum) = (name_of(file), sum_line(&fs::read(file)?));
        if !listed.iter().any(|line| summed(line) == Some((&sum, &name))) {
            push(port, file, &format!("{remote}/{name}"))?;
            pushed += 1;
        }
    }
    for (_, name) in listed.iter().filter_map(|line| summed(line)) {
        if !files.iter().any(|file| name_of(file) == name) {
            port.shell(&format!("rm -f {}", word(&format!("{remote}/{name}"))))?;
            removed += 1;
        }
    }
    Ok((pushed, removed))
}

/// A path as one word of the shell, whatever characters it has.
fn word(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// What a line `cksum` prints for a file tells: the sum with the size, as `sum_line` has them, and the name.
fn summed(line: &str) -> Option<(&str, &str)> {
    let (name_at, _) = line.match_indices(' ').nth(1)?;
    Some((&line[..name_at], &line[name_at + 1..]))
}

/// What `cksum` prints for these bytes read from its standard input.
fn sum_line(bytes: &[u8]) -> String {
    format!("{} {}", cksum(bytes), bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::tests::local;
    use std::process::{self, Command};
    use std::{array, env};

    #[test]
    fn directory_is_made_to_hold_the_same_files() {
        let root = env::temp_dir().join(format!("vx sync {}", process::id()));
        let [from, to] = ["from", "to"].map(|name| root.join(name));
        for file in [from.join("a b"), from.join(".hidden"), to.join(".hidden"), to.join("c")] {
            fs::create_dir_all(file.parent().expect("its directory")).expect("a directory");
            fs::write(file, "text").expect("a file");
        }
        let (mut port, remote) = (local(), to.to_string_lossy());
        let done: [_; 2] = array::from_fn(|_| sync(&mut port, &from, &remote).expect("what was done"));
        let held: Vec<_> = fs::read_dir(&to).expect("a directory").flatten().map(|entry| entry.file_name()).collect();
        fs::remove_dir_all(&root).expect("the directory of the test");
        assert_eq!((done, held), ([(1, 2), (0, 0)], vec!["a b".into()]), "a second time there is nothing to do");
    }

    #[test]
    fn listed_files_have_their_sum_and_name() {
        assert_eq!(summed("4294967295 0 ./a b.md"), Some(("4294967295 0", "./a b.md")), "a name keeps its spaces");
        assert_eq!((sum_line(b"").as_str(), summed("4294967295 0")), ("4294967295 0", None));
    }

    #[test]
    fn shell_takes_a_path_as_one_word() {
        for path in ["/mnt/base-us/a.md", "/mnt/my notes.md", "it's $(here) \"so\" *", "a\\b;c"] {
            let printed = Command::new("/bin/sh").args(["-c", &format!("printf %s {}", word(path))]).output();
            assert_eq!(String::from_utf8_lossy(&printed.expect("a shell").stdout), path);
        }
    }
}
