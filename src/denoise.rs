//! AI noise reduction (NR-1).
//!
//! The models are too slow and allocate too much to run in the audio callback, so a
//! worker thread runs them. The audio callback only pushes samples into one ring buffer
//! and pulls the cleaned samples from another. The worker converts the sample rate to
//! the model's rate and back.
//!
//! Two models are offered so that they can be compared:
//! - DeepFilterNet3 (48 kHz, full band, about 30 ms model delay)
//! - Hush (16 kHz, so the cleaned voice has no content above 8 kHz; 10 ms model delay)

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DenoiseModel {
    #[default]
    DeepFilter,
    Hush,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DenoiseSettings {
    pub enabled: bool,
    pub model: DenoiseModel,
    /// The most the model may turn the noise down, in dB. 100 means no limit.
    pub reduction_db: f32,
}

impl Default for DenoiseSettings {
    fn default() -> Self {
        // Off by default: it adds delay and uses the processor.
        Self { enabled: false, model: DenoiseModel::DeepFilter, reduction_db: 100.0 }
    }
}

/// Worker state that the UI can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DenoiseStatus {
    Off,
    Loading,
    Active,
    Error,
}

#[derive(Default)]
struct Shared {
    /// Set by the audio side: the worker must process.
    active: AtomicBool,
    stop: AtomicBool,
    model: AtomicU8,
    reduction_db: AtomicU32,
    /// 0 off, 1 loading, 2 active, 3 error.
    status: AtomicU8,
    /// Processing time per second of audio, in per mille.
    load_permille: AtomicU32,
    /// Model and resampler delay in samples of the chain rate.
    worker_delay: AtomicU32,
    underruns: AtomicU32,
}

/// Snapshot for the meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DenoiseInfo {
    pub status: DenoiseStatus,
    /// Share of one processor core that the model uses, 0.0 to 1.0.
    pub load: f32,
    /// Total added delay in milliseconds.
    pub delay_ms: f32,
    pub underruns: u32,
}

/// What the processing chain needs from a noise reducer. The chain only knows this
/// trait, so a program that never calls [`install`] does not link the models (the
/// command line tool stays small).
pub trait NoiseReducer: Send + std::fmt::Debug {
    fn update(&mut self, s: &DenoiseSettings);
    fn process(&mut self, x: f32) -> f32;
    fn info(&self) -> DenoiseInfo;
}

type Factory = fn(&DenoiseSettings, f32) -> Box<dyn NoiseReducer>;
static FACTORY: std::sync::OnceLock<Factory> = std::sync::OnceLock::new();

/// Make NR-1 available to every chain created after this call.
pub fn install() {
    let _ = FACTORY.set(|s, sr| Box::new(Denoiser::new(s, sr)));
}

/// A noise reducer for a new chain, if [`install`] was called. Not for the audio callback.
pub fn make(s: &DenoiseSettings, sample_rate: f32) -> Option<Box<dyn NoiseReducer>> {
    FACTORY.get().map(|f| f(s, sample_rate))
}

impl NoiseReducer for Denoiser {
    fn update(&mut self, s: &DenoiseSettings) {
        Denoiser::update(self, s)
    }
    fn process(&mut self, x: f32) -> f32 {
        Denoiser::process(self, x)
    }
    fn info(&self) -> DenoiseInfo {
        Denoiser::info(self)
    }
}

#[derive(PartialEq, Clone, Copy)]
enum St {
    Off,
    Priming,
    On,
}

/// The audio-callback side. Does not allocate or lock.
pub struct Denoiser {
    sh: Arc<Shared>,
    to_worker: HeapProd<f32>,
    from_worker: HeapCons<f32>,
    want_on: bool,
    st: St,
    gain: f32,
    step: f32,
    /// Samples to buffer before the cleaned signal starts. Grows after an underrun.
    prime: usize,
    prime_max: usize,
    sample_rate: f32,
}

impl std::fmt::Debug for Denoiser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Denoiser").field("on", &self.want_on).finish()
    }
}

impl Denoiser {
    /// Starts the worker thread. Call this outside the audio callback.
    pub fn new(s: &DenoiseSettings, sample_rate: f32) -> Self {
        let sr = sample_rate as usize;
        let (to_worker, worker_in) = HeapRb::<f32>::new(sr).split();
        let (worker_out, from_worker) = HeapRb::<f32>::new(sr).split();
        let sh = Arc::new(Shared::default());
        let wsh = sh.clone();
        std::thread::Builder::new()
            .name("nr-1".into())
            .spawn(move || worker(wsh, worker_in, worker_out, sr))
            .expect("cannot start the noise reduction thread");
        let mut d = Self {
            sh,
            to_worker,
            from_worker,
            want_on: false,
            st: St::Off,
            gain: 1.0,
            step: 1.0 / (0.005 * sample_rate),
            prime: (0.020 * sample_rate) as usize,
            prime_max: (0.080 * sample_rate) as usize,
            sample_rate,
        };
        d.update(s);
        d
    }

