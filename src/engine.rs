//! Real-time engine: input device -> DSP chain -> output device, plus a background
//! thread that writes the raw and processed tracks to disk.
//!
//! The Core Audio callbacks never allocate, lock or touch the disk. They talk to the
//! rest of the program only through lock-free ring buffers and atomics.

use crate::config::Config;
use crate::drift::DriftReader;
use crate::virtual_out::{MIC_NAME, VirtualOutput};
use crate::dsp::{Chain, ProcessingSettings, lin_to_db};
use anyhow::{Context, Result, anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, Stream, StreamConfig};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use ringbuf::traits::{Consumer, Producer, Split};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Device helpers
// ---------------------------------------------------------------------------

pub fn device_name(d: &Device) -> String {
    d.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "<unknown>".into())
}

pub struct DeviceInfo {
    pub name: String,
    pub inputs: u16,
    pub outputs: u16,
    pub sample_rate: Option<u32>,
    pub is_default_input: bool,
    pub is_default_output: bool,
}

pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let def_in = host.default_input_device().map(|d| device_name(&d));
    let def_out = host.default_output_device().map(|d| device_name(&d));
    let mut out = Vec::new();
    for d in host.devices()? {
        let name = device_name(&d);
        let in_cfg = d.default_input_config().ok();
        let out_cfg = d.default_output_config().ok();
        out.push(DeviceInfo {
            is_default_input: def_in.as_deref() == Some(name.as_str()),
            is_default_output: def_out.as_deref() == Some(name.as_str()),
            inputs: in_cfg.as_ref().map_or(0, |c| c.channels()),
            outputs: out_cfg.as_ref().map_or(0, |c| c.channels()),
            sample_rate: in_cfg.as_ref().or(out_cfg.as_ref()).map(|c| c.sample_rate()),
            name,
        });
    }
    Ok(out)
}

fn find_device(needle: &str, want_input: bool) -> Result<Device> {
    let host = cpal::default_host();
    if needle.trim().is_empty() {
        return if want_input { host.default_input_device() } else { host.default_output_device() }
            .ok_or_else(|| anyhow!("no default {} device", if want_input { "input" } else { "output" }));
    }
    let n = needle.to_lowercase();
    let mut candidates = Vec::new();
    for d in host.devices()? {
        let ok = if want_input { d.default_input_config().is_ok() } else { d.default_output_config().is_ok() };
        if ok {
            let name = device_name(&d);
            if name.to_lowercase() == n {
                return Ok(d);
            }
            if name.to_lowercase().contains(&n) {
                candidates.push(d);
            }
        }
    }
    candidates.into_iter().next().ok_or_else(|| {
        anyhow!(
            "{} device matching \"{needle}\" not found (run `live-audio list`)",
            if want_input { "input" } else { "output" }
        )
    })
}

// ---------------------------------------------------------------------------
// Shared state between callbacks and the control side
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Shared {
    recording: AtomicBool,
    /// When true the live output gets the unprocessed signal (A/B comparison).
    /// Recording is not affected: the processed track is always processed.
    bypass: AtomicBool,
    peak_in: AtomicU32,
    peak_out: AtomicU32,
    gr_gate: AtomicU32,
    nr_status: AtomicU32,
    nr_load: AtomicU32,
    nr_delay: AtomicU32,
    gr_peak: AtomicU32,
    gr_warm: AtomicU32,
    gr_lim: AtomicU32,
    rec_dropped: AtomicU64,
    underruns: AtomicU64,
    overruns: AtomicU64,
    stream_errors: AtomicU64,
    drift_ratio: AtomicU64,
    /// The input callback copies raw samples to the sampler ring.
    sampling: AtomicBool,
    /// The sample player is running and owns the meters.
    playing: AtomicBool,
    /// The sample player sends the unprocessed sample (A/B).
    play_raw: AtomicBool,
    /// Play position in input samples.
    play_pos: AtomicU64,
    /// Loop region of the sample, in input samples. The player reads it on every
    /// callback, so the trim handles take effect while the sample plays.
    loop_start: AtomicU64,
    loop_end: AtomicU64,
}

