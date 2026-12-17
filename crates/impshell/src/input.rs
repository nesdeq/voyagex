use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;

use voyagex_funcore::input::evdev::Event;
use voyagex_funcore::input::keys::MAPPING;

use crate::Message;
use crate::sys::{self, Request};

const DEVICES: &str = "/dev/input";
const NODE_PREFIX: &str = "event";
const CLASS: &str = "/sys/class/input";
const KEYPAD: &str = "/dev/keypad";
// SAFETY: the driver reads one `u32` for it.
const KEYPAD_IOCTL_EVENT_ENABLE: Request<u32> = unsafe { Request::new(sys::write_request::<u32>(b'B', 0x03)) };
const KEY_MAPPING: &str = "/sys/bus/platform/devices/fsr_keypad.0/key_mapping";

/// Has the page-press sensors send their side's key, which Amazon's driver holds back until it is asked.
pub fn enable_page_keys() -> io::Result<()> {
    let path = Path::new(KEY_MAPPING);
    sys::report(fs::write(path, MAPPING).map_err(sys::at(path)));
    let path = Path::new(KEYPAD);
    let keypad = File::open(path).map_err(sys::at(path))?;
    sys::ioctl(&keypad, &KEYPAD_IOCTL_EVENT_ENABLE, &mut 1u32).map_err(sys::at(path))
}

/// Opens every event device, starts a thread that sends on its records, and returns each device's node and name.
pub fn start(messages: &Sender<Message>) -> io::Result<Vec<(PathBuf, String)>> {
    let directory = Path::new(DEVICES);
    let mut nodes: Vec<PathBuf> = fs::read_dir(directory)
        .map_err(sys::at(directory))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.file_name().is_some_and(|name| name.as_encoded_bytes().starts_with(NODE_PREFIX.as_bytes())))
        .collect();
    nodes.sort();
    let mut devices = Vec::new();
    for (device, node) in nodes.into_iter().enumerate() {
        let mut file = File::open(&node).map_err(sys::at(&node))?;
        let name = Path::new(CLASS).join(node.file_name().unwrap_or_default()).join("device/name");
        let name = fs::read_to_string(&name).map_err(sys::at(&name))?.trim_end().to_owned();
        devices.push((node.clone(), name));
        let messages = messages.clone();
        thread::Builder::new().name(format!("input{device}")).spawn(move || {
            let mut record = [0; Event::SIZE];
            while sys::report(file.read_exact(&mut record).map_err(sys::at(&node))).is_some()
                && messages.send(Message::Event(device, Event::read(&record))).is_ok()
            {}
        })?;
    }
    Ok(devices)
}