    /// Apply new settings. Safe in the audio callback.
    pub fn update(&mut self, s: &DenoiseSettings) {
        self.want_on = s.enabled;
        self.sh.model.store(s.model as u8, Ordering::Relaxed);
        self.sh.reduction_db.store(s.reduction_db.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        match self.st {
            St::Off => {
                if self.want_on {
                    self.gain = (self.gain - self.step).max(0.0);
                    if self.gain == 0.0 {
                        // Throw away anything left from an earlier run, then start.
                        self.from_worker.skip(self.from_worker.occupied_len());
                        self.sh.active.store(true, Ordering::Release);
                        self.st = St::Priming;
                    }
                } else {
                    self.gain = (self.gain + self.step).min(1.0);
                    // The worker may still push a few samples after it was stopped.
                    if !self.from_worker.is_empty() {
                        self.from_worker.skip(self.from_worker.occupied_len());
                    }
                }
                x * self.gain
            }
            St::Priming => {
                if !self.want_on {
                    self.stop_worker();
                    return 0.0;
                }
                let _ = self.to_worker.try_push(x);
                if self.from_worker.occupied_len() >= self.prime {
                    self.st = St::On;
                }
                0.0
            }
            St::On => {
                let _ = self.to_worker.try_push(x);
                let y = match self.from_worker.try_pop() {
                    Some(y) => y,
                    None => {
                        // The worker fell behind. Buffer more and start again.
                        self.sh.underruns.fetch_add(1, Ordering::Relaxed);
                        self.prime = (self.prime + (0.005 * self.sample_rate) as usize).min(self.prime_max);
                        self.st = St::Priming;
                        self.gain = 0.0;
                        return 0.0;
                    }
                };
                if self.want_on {
                    self.gain = (self.gain + self.step).min(1.0);
                } else {
                    self.gain = (self.gain - self.step).max(0.0);
                    if self.gain == 0.0 {
                        self.stop_worker();
                    }
                }
                y * self.gain
            }
        }
    }

    fn stop_worker(&mut self) {
        self.sh.active.store(false, Ordering::Release);
        self.st = St::Off;
        self.gain = 0.0;
    }

    pub fn info(&self) -> DenoiseInfo {
        let status = match self.sh.status.load(Ordering::Relaxed) {
            1 => DenoiseStatus::Loading,
            2 => DenoiseStatus::Active,
            3 => DenoiseStatus::Error,
            _ => DenoiseStatus::Off,
        };
        let buffered = if self.st == St::On { self.from_worker.occupied_len() } else { 0 };
        let delay = self.sh.worker_delay.load(Ordering::Relaxed) as usize + buffered;
        DenoiseInfo {
            status: if self.want_on { status } else { DenoiseStatus::Off },
            load: self.sh.load_permille.load(Ordering::Relaxed) as f32 / 1000.0,
            delay_ms: if self.want_on { delay as f32 * 1000.0 / self.sample_rate } else { 0.0 },
            underruns: self.sh.underruns.load(Ordering::Relaxed),
        }
    }
}

impl Drop for Denoiser {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
    }
}

// ---------------------------------------------------------------------------
// Worker
// ---------------------------------------------------------------------------

/// One model instance at its own sample rate, processing whole frames.
trait Model {
    fn rate(&self) -> usize;
    fn hop(&self) -> usize;
    fn delay(&self) -> usize;
    fn set_reduction(&mut self, db: f32);
    fn process(&mut self, input: &[f32], out: &mut [f32]);
}

struct DeepFilter(deep_filter_rt::tract::DfTract);

impl Model for DeepFilter {
    fn rate(&self) -> usize {
        self.0.sr
    }
    fn hop(&self) -> usize {
        self.0.hop_size
    }
    fn delay(&self) -> usize {
        self.0.delay()
    }
    fn set_reduction(&mut self, db: f32) {
        self.0.set_atten_lim(db.max(0.5));
    }
    fn process(&mut self, input: &[f32], out: &mut [f32]) {
        let n = input.len();
        let noisy = ndarray::ArrayView2::from_shape((1, n), input).expect("frame shape");
        let enh = ndarray::ArrayViewMut2::from_shape((1, n), out).expect("frame shape");
        if self.0.process(noisy, enh).is_err() {
            out.copy_from_slice(input);
        }
    }
}

struct Hush(hush_vani::HushStream);