#[inline]
fn store_max(a: &AtomicU32, v: f32) {
    // Bit patterns of non-negative floats sort like the floats themselves.
    a.fetch_max(v.abs().to_bits(), Ordering::Relaxed);
}

#[inline]
fn store_f32(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Ordering::Relaxed);
}

#[inline]
fn load_f32(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Ordering::Relaxed))
}

/// Meter values since the previous call to `Engine::meters`.
#[derive(Debug, Clone, Copy)]
pub struct Meters {
    pub in_peak_db: f32,
    pub out_peak_db: f32,
    pub gr_gate_db: f32,
    pub nr: crate::denoise::DenoiseStatus,
    /// Share of one processor core that the noise reduction model uses.
    pub nr_load: f32,
    pub nr_delay_ms: f32,
    pub gr_peak_db: f32,
    pub gr_warm_db: f32,
    pub gr_limiter_db: f32,
    pub drift_ppm: f64,
    pub underruns: u64,
    pub overruns: u64,
    pub rec_dropped: u64,
    pub stream_errors: u64,
}

// ---------------------------------------------------------------------------
// Recorder thread
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RecordingPaths {
    pub raw: PathBuf,
    pub processed: PathBuf,
}

enum RecCmd {
    Start(PathBuf, mpsc::Sender<Result<RecordingPaths>>),
    Stop(mpsc::Sender<Option<(RecordingPaths, f64)>>),
    Shutdown,
}

struct Writers {
    raw: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    processed: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    paths: RecordingPaths,
    frames: u64,
    last_flush: Instant,
}

fn open_writers(dir: &Path, sample_rate: u32) -> Result<Writers> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let paths = RecordingPaths {
        raw: dir.join(format!("{stamp}_raw.wav")),
        processed: dir.join(format!("{stamp}_processed.wav")),
    };
    // 32-bit float keeps the full quality and can never clip in the file.
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    Ok(Writers {
        raw: hound::WavWriter::create(&paths.raw, spec)?,
        processed: hound::WavWriter::create(&paths.processed, spec)?,
        paths,
        frames: 0,
        last_flush: Instant::now(),
    })
}

