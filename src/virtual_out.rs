//! Output to the hidden "Live Audio Rack Source" device of our own driver (see driver/).
//!
//! cpal lists only visible devices and has no public way to open a device by its Core
//! Audio ID, so this module talks to Core Audio directly: it finds the device by UID
//! and runs an IOProc on it. What it writes comes out of the "Live Audio Rack" microphone.

use anyhow::{Result, anyhow, bail};
use std::ffi::c_void;
use std::ptr;

/// UID of the hidden output device, as published by driver/LiveAudioDriver.c.
pub const SOURCE_UID: &str = "LiveAudioRackSource_UID";
/// Name that other apps (Google Meet) see for our microphone.
pub const MIC_NAME: &str = "Live Audio Rack";

type AudioObjectID = u32;
type OSStatus = i32;
type CFStringRef = *const c_void;

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
struct AudioBuffer {
    channels: u32,
    byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    count: u32,
    buffers: [AudioBuffer; 1], // variable length in Core Audio
}

type IOProc = extern "C" fn(
    AudioObjectID,
    *const c_void,
    *const AudioBufferList,
    *const c_void,
    *mut AudioBufferList,
    *const c_void,
    *mut c_void,
) -> OSStatus;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        obj: AudioObjectID,
        addr: *const PropertyAddress,
        qual_size: u32,
        qual: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectSetPropertyData(
        obj: AudioObjectID,
        addr: *const PropertyAddress,
        qual_size: u32,
        qual: *const c_void,
        size: u32,
        data: *const c_void,
    ) -> OSStatus;
    fn AudioDeviceCreateIOProcID(dev: AudioObjectID, proc_: IOProc, client: *mut c_void, id: *mut *mut c_void) -> OSStatus;
    fn AudioDeviceDestroyIOProcID(dev: AudioObjectID, id: *mut c_void) -> OSStatus;
    fn AudioDeviceStart(dev: AudioObjectID, id: *mut c_void) -> OSStatus;
    fn AudioDeviceStop(dev: AudioObjectID, id: *mut c_void) -> OSStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(alloc: *const c_void, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFStringRef;
    fn CFRelease(cf: *const c_void);
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}
const SYSTEM_OBJECT: AudioObjectID = 1;
const SCOPE_GLOBAL: u32 = fourcc(b"glob");
const UTF8: u32 = 0x0800_0100;

fn addr(sel: &[u8; 4]) -> PropertyAddress {
    PropertyAddress { selector: fourcc(sel), scope: SCOPE_GLOBAL, element: 0 }
}

/// Core Audio ID of the hidden source device, or None if the driver is not installed.
pub fn find_source() -> Option<AudioObjectID> {
    unsafe {
        let uid = CFStringCreateWithBytes(ptr::null(), SOURCE_UID.as_ptr(), SOURCE_UID.len() as isize, UTF8, 0);
        if uid.is_null() {
            return None;
        }
        let mut id: AudioObjectID = 0;
        let mut size = 4u32;
        let a = addr(b"uidd"); // kAudioHardwarePropertyTranslateUIDToDevice
        let err = AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &a,
            size_of::<CFStringRef>() as u32,
            &uid as *const CFStringRef as *const c_void,
            &mut size,
            &mut id as *mut _ as *mut c_void,
        );
        CFRelease(uid);
        (err == 0 && id != 0).then_some(id)
    }
}

fn sample_rate(dev: AudioObjectID) -> Result<f64> {
    let mut rate = 0f64;
    let mut size = 8u32;
    let a = addr(b"nsrt"); // kAudioDevicePropertyNominalSampleRate
    let err = unsafe { AudioObjectGetPropertyData(dev, &a, 0, ptr::null(), &mut size, &mut rate as *mut _ as *mut c_void) };
    if err != 0 || rate <= 0.0 {
        bail!("cannot read the sample rate of the Live Audio Rack device (error {err})");
    }
    Ok(rate)
}

type Render = Box<dyn FnMut(&mut [f32]) + Send + 'static>;

struct Client {
    render: Render,
    mono: Vec<f32>,
}