impl Model for Hush {
    fn rate(&self) -> usize {
        hush_vani::Hush::SAMPLE_RATE as usize
    }
    fn hop(&self) -> usize {
        hush_vani::Hush::FRAME_SAMPLES
    }
    fn delay(&self) -> usize {
        hush_vani::Hush::LATENCY_SAMPLES
    }
    fn set_reduction(&mut self, db: f32) {
        self.0.set_atten_lim_db(if db >= 100.0 { None } else { Some(db.max(0.5)) });
    }
    fn process(&mut self, input: &[f32], out: &mut [f32]) {
        self.0.process_frame(input, out);
    }
}

fn load(kind: u8) -> anyhow::Result<Box<dyn Model>> {
    if kind == DenoiseModel::Hush as u8 {
        let h = hush_vani::Hush::new().map_err(|e| anyhow::anyhow!("{e:?}"))?;
        Ok(Box::new(Hush(hush_vani::HushStream::new(Arc::new(h)))))
    } else {
        use deep_filter_rt::tract::{DfParams, DfTract, RuntimeParams};
        Ok(Box::new(DeepFilter(DfTract::new(DfParams::default(), &RuntimeParams::default_with_ch(1))?)))
    }
}

/// A mono fixed-ratio resampler that takes any number of samples.
struct Resampler {
    rs: Option<rubato::Fft<f32>>,
    pending: Vec<f32>,
    out: Vec<f32>,
}

impl Resampler {
    fn new(from: usize, to: usize) -> Self {
        let rs = (from != to).then(|| {
            rubato::Fft::<f32>::new(from, to, 160, 1, rubato::FixedSync::Both).expect("resampler")
        });
        Self { rs, pending: Vec::new(), out: Vec::new() }
    }

    fn delay(&self) -> usize {
        use rubato::Resampler as _;
        self.rs.as_ref().map_or(0, |r| r.output_delay() + r.input_frames_next())
    }

    /// Appends the converted samples of `input` to `dst`.
    fn push(&mut self, input: &[f32], dst: &mut Vec<f32>) {
        use rubato::audioadapter_buffers::direct::InterleavedSlice;
        use rubato::Resampler as _;
        let Some(rs) = &mut self.rs else {
            dst.extend_from_slice(input);
            return;
        };
        self.pending.extend_from_slice(input);
        let need = rs.input_frames_next();
        let make = rs.output_frames_next();
        self.out.resize(make, 0.0);
        let mut used = 0;
        while self.pending.len() - used >= need {
            let inp = InterleavedSlice::new(&self.pending[used..used + need], 1, need).expect("input");
            let mut outp = InterleavedSlice::new_mut(&mut self.out[..], 1, make).expect("output");
            let (_, written) = rs.process_into_buffer(&inp, &mut outp, None).expect("resample");
            dst.extend_from_slice(&self.out[..written]);
            used += need;
        }
        self.pending.drain(..used);
    }
}

struct Pipeline {
    kind: u8,
    model: Box<dyn Model>,
    down: Resampler,
    up: Resampler,
    reduction: f32,
    at_model_rate: Vec<f32>,
    cleaned: Vec<f32>,
    back: Vec<f32>,
    frame_out: Vec<f32>,
}

impl Pipeline {
    fn new(kind: u8, rate: usize) -> anyhow::Result<Self> {
        let model = load(kind)?;
        let mr = model.rate();
        let hop = model.hop();
        Ok(Self {
            kind,
            down: Resampler::new(rate, mr),
            up: Resampler::new(mr, rate),
            model,
            reduction: f32::NAN,
            at_model_rate: Vec::new(),
            cleaned: Vec::new(),
            back: Vec::new(),
            frame_out: vec![0.0; hop],
        })
    }

    /// Delay in samples at the chain rate.
    fn delay(&self, rate: usize) -> usize {
        let mr = self.model.rate();
        self.down.delay() * rate / mr + (self.model.delay() + self.model.hop()) * rate / mr + self.up.delay()
    }

    fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.down.push(input, &mut self.at_model_rate);
        let hop = self.model.hop();
        let mut used = 0;
        self.cleaned.clear();
        while self.at_model_rate.len() - used >= hop {
            self.model.process(&self.at_model_rate[used..used + hop], &mut self.frame_out);
            self.cleaned.extend_from_slice(&self.frame_out);
            used += hop;
        }
        self.at_model_rate.drain(..used);
        self.back.clear();
        let cleaned = std::mem::take(&mut self.cleaned);
        self.up.push(&cleaned, &mut self.back);
        self.cleaned = cleaned;
        out.extend_from_slice(&self.back);
    }
}

