use std::ffi::c_ulong;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::{io, ptr, slice};

use voyagex_funcore::gfx::picture::Picture;
use voyagex_funcore::gfx::{Geometry, Refresh, Waveform};

use crate::sys::{self, Request};

const DEVICE: &str = "/dev/fb0";

// SAFETY: each structure is the one the kernel's header gives its request, its size checked below.
const FBIOGET_VSCREENINFO: Request<VarScreenInfo> = unsafe { Request::new(0x4600) };
const FBIOGET_FSCREENINFO: Request<FixScreenInfo> = unsafe { Request::new(0x4602) };
const MXCFB_SEND_UPDATE: Request<Update> = unsafe { Request::new(sys::write_request::<Update>(b'F', 0x2E)) };
const MXCFB_WAIT_FOR_UPDATE_COMPLETE: Request<Marker> =
    unsafe { Request::new(sys::write_read_request::<Marker>(b'F', 0x2F)) };

const WAVEFORM_MODE_DU: u32 = 0x1;
const WAVEFORM_MODE_GC16: u32 = 0x2;
const WAVEFORM_MODE_REAGL: u32 = 0x8;
const TEMP_USE_AUTO: i32 = 0x1001;

/// `struct fb_var_screeninfo`, its fields past `grayscale` unread.
#[repr(C)]
#[derive(Default)]
struct VarScreenInfo {
    xres: u32,
    yres: u32,
    _xres_virtual: u32,
    _yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    _rest: [u32; 32],
}

/// `struct fb_fix_screeninfo`.
#[repr(C)]
#[derive(Default)]
struct FixScreenInfo {
    _id: [u8; 16],
    _smem_start: c_ulong,
    smem_len: u32,
    _kind: [u32; 3],
    _steps: [u16; 3],
    line_length: u32,
    _mmio_start: c_ulong,
    _mmio: [u32; 2],
    _reserved: [u16; 3],
}

/// `struct mxcfb_rect`.
#[repr(C)]
#[derive(Default)]
struct Rect {
    top: u32,
    left: u32,
    width: u32,
    height: u32,
}

/// `struct mxcfb_update_data` of Amazon's 3.0.35, with its two histogram waveforms and the alternate buffer.
#[repr(C)]
#[derive(Default)]
struct Update {
    region: Rect,
    waveform_mode: u32,
    update_mode: u32,
    update_marker: u32,
    hist_bw_waveform_mode: u32,
    hist_gray_waveform_mode: u32,
    temp: i32,
    flags: u32,
    alt_buffer: [u32; 7],
}

/// `struct mxcfb_update_marker_data`.
#[repr(C)]
#[derive(Default)]
struct Marker {
    update_marker: u32,
    collision_test: u32,
}

const _: () = assert!(size_of::<VarScreenInfo>() == 160);
#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<FixScreenInfo>() == 68);
const _: () = assert!(size_of::<Update>() == 72);
const _: () = assert!(size_of::<Marker>() == 8);

pub struct Display {
    file: File,
    memory: *mut u8,
    mapped: usize,
    geometry: Geometry,
    marker: u32,
}

impl Display {
    pub fn open() -> io::Result<Self> {
        let path = Path::new(DEVICE);
        let file = OpenOptions::new().read(true).write(true).open(path).map_err(sys::at(path))?;
        let mut var = VarScreenInfo::default();
        sys::ioctl(&file, &FBIOGET_VSCREENINFO, &mut var).map_err(sys::at(path))?;
        let mut fix = FixScreenInfo::default();
        sys::ioctl(&file, &FBIOGET_FSCREENINFO, &mut fix).map_err(sys::at(path))?;
        let mapped = fix.smem_len as usize;
        // SAFETY: a new shared mapping of the framebuffer's own length, at an address the kernel picks.
        let memory = unsafe {
            libc::mmap(
                ptr::null_mut(),
                mapped,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if memory == libc::MAP_FAILED {
            return Err(sys::at(path)(io::Error::last_os_error()));
        }
        let geometry = Geometry {
            width: var.xres,
            height: var.yres,
            stride: fix.line_length,
            left: var.xoffset,
            top: var.yoffset,
            bits: var.bits_per_pixel,
            gray: var.grayscale,
        };
        Ok(Self { file, memory: memory.cast(), mapped, geometry, marker: 0 })
    }

    pub fn geometry(&self) -> Geometry {
        self.geometry
    }

    /// Copies the picture's part the refresh names into the framebuffer, has the panel show it, and returns once it does.
    pub fn show(&mut self, picture: &Picture, refresh: &Refresh) -> io::Result<()> {
        let Some(visible) = self.geometry.visible(self.mapped) else { return Ok(()) };
        // SAFETY: the range lies within the mapping, which lives as long as `self` and is borrowed with it.
        let pixels = unsafe { slice::from_raw_parts_mut(self.memory.add(visible.start), visible.len()) };
        let stride = self.geometry.stride as usize;
        let (mut left, mut top, mut right, mut bottom) = (usize::MAX, usize::MAX, 0, 0);
        for (x, y, row) in picture.rows(&refresh.area) {
            let Some(target) = pixels.get_mut(y * stride + x..y * stride + x + row.len()) else { break };
            target.copy_from_slice(row);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + row.len()), y + 1);
        }
        if right == 0 {
            return Ok(());
        }
        self.marker += 1;
        let region =
            Rect { top: top as u32, left: left as u32, width: (right - left) as u32, height: (bottom - top) as u32 };
        let mut update = Update {
            region,
            waveform_mode: match refresh.waveform {
                Waveform::Gc16 => WAVEFORM_MODE_GC16,
                Waveform::Reagl => WAVEFORM_MODE_REAGL,
                Waveform::Du => WAVEFORM_MODE_DU,
            },
            update_mode: u32::from(refresh.is_full),
            update_marker: self.marker,
            temp: TEMP_USE_AUTO,
            ..Update::default()
        };
        let path = Path::new(DEVICE);
        sys::ioctl(&self.file, &MXCFB_SEND_UPDATE, &mut update).map_err(sys::at(path))?;
        let mut marker = Marker { update_marker: self.marker, ..Marker::default() };
        sys::ioctl(&self.file, &MXCFB_WAIT_FOR_UPDATE_COMPLETE, &mut marker).map_err(sys::at(path))
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: the mapping `open` made, unmapped once.
        unsafe { libc::munmap(self.memory.cast(), self.mapped) };
    }
}