extern "C" fn io_proc(
    _dev: AudioObjectID,
    _now: *const c_void,
    _input: *const AudioBufferList,
    _input_time: *const c_void,
    output: *mut AudioBufferList,
    _output_time: *const c_void,
    client: *mut c_void,
) -> OSStatus {
    // SAFETY: `client` is the Box<Client> leaked in `VirtualOutput::start`; it lives until
    // the IOProc is destroyed in Drop, and Core Audio calls this from one thread at a time.
    let c = unsafe { &mut *(client as *mut Client) };
    if output.is_null() {
        return 0;
    }
    let list = unsafe { &mut *output };
    let bufs = unsafe { std::slice::from_raw_parts_mut(list.buffers.as_mut_ptr(), list.count as usize) };
    let Some(first) = bufs.first() else { return 0 };
    let ch = first.channels.max(1) as usize;
    let frames = first.byte_size as usize / 4 / ch;
    if frames > c.mono.len() {
        // The HAL keeps the buffer size it announced; this only runs if it grows.
        c.mono.resize(frames, 0.0);
    }
    let m = &mut c.mono[..frames];
    (c.render)(m);
    for b in bufs.iter_mut() {
        if b.data.is_null() {
            continue;
        }
        let ch = b.channels.max(1) as usize;
        let n = b.byte_size as usize / 4;
        let out = unsafe { std::slice::from_raw_parts_mut(b.data as *mut f32, n) };
        for (frame, &s) in out.chunks_exact_mut(ch).zip(m.iter()) {
            frame.fill(s);
        }
    }
    0
}

/// A running IOProc on the hidden source device. Dropping it stops the audio.
pub struct VirtualOutput {
    dev: AudioObjectID,
    proc_id: *mut c_void,
    client: *mut Client,
    pub sample_rate: u32,
}

// The raw pointers are only touched by Core Audio's IO thread (through the IOProc) and by Drop.
unsafe impl Send for VirtualOutput {}

impl VirtualOutput {
    /// Sample rate of the device, so the caller can set up resampling before `start`.
    pub fn probe() -> Result<(AudioObjectID, u32)> {
        let dev = find_source().ok_or_else(|| {
            anyhow!("the Live Audio Rack driver is not installed: run ./scripts/build-driver.sh and sudo ./scripts/install-driver.sh")
        })?;
        Ok((dev, sample_rate(dev)?.round() as u32))
    }

    /// Starts calling `render` with a mono buffer to fill, on Core Audio's IO thread.
    pub fn start(dev: AudioObjectID, buffer_frames: u32, render: Render) -> Result<Self> {
        let rate = sample_rate(dev)?.round() as u32;
        if buffer_frames > 0 {
            // A smaller buffer lowers latency. If the HAL refuses, the default stays.
            let a = addr(b"fsiz"); // kAudioDevicePropertyBufferFrameSize
            unsafe { AudioObjectSetPropertyData(dev, &a, 0, ptr::null(), 4, &buffer_frames as *const u32 as *const c_void) };
        }
        let client = Box::into_raw(Box::new(Client { render, mono: vec![0.0; 16384] }));
        let mut proc_id = ptr::null_mut();
        let err = unsafe { AudioDeviceCreateIOProcID(dev, io_proc, client as *mut c_void, &mut proc_id) };
        if err != 0 {
            drop(unsafe { Box::from_raw(client) });
            bail!("cannot open the Live Audio Rack device (error {err})");
        }
        let err = unsafe { AudioDeviceStart(dev, proc_id) };
        if err != 0 {
            unsafe {
                AudioDeviceDestroyIOProcID(dev, proc_id);
                drop(Box::from_raw(client));
            }
            bail!("cannot start the Live Audio Rack device (error {err})");
        }
        Ok(Self { dev, proc_id, client, sample_rate: rate })
    }
}

impl Drop for VirtualOutput {
    fn drop(&mut self) {
        unsafe {
            // AudioDeviceStop waits for a running IOProc call to finish, so the client
            // is no longer in use when it is freed.
            AudioDeviceStop(self.dev, self.proc_id);
            AudioDeviceDestroyIOProcID(self.dev, self.proc_id);
            drop(Box::from_raw(self.client));
        }
    }
}