fn worker(sh: Arc<Shared>, mut input: HeapCons<f32>, mut output: HeapProd<f32>, rate: usize) {
    let mut pipe: Option<Pipeline> = None;
    let mut running = false;
    let mut buf = vec![0.0f32; rate];
    let mut out = Vec::with_capacity(rate);
    let (mut busy, mut audio, mut since) = (Duration::ZERO, 0usize, Instant::now());
    while !sh.stop.load(Ordering::Acquire) {
        if !sh.active.load(Ordering::Acquire) {
            if running {
                // Start from silence next time: no old model state, no old samples.
                running = false;
                pipe = None;
                input.skip(input.occupied_len());
                sh.status.store(0, Ordering::Relaxed);
                sh.load_permille.store(0, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        let kind = sh.model.load(Ordering::Relaxed);
        if pipe.as_ref().is_none_or(|p| p.kind != kind) {
            sh.status.store(1, Ordering::Relaxed);
            match Pipeline::new(kind, rate) {
                Ok(p) => {
                    sh.worker_delay.store(p.delay(rate) as u32, Ordering::Relaxed);
                    pipe = Some(p);
                    sh.status.store(2, Ordering::Relaxed);
                }
                Err(e) => {
                    eprintln!("noise reduction model failed to load: {e:#}");
                    sh.status.store(3, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
            // Samples that came in while the model loaded are too old now.
            input.skip(input.occupied_len());
        }
        running = true;
        let p = pipe.as_mut().expect("pipeline");
        let red = f32::from_bits(sh.reduction_db.load(Ordering::Relaxed));
        if red != p.reduction {
            p.model.set_reduction(red);
            p.reduction = red;
        }
        let n = input.pop_slice(&mut buf);
        if n == 0 {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        let t = Instant::now();
        out.clear();
        p.run(&buf[..n], &mut out);
        busy += t.elapsed();
        audio += n;
        let _ = output.push_slice(&out);
        if since.elapsed() > Duration::from_millis(500) && audio > 0 {
            let audio_secs = audio as f64 / rate as f64;
            sh.load_permille.store((busy.as_secs_f64() / audio_secs * 1000.0) as u32, Ordering::Relaxed);
            (busy, audio, since) = (Duration::ZERO, 0, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(model: DenoiseModel, rate: f32) -> (Vec<f32>, Vec<f32>, DenoiseInfo) {
        let s = DenoiseSettings { enabled: true, model, reduction_db: 100.0 };
        let mut d = Denoiser::new(&s, rate);
        // A voice-like tone in bursts plus steady noise, in 10 ms blocks like a sound card.
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        let block = (rate / 100.0) as usize;
        let (mut xin, mut yout) = (Vec::new(), Vec::new());
        for b in 0..400 {
            for i in 0..block {
                let t = (b * block + i) as f32 / rate;
                let voice = if (t * 2.0).fract() < 0.5 { 0.3 * (2.0 * std::f32::consts::PI * 220.0 * t).sin() } else { 0.0 };
                let x = voice + 0.05 * noise();
                xin.push(x);
                yout.push(d.process(x));
            }
            // Real time: the worker runs while the sound card waits for the next block.
            std::thread::sleep(Duration::from_millis(10));
        }
        let info = d.info();
        (xin, yout, info)
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Noise level in the pauses of the last second: the voice is on in the first half
    /// of every 0.5 s, so measure 0.3 to 0.45 s into each cycle (after any delay).
    fn pause_rms(y: &[f32], rate: f32) -> f32 {
        let n = y.len();
        let start = n - rate as usize;
        let mut v = Vec::new();
        for (i, &s) in y.iter().enumerate().skip(start) {
            let ph = (i as f32 / rate * 2.0).fract();
            if (0.75..0.95).contains(&ph) {
                v.push(s);
            }
        }
        rms(&v)
    }

    #[test]
    #[ignore = "loads the model and runs for 4 s in real time"]
    fn deepfilter_turns_down_noise_at_44k() {
        let (x, y, info) = run(DenoiseModel::DeepFilter, 44_100.0);
        let (nx, ny) = (pause_rms(&x, 44_100.0), pause_rms(&y, 44_100.0));
        eprintln!("{info:?} noise in {nx:.4} out {ny:.4}");
        assert_eq!(info.status, DenoiseStatus::Active);
        assert!(ny < nx * 0.2, "noise only went from {nx} to {ny}");
        // The test tone is not speech, so the model may remove it too. Speech is checked
        // with real recordings in examples/denoise_check.rs.
    }

    #[test]
    #[ignore = "loads the model and runs for 4 s in real time"]
    fn hush_turns_down_noise_at_48k() {
        let (x, y, info) = run(DenoiseModel::Hush, 48_000.0);
        let (nx, ny) = (pause_rms(&x, 48_000.0), pause_rms(&y, 48_000.0));
        eprintln!("{info:?} noise in {nx:.4} out {ny:.4}");
        assert_eq!(info.status, DenoiseStatus::Active);
        assert!(ny < nx * 0.2, "noise only went from {nx} to {ny}");
    }
}