fn recorder_thread(
    mut cons: impl Consumer<Item = (f32, f32)>,
    rx: mpsc::Receiver<RecCmd>,
    shared: Arc<Shared>,
    sample_rate: u32,
) {
    let mut buf = vec![(0.0f32, 0.0f32); 16384];
    let mut writers: Option<Writers> = None;

    loop {
        let cmd = rx.recv_timeout(Duration::from_millis(50));
        drain(&mut cons, &mut buf, &mut writers);

        if let Some(w) = writers.as_mut() {
            if w.last_flush.elapsed() > Duration::from_secs(1) {
                // Updates the WAV header, so the file is valid even after a crash.
                let _ = w.raw.flush();
                let _ = w.processed.flush();
                w.last_flush = Instant::now();
            }
        }

        match cmd {
            Ok(RecCmd::Start(dir, reply)) => {
                if writers.is_some() {
                    let _ = reply.send(Err(anyhow!("already recording")));
                    continue;
                }
                match open_writers(&dir, sample_rate) {
                    Ok(w) => {
                        let paths = w.paths.clone();
                        writers = Some(w);
                        shared.recording.store(true, Ordering::Release);
                        let _ = reply.send(Ok(paths));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Ok(RecCmd::Stop(reply)) => {
                let _ = reply.send(finish(&shared, &mut writers, &mut cons, &mut buf, sample_rate));
            }
            Ok(RecCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                finish(&shared, &mut writers, &mut cons, &mut buf, sample_rate);
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn drain(cons: &mut impl Consumer<Item = (f32, f32)>, buf: &mut [(f32, f32)], w: &mut Option<Writers>) {
    loop {
        let n = cons.pop_slice(buf);
        if n == 0 {
            break;
        }
        if let Some(w) = w.as_mut() {
            for &(r, p) in &buf[..n] {
                let _ = w.raw.write_sample(r);
                let _ = w.processed.write_sample(p);
            }
            w.frames += n as u64;
        }
    }
}

fn finish(
    shared: &Shared,
    writers: &mut Option<Writers>,
    cons: &mut impl Consumer<Item = (f32, f32)>,
    buf: &mut [(f32, f32)],
    sample_rate: u32,
) -> Option<(RecordingPaths, f64)> {
    shared.recording.store(false, Ordering::Release);
    let w = writers.take()?;
    // Let a callback that is in progress finish pushing its block.
    std::thread::sleep(Duration::from_millis(30));
    let mut opt = Some(w);
    drain(cons, buf, &mut opt);
    let w = opt.unwrap();
    let secs = w.frames as f64 / sample_rate as f64;
    let paths = w.paths.clone();
    let _ = w.raw.finalize();
    let _ = w.processed.finalize();
    let _ = mark_mono_center(&paths.raw);
    let _ = mark_mono_center(&paths.processed);
    Some((paths, secs))
}

/// hound writes a mono float WAV with channel mask FRONT_LEFT, so players put
/// the sound in the left ear only. Rewrite the mask to FRONT_CENTER (0x4),
/// which players route to both ears.
pub fn mark_mono_center(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let mut h = [0u8; 44];
    f.read_exact(&mut h)?;
    let is_ext = &h[0..4] == b"RIFF"
        && &h[8..16] == b"WAVEfmt "
        && u16::from_le_bytes([h[20], h[21]]) == 0xFFFE
        && u16::from_le_bytes([h[22], h[23]]) == 1;
    if is_ext {
        f.seek(SeekFrom::Start(40))?;
        f.write_all(&4u32.to_le_bytes())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct EngineInfo {
    pub input_name: String,
    pub input_channel: u16,
    pub input_channels: u16,
    pub input_rate: u32,
    pub output_name: Option<String>,
    pub output_rate: Option<u32>,
    /// Why there is no live output although one was wanted (driver missing).
    pub output_error: Option<String>,
    pub buffer_frames: Option<u32>,
    pub est_latency_ms: f32,
}

pub struct Engine {
    _input: Stream,
    _output: Option<VirtualOutput>,
    shared: Arc<Shared>,
    rec_tx: mpsc::Sender<RecCmd>,
    rec_thread: Option<JoinHandle<()>>,
    settings_tx: HeapProd<ProcessingSettings>,
    processing: ProcessingSettings,
    monitor: String,
    buffer_frames: u32,
    sample_cons: HeapCons<f32>,
    /// The captured sample (raw voice), at the input sample rate.
    sample: Option<Arc<Vec<f32>>>,
    capture: Vec<f32>,
    /// Waveform columns of the sample being recorded, one per 10 ms of input,
    /// that the UI has not got yet; the running peak of the unfinished column.
    live_peaks: Vec<f32>,
    live_acc: (f32, usize),
    player: Option<Player>,
    recording_dir: PathBuf,
    current: Option<(RecordingPaths, Instant)>,
    pub info: EngineInfo,
}

fn err_counter(shared: Arc<Shared>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |_e| {
        shared.stream_errors.fetch_add(1, Ordering::Relaxed);
    }
}

fn stream_config(channels: u16, rate: u32, buffer_frames: u32) -> StreamConfig {
    StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: if buffer_frames > 0 { BufferSize::Fixed(buffer_frames) } else { BufferSize::Default },
    }
}

impl Engine {
    pub fn start(cfg: &Config) -> Result<Self> {
        let dev = &cfg.devices;
        let in_dev = find_device(&dev.input, true)?;
        let in_def = in_dev.default_input_config().context("input device has no input config")?;
        let in_channels = in_def.channels();
        let in_rate = in_def.sample_rate();
        if dev.input_channel == 0 || dev.input_channel > in_channels {
            bail!("input_channel {} is out of range: {} has {in_channels} channels", dev.input_channel, device_name(&in_dev));
        }
        let ch = (dev.input_channel - 1) as usize;
        let nch = in_channels as usize;

        // Live output always goes to our own driver's hidden source device, which feeds
        // the "Live Audio Rack" microphone. Without the driver the engine still records.
        let (out_dev, output_error) = if dev.live_output {
            match VirtualOutput::probe() {
                Ok(p) => (Some(p), None),
                Err(e) => (None, Some(format!("{e:#}"))),
            }
        } else {
            (None, None)
        };
        let out_rate = out_dev.map(|(_, rate)| rate);

        let shared = Arc::new(Shared::default());
        shared.drift_ratio.store(1.0f64.to_bits(), Ordering::Relaxed);

        // Ring buffers. Recording: 10 s of headroom for slow disks.
        let (mut rec_prod, rec_cons) = HeapRb::<(f32, f32)>::new(in_rate as usize * 10).split();
        let (mut out_prod, mut out_cons) = HeapRb::<f32>::new(in_rate as usize).split();

        let bf = if dev.buffer_frames > 0 { dev.buffer_frames } else { 512 };
        let target_fill = (dev.latency_ms * in_rate as f32 / 1000.0) as usize + 2 * bf as usize;

        let mut chain = Chain::new(&cfg.processing, in_rate as f32);
        // Live settings changes from the UI. The callback takes the newest one.
        let (settings_tx, mut settings_rx) = HeapRb::<ProcessingSettings>::new(64).split();
        // Raw samples for the sampler; the main thread drains it every tick.
        let (mut sample_prod, sample_cons) = HeapRb::<f32>::new(in_rate as usize * 2).split();
        let has_output = out_dev.is_some();
        let sh = shared.clone();
        let input_cb = move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let mut latest = None;
            while let Some(s) = settings_rx.try_pop() {
                latest = Some(s);
            }
            if let Some(s) = latest {
                chain.update(&s);
            }
            let mut pin = 0.0f32;
            let mut pout = 0.0f32;
            let rec = sh.recording.load(Ordering::Acquire);
            let bypass = sh.bypass.load(Ordering::Relaxed);
            let sampling = sh.sampling.load(Ordering::Acquire);
            let mut dropped = 0u64;
            for frame in data.chunks_exact(nch) {
                let x = frame[ch];
                let y = chain.process(x);
                pin = pin.max(x.abs());
                // The output meter shows what goes to the output: raw audio in bypass.
                let o = if bypass { x } else { y };
                pout = pout.max(o.abs());
                if has_output {
                    let _ = out_prod.try_push(o);
                }
                if rec && rec_prod.try_push((x, y)).is_err() {
                    dropped += 1;
                }
                if sampling {
                    let _ = sample_prod.try_push(x);
                }
            }
            // While the sampler plays, its own chain drives the meters.
            if !sh.playing.load(Ordering::Relaxed) {
                store_max(&sh.peak_in, pin);
                store_max(&sh.peak_out, pout);
                let r = chain.reduction();
                store_f32(&sh.gr_gate, r.gate);
                store_nr(&sh, &chain);
                store_f32(&sh.gr_peak, r.peak);
                store_f32(&sh.gr_warm, r.warm);
                store_f32(&sh.gr_lim, r.limiter);
            }
            if dropped > 0 {
                sh.rec_dropped.fetch_add(dropped, Ordering::Relaxed);
            }
        };

        // Some devices refuse the requested buffer size. Then use the device's own size.
        let in_frames = match in_def.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } if (*min..=*max).contains(&dev.buffer_frames) => dev.buffer_frames,
            _ => 0,
        };
        let input_stream = in_dev
            .build_input_stream::<f32, _, _>(
                stream_config(in_channels, in_rate, in_frames),
                input_cb,
                err_counter(shared.clone()),
                None,
            )
            .with_context(|| format!("cannot open input {}", device_name(&in_dev)))?;

        let output_stream = match out_dev {
            Some((dev_id, out_rate)) => {
                let mut reader = DriftReader::new(in_rate as f64 / out_rate as f64, target_fill, out_rate as f64);
                let sh = shared.clone();
                let render = move |m: &mut [f32]| {
                    let (u, o) = (reader.underruns, reader.overruns);
                    reader.read(&mut out_cons, m);
                    if reader.underruns != u {
                        sh.underruns.fetch_add(reader.underruns - u, Ordering::Relaxed);
                    }
                    if reader.overruns != o {
                        sh.overruns.fetch_add(reader.overruns - o, Ordering::Relaxed);
                    }
                    sh.drift_ratio.store(reader.current_ratio().to_bits(), Ordering::Relaxed);
                };
                Some(VirtualOutput::start(dev_id, dev.buffer_frames, Box::new(render))?)
            }
            None => None,
        };

        let (rec_tx, rec_rx) = mpsc::channel();
        let sh = shared.clone();
        let rec_thread = std::thread::Builder::new()
            .name("recorder".into())
            .spawn(move || recorder_thread(rec_cons, rec_rx, sh, in_rate))?;

        input_stream.play()?;

        let info = EngineInfo {
            input_name: device_name(&in_dev),
            input_channel: dev.input_channel,
            input_channels: in_channels,
            input_rate: in_rate,
            output_name: has_output.then(|| MIC_NAME.to_string()),
            output_error,
            output_rate: out_rate,
            buffer_frames: (dev.buffer_frames > 0).then_some(dev.buffer_frames),
            est_latency_ms: if has_output { target_fill as f32 * 1000.0 / in_rate as f32 + bf as f32 * 1000.0 / in_rate as f32 } else { 0.0 },
        };

        Ok(Self {
            _input: input_stream,
            _output: output_stream,
            shared,
            rec_tx,
            rec_thread: Some(rec_thread),
            settings_tx,
            processing: cfg.processing.clone(),
            monitor: dev.monitor.clone(),
            buffer_frames: dev.buffer_frames,
            sample_cons,
            sample: None,
            capture: Vec::new(),
            live_peaks: Vec::new(),
            live_acc: (0.0, 0),
            player: None,
            recording_dir: cfg.recording.directory_path(),
            current: None,
            info,
        })
    }

    pub fn is_recording(&self) -> bool {
        self.current.is_some()
    }

    pub fn recording_elapsed(&self) -> Option<Duration> {
        self.current.as_ref().map(|(_, t)| t.elapsed())
    }

    pub fn recording_dir(&self) -> &Path {
        &self.recording_dir
    }

    pub fn start_recording(&mut self) -> Result<RecordingPaths> {
        if self.current.is_some() {
            bail!("already recording");
        }
        let (tx, rx) = mpsc::channel();
        self.rec_tx.send(RecCmd::Start(self.recording_dir.clone(), tx)).map_err(|_| anyhow!("recorder thread stopped"))?;
        let paths = rx.recv_timeout(Duration::from_secs(5)).map_err(|_| anyhow!("recorder did not answer"))??;
        self.current = Some((paths.clone(), Instant::now()));
        Ok(paths)
    }

    /// Stops recording and returns the file paths and the recorded length in seconds.
    pub fn stop_recording(&mut self) -> Result<Option<(RecordingPaths, f64)>> {
        if self.current.take().is_none() {
            return Ok(None);
        }
        let (tx, rx) = mpsc::channel();
        self.rec_tx.send(RecCmd::Stop(tx)).map_err(|_| anyhow!("recorder thread stopped"))?;
        Ok(rx.recv_timeout(Duration::from_secs(10)).map_err(|_| anyhow!("recorder did not answer"))?)
    }

    /// Send new processing settings to the running chain. Returns false if the
    /// queue is full (the audio callback has not run for a while).
    pub fn update_processing(&mut self, s: &ProcessingSettings) -> bool {
        self.processing = s.clone();
        if let Some(p) = &mut self.player {
            let _ = p.settings_tx.try_push(s.clone());
        }
        self.settings_tx.try_push(s.clone()).is_ok()
    }

    // ----- sampler -----

    pub fn sampler_state(&self) -> SamplerState {
        let rate = self.info.input_rate as f64;
        if self.shared.sampling.load(Ordering::Relaxed) {
            SamplerState::Recording { secs: self.capture.len() as f64 / rate }
        } else if let Some(p) = &self.player {
            let len = self.sample.as_ref().map_or(1, |s| s.len().max(1));
            let (start, end) = self.trim();
            SamplerState::Playing {
                secs: len as f64 / rate,
                start,
                end,
                pos: (self.shared.play_pos.load(Ordering::Relaxed) as f64 / len as f64).min(1.0),
                raw: self.shared.play_raw.load(Ordering::Relaxed),
                device: p.device.clone(),
            }
        } else if let Some(s) = &self.sample {
            let (start, end) = self.trim();
            SamplerState::Ready { secs: s.len() as f64 / rate, start, end }
        } else {
            SamplerState::Empty
        }
    }

    /// Start capturing the raw input into memory. Stops playback first.
    pub fn start_sample(&mut self) {
        self.stop_play();
        while self.sample_cons.try_pop().is_some() {}
        self.capture = Vec::with_capacity(self.info.input_rate as usize * 20);
        self.live_peaks.clear();
        self.live_acc = (0.0, 0);
        self.shared.sampling.store(true, Ordering::Release);
    }

    pub fn is_sampling(&self) -> bool {
        self.shared.sampling.load(Ordering::Relaxed)
    }

    /// Add captured samples to the sample and to the live waveform.
    fn take_captured(&mut self) {
        let mut buf = [0.0f32; 4096];
        loop {
            let n = self.sample_cons.pop_slice(&mut buf);
            if n == 0 {
                break;
            }
            self.capture.extend_from_slice(&buf[..n]);
            for &x in &buf[..n] {
                let (m, c) = &mut self.live_acc;
                *m = m.max(x.abs());
                *c += 1;
                if *c >= self.info.input_rate as usize / PEAK_COLS_PER_SEC {
                    self.live_peaks.push(m.min(1.0));
                    self.live_acc = (0.0, 0);
                }
            }
        }
    }

    /// Waveform columns recorded since the previous call, one per 10 ms of input, 0..1. For drawing the sample while it records.
    pub fn take_live_peaks(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.live_peaks)
    }

    /// Move captured samples from the audio thread into memory. Call often (every
    /// tick). Stops by itself at the maximum length. Returns true when it stopped.
    pub fn pump_sample(&mut self) -> bool {
        if !self.shared.sampling.load(Ordering::Relaxed) {
            return false;
        }
        self.take_captured();
        if self.capture.len() >= self.info.input_rate as usize * MAX_SAMPLE_SECS {
            self.stop_sample();
            return true;
        }
        false
    }

    /// Stop capturing. Returns the sample length in seconds.
    pub fn stop_sample(&mut self) -> f64 {
        self.shared.sampling.store(false, Ordering::Release);
        // Let a callback that is in progress finish pushing its block.
        std::thread::sleep(Duration::from_millis(10));
        self.take_captured();
        self.live_peaks.clear();
        let mut s = std::mem::take(&mut self.capture);
        s.truncate(self.info.input_rate as usize * MAX_SAMPLE_SECS);
        fade_ends(&mut s, self.info.input_rate as usize / 100);
        let secs = s.len() as f64 / self.info.input_rate as f64;
        self.shared.loop_start.store(0, Ordering::Relaxed);
        self.shared.loop_end.store(s.len() as u64, Ordering::Relaxed);
        self.sample = (s.len() > self.info.input_rate as usize / 4).then(|| Arc::new(s));
        secs
    }

    /// The loop region as fractions of the sample, 0..1.
    pub fn trim(&self) -> (f64, f64) {
        let len = self.sample.as_ref().map_or(1, |s| s.len().max(1)) as f64;
        (
            self.shared.loop_start.load(Ordering::Relaxed) as f64 / len,
            self.shared.loop_end.load(Ordering::Relaxed) as f64 / len,
        )
    }

    /// Set the loop region from the trim handles, as fractions of the sample.
    /// The region is at least MIN_LOOP_SECS long. Works while the sample plays.
    pub fn set_trim(&self, start: f64, end: f64) {
        let Some(s) = &self.sample else { return };
        let len = s.len();
        let min = (self.info.input_rate as f64 * MIN_LOOP_SECS) as usize;
        let min = min.min(len);
        let mut a = (start.clamp(0.0, 1.0) * len as f64) as usize;
        let mut b = (end.clamp(0.0, 1.0) * len as f64) as usize;
        if b < a {
            std::mem::swap(&mut a, &mut b);
        }
        if b - a < min {
            b = (a + min).min(len);
            a = b - min;
        }
        // Order matters for the player: it never sees start > end.
        let sh = &self.shared;
        if a > sh.loop_end.load(Ordering::Relaxed) as usize {
            sh.loop_end.store(b as u64, Ordering::Relaxed);
            sh.loop_start.store(a as u64, Ordering::Relaxed);
        } else {
            sh.loop_start.store(a as u64, Ordering::Relaxed);
            sh.loop_end.store(b as u64, Ordering::Relaxed);
        }
    }

    /// Peak values of the sample for drawing its waveform, 0..1.
    pub fn sample_waveform(&self, points: usize) -> Vec<f32> {
        let Some(s) = &self.sample else { return Vec::new() };
        let chunk = (s.len() / points.max(1)).max(1);
        s.chunks(chunk).map(|c| c.iter().fold(0.0f32, |m, x| m.max(x.abs())).min(1.0)).collect()
    }

    /// Loop the sample through a copy of the chain to the monitor device.
    pub fn play(&mut self) -> Result<()> {
        if self.shared.sampling.load(Ordering::Relaxed) {
            self.stop_sample();
        }
        let sample = self.sample.clone().ok_or_else(|| anyhow!("record a sample first"))?;
        self.stop_play();
        let dev = find_device(&self.monitor, false)?;
        let def = dev.default_output_config().context("monitor device has no output config")?;
        let (och, orate) = (def.channels() as usize, def.sample_rate());
        let device = device_name(&dev);
        let in_rate = self.info.input_rate;
        // The chain runs once per output frame, so it must know the output rate:
        // filters and time constants are then right at any pair of rates.
        let mut chain = Chain::new(&self.processing, orate as f32);
        let (settings_tx, mut settings_rx) = HeapRb::<ProcessingSettings>::new(64).split();
        let sh = self.shared.clone();
        let start0 = sh.loop_start.load(Ordering::Relaxed);
        sh.play_pos.store(start0, Ordering::Relaxed);
        let step = in_rate as f64 / orate as f64;
        let mut pos = start0 as f64;
        // Short fades at the loop points, so a trimmed loop does not click.
        let fade = (in_rate as f64 * 0.005).max(1.0);
        let cb = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let mut latest = None;
            while let Some(s) = settings_rx.try_pop() {
                latest = Some(s);
            }
            if let Some(s) = latest {
                chain.update(&s);
            }
            let raw = sh.play_raw.load(Ordering::Relaxed);
            let len = sample.len();
            let end = (sh.loop_end.load(Ordering::Relaxed) as usize).clamp(1, len) as f64;
            let start = (sh.loop_start.load(Ordering::Relaxed) as f64).min(end - 1.0);
            if pos < start || pos >= end {
                pos = start;
            }
            let (mut pin, mut pout) = (0.0f32, 0.0f32);
            for frame in data.chunks_exact_mut(och) {
                // Linear interpolation covers a monitor running at another rate.
                let i = pos as usize;
                let f = (pos - i as f64) as f32;
                let g = ((pos - start) / fade).min((end - pos) / fade).min(1.0) as f32;
                let x = (sample[i] * (1.0 - f) + sample[(i + 1).min(len - 1)] * f) * g;
                pos += step;
                if pos >= end {
                    pos = start + (pos - end);
                }
                let y = chain.process(x);
                pin = pin.max(x.abs());
                pout = pout.max(y.abs());
                frame.fill(if raw { x } else { y });
            }
            sh.play_pos.store(pos as u64, Ordering::Relaxed);
            store_max(&sh.peak_in, pin);
            store_max(&sh.peak_out, if raw { pin } else { pout });
            let r = chain.reduction();
            store_f32(&sh.gr_gate, r.gate);
            store_nr(&sh, &chain);
            store_f32(&sh.gr_peak, r.peak);
            store_f32(&sh.gr_warm, r.warm);
            store_f32(&sh.gr_lim, r.limiter);
        };
        let stream = dev
            .build_output_stream::<f32, _, _>(
                stream_config(och as u16, orate, self.buffer_frames),
                cb,
                err_counter(self.shared.clone()),
                None,
            )
            .or_else(|_| {
                Err(anyhow!("cannot open monitor output {device}"))
            })?;
        stream.play()?;
        self.shared.playing.store(true, Ordering::Release);
        self.player = Some(Player { _stream: stream, settings_tx, device });
        Ok(())
    }

    pub fn stop_play(&mut self) {
        if self.player.take().is_some() {
            self.shared.playing.store(false, Ordering::Release);
        }
    }

    pub fn is_playing(&self) -> bool {
        self.player.is_some()
    }

    /// A/B: true plays the unprocessed sample.
    pub fn set_play_raw(&self, raw: bool) {
        self.shared.play_raw.store(raw, Ordering::Relaxed);
    }

    pub fn is_bypassed(&self) -> bool {
        self.shared.bypass.load(Ordering::Relaxed)
    }

    pub fn set_bypass(&self, on: bool) {
        self.shared.bypass.store(on, Ordering::Relaxed);
    }

    pub fn meters(&self) -> Meters {
        let s = &self.shared;
        let take = |a: &AtomicU32| lin_to_db(f32::from_bits(a.swap(0, Ordering::Relaxed)));
        Meters {
            in_peak_db: take(&s.peak_in),
            out_peak_db: take(&s.peak_out),
            gr_gate_db: load_f32(&s.gr_gate),
            nr: match s.nr_status.load(Ordering::Relaxed) {
                1 => crate::denoise::DenoiseStatus::Loading,
                2 => crate::denoise::DenoiseStatus::Active,
                3 => crate::denoise::DenoiseStatus::Error,
                _ => crate::denoise::DenoiseStatus::Off,
            },
            nr_load: load_f32(&s.nr_load),
            nr_delay_ms: load_f32(&s.nr_delay),
            gr_peak_db: load_f32(&s.gr_peak),
            gr_warm_db: load_f32(&s.gr_warm),
            gr_limiter_db: load_f32(&s.gr_lim),
            drift_ppm: (f64::from_bits(s.drift_ratio.load(Ordering::Relaxed))
                * self.info.output_rate.map_or(1.0, |o| o as f64 / self.info.input_rate as f64)
                - 1.0)
                * 1e6,
            underruns: s.underruns.load(Ordering::Relaxed),
            overruns: s.overruns.load(Ordering::Relaxed),
            rec_dropped: s.rec_dropped.load(Ordering::Relaxed),
            stream_errors: s.stream_errors.load(Ordering::Relaxed),
        }
    }
}

/// Longest sample the sampler keeps, in seconds.
pub const MAX_SAMPLE_SECS: usize = 60;
/// Shortest loop the trim handles allow, in seconds.
pub const MIN_LOOP_SECS: f64 = 0.1;
/// Live waveform columns per second of sample, at any input sample rate.
pub const PEAK_COLS_PER_SEC: usize = 100;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum SamplerState {
    Empty,
    Recording { secs: f64 },
    Ready { secs: f64, start: f64, end: f64 },
    Playing { secs: f64, start: f64, end: f64, pos: f64, raw: bool, device: String },
}

struct Player {
    _stream: Stream,
    settings_tx: HeapProd<ProcessingSettings>,
    device: String,
}

/// Short fades at both ends, so the loop point does not click.
fn fade_ends(s: &mut [f32], n: usize) {
    let n = n.min(s.len() / 2);
    let len = s.len();
    for i in 0..n {
        let g = i as f32 / n as f32;
        s[i] *= g;
        s[len - 1 - i] *= g;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop_play();
        let _ = self.stop_recording();
        let _ = self.rec_tx.send(RecCmd::Shutdown);
        if let Some(t) = self.rec_thread.take() {
            let _ = t.join();
        }
    }
}

fn store_nr(sh: &Shared, chain: &Chain) {
    use crate::denoise::DenoiseStatus as D;
    let i = chain.denoise_info();
    let st = match i.status {
        D::Off => 0,
        D::Loading => 1,
        D::Active => 2,
        D::Error => 3,
    };
    sh.nr_status.store(st, Ordering::Relaxed);
    store_f32(&sh.nr_load, i.load);
    store_f32(&sh.nr_delay, i.delay_ms);
}
