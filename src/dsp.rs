//! Real-time voice processing chain:
//!
//! input gain -> high-pass -> peak compressor (fast) -> warm compressor (slow, analog style)
//! -> saturation -> limiter
//!
//! Everything here is allocation-free after construction, so it is safe to run
//! inside the Core Audio callback.

use serde::{Deserialize, Serialize};

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[inline]
pub fn lin_to_db(lin: f32) -> f32 {
    20.0 * lin.max(1e-9).log10()
}

/// One-pole smoothing coefficient for a time constant in milliseconds.
fn time_coef(ms: f32, sample_rate: f32) -> f32 {
    if ms <= 0.0 {
        0.0
    } else {
        (-1.0 / (ms * 0.001 * sample_rate)).exp()
    }
}

/// Soft-knee "amount over threshold" in dB. Below the knee it is 0, above it is `over`,
/// and inside the knee it rises along a quadratic curve.
#[inline]
fn soft_over(over: f32, knee: f32) -> f32 {
    if knee <= 0.0 {
        over.max(0.0)
    } else if 2.0 * over < -knee {
        0.0
    } else if 2.0 * over > knee {
        over
    } else {
        (over + knee / 2.0).powi(2) / (2.0 * knee)
    }
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Noise gate. It lets the sound through only while you speak, and turns the
/// background down by `range_db` in the pauses.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GateSettings {
    pub enabled: bool,
    /// The gate opens when the level goes above this.
    pub threshold_db: f32,
    /// How much the closed gate turns the sound down, in dB (positive).
    pub range_db: f32,
    pub attack_ms: f32,
    /// How long the gate stays open after the level falls under the threshold.
    pub hold_ms: f32,
    pub release_ms: f32,
}

impl Default for GateSettings {
    fn default() -> Self {
        // Off by default: a threshold that is too high cuts quiet words.
        Self { enabled: false, threshold_db: -50.0, range_db: 30.0, attack_ms: 1.0, hold_ms: 150.0, release_ms: 200.0 }
    }
}

/// Three-band EQ for gentle tone shaping. Each band is limited to +-6 dB.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EqSettings {
    pub enabled: bool,
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
}

impl Default for EqSettings {
    fn default() -> Self {
        // On and flat: a flat EQ does not change the sound.
        Self { enabled: true, low_db: 0.0, mid_db: 0.0, high_db: 0.0 }
    }
}

/// Fast peak compressor. Catches sudden loud peaks before the warm stage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PeakCompressorSettings {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for PeakCompressorSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -12.0,
            ratio: 8.0,
            knee_db: 3.0,
            attack_ms: 0.3,
            release_ms: 50.0,
            makeup_db: 0.0,
        }
    }
}

/// Slow, smooth compressor modelled loosely on optical studio compressors:
/// RMS detection, feedback topology, wide soft knee and program-dependent release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WarmCompressorSettings {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    /// RMS detector window.
    pub rms_ms: f32,
    pub attack_ms: f32,
    /// Release after short bursts of compression.
    pub release_fast_ms: f32,
    /// Release after long, sustained compression.
    pub release_slow_ms: f32,
    pub makeup_db: f32,
}

impl Default for WarmCompressorSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -26.0,
            ratio: 2.5,
            knee_db: 12.0,
            rms_ms: 25.0,
            attack_ms: 15.0,
            release_fast_ms: 120.0,
            release_slow_ms: 1500.0,
            makeup_db: 6.0,
        }
    }
}

/// Gentle tube-style saturation. Asymmetric curve gives mostly 2nd harmonics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SaturationSettings {
    pub enabled: bool,
    /// How hard the signal is pushed into the curve. 0 dB = very subtle.
    pub drive_db: f32,
    /// Asymmetry, 0.0 to 0.5. More = more even harmonics.
    pub asymmetry: f32,
    /// Dry/wet mix, 0.0 to 1.0.
    pub mix: f32,
}

impl Default for SaturationSettings {
    fn default() -> Self {
        Self { enabled: true, drive_db: 4.0, asymmetry: 0.15, mix: 1.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LimiterSettings {
    pub enabled: bool,
    pub ceiling_db: f32,
    pub release_ms: f32,
}

impl Default for LimiterSettings {
    fn default() -> Self {
        Self { enabled: true, ceiling_db: -1.0, release_ms: 60.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProcessingSettings {
    /// When false, the preamp stage (input gain and high-pass) is bypassed.
    pub preamp_enabled: bool,
    pub input_gain_db: f32,
    /// High-pass cutoff in Hz. 0 disables the filter.
    pub highpass_hz: f32,
    pub gate: GateSettings,
    pub peak_compressor: PeakCompressorSettings,
    pub warm_compressor: WarmCompressorSettings,
    pub saturation: SaturationSettings,
    pub eq: EqSettings,
    pub limiter: LimiterSettings,
    /// Final volume after the whole chain, in dB. At most 0 dB: a boost after the
    /// limiter would push the peaks over its ceiling.
    pub output_volume_db: f32,
    /// Positions of the simple-view knobs. The audio code does not use them: the
    /// rack window turns them into the settings of the units below.
    pub simple: SimpleSettings,
}

/// The two knobs of the simple view, each from 0 to 10.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SimpleSettings {
    pub compression: f32,
    pub warmth: f32,
}

impl Default for SimpleSettings {
    fn default() -> Self {
        Self { compression: 5.0, warmth: 4.0 }
    }
}

/// Highest output volume. See `ProcessingSettings::output_volume_db`.
pub const MAX_OUTPUT_VOLUME_DB: f32 = 0.0;

impl Default for ProcessingSettings {
    fn default() -> Self {
        Self {
            preamp_enabled: true,
            input_gain_db: 0.0,
            highpass_hz: 80.0,
            gate: Default::default(),
            peak_compressor: Default::default(),
            warm_compressor: Default::default(),
            saturation: Default::default(),
            eq: Default::default(),
            limiter: Default::default(),
            output_volume_db: 0.0,
            simple: Default::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Biquad (RBJ cookbook)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn passthrough() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 }
    }

    /// Butterworth high-pass.
    pub fn highpass(cutoff_hz: f32, sample_rate: f32) -> Self {
        if cutoff_hz <= 0.0 {
            return Self::passthrough();
        }
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let w0 = 2.0 * std::f32::consts::PI * cutoff_hz / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos) / 2.0) / a0,
            b1: (-(1.0 + cos)) / a0,
            b2: ((1.0 + cos) / 2.0) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// RBJ shelf or bell. `kind`: 0 low shelf, 1 bell, 2 high shelf. `q_or_slope` is the
    /// shelf slope (1 = steepest without overshoot) or the bell's Q.
    fn eq_band(kind: u8, freq: f32, gain_db: f32, q_or_slope: f32, sample_rate: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2);
        if kind == 1 {
            let alpha = sin / (2.0 * q_or_slope);
            (b0, b1, b2) = (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a);
            (a0, a1, a2) = (1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a);
        } else {
            let alpha = sin / 2.0 * ((a + 1.0 / a) * (1.0 / q_or_slope - 1.0) + 2.0).sqrt();
            let k = 2.0 * a.sqrt() * alpha;
            let sg = if kind == 0 { -1.0 } else { 1.0 };
            // Low and high shelf differ only in the sign of the cos terms.
            b0 = a * ((a + 1.0) + sg * (a - 1.0) * cos + k);
            b1 = -2.0 * sg * a * ((a - 1.0) + sg * (a + 1.0) * cos);
            b2 = a * ((a + 1.0) + sg * (a - 1.0) * cos - k);
            a0 = (a + 1.0) - sg * (a - 1.0) * cos + k;
            a1 = 2.0 * sg * ((a - 1.0) - sg * (a + 1.0) * cos);
            a2 = (a + 1.0) - sg * (a - 1.0) * cos - k;
        }
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, z1: 0.0, z2: 0.0 }
    }

    /// Take the coefficients of `n` and keep this filter's state: no click on a change.
    fn set_coefs(&mut self, n: &Self) {
        (self.b0, self.b1, self.b2, self.a1, self.a2) = (n.b0, n.b1, n.b2, n.a1, n.a2);
    }

    /// Change the cutoff and keep the filter state, so a live change does not click.
    pub fn set_highpass(&mut self, cutoff_hz: f32, sample_rate: f32) {
        let n = Self::highpass(cutoff_hz, sample_rate);
        (self.b0, self.b1, self.b2, self.a1, self.a2) = (n.b0, n.b1, n.b2, n.a1, n.a2);
    }

    /// Transposed direct form II.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

// ---------------------------------------------------------------------------
// Three-band EQ (gentle shelves and a wide bell, limited to +-6 dB)
// ---------------------------------------------------------------------------

pub const EQ_MAX_DB: f32 = 6.0;
const EQ_LOW_HZ: f32 = 100.0;
const EQ_MID_HZ: f32 = 1200.0;
const EQ_HIGH_HZ: f32 = 8000.0;
/// Shelf slope below 1: a long, soft transition, so a boost does not boom or hiss.
const EQ_SHELF_SLOPE: f32 = 0.6;
/// A wide bell (about two octaves) that moves the body of the voice, not one tone.
const EQ_MID_Q: f32 = 0.5;

#[derive(Debug, Clone)]
pub struct Eq {
    bands: [Biquad; 3],
}

impl Eq {
    pub fn new(s: &EqSettings, sample_rate: f32) -> Self {
        let mut e = Self { bands: [Biquad::passthrough(), Biquad::passthrough(), Biquad::passthrough()] };
        e.update(s, sample_rate);
        e
    }

    pub fn update(&mut self, s: &EqSettings, sample_rate: f32) {
        let c = |g: f32| g.clamp(-EQ_MAX_DB, EQ_MAX_DB);
        // Keep the high shelf under the Nyquist frequency at low sample rates.
        let high = EQ_HIGH_HZ.min(sample_rate * 0.4);
        self.bands[0].set_coefs(&Biquad::eq_band(0, EQ_LOW_HZ, c(s.low_db), EQ_SHELF_SLOPE, sample_rate));
        self.bands[1].set_coefs(&Biquad::eq_band(1, EQ_MID_HZ, c(s.mid_db), EQ_MID_Q, sample_rate));
        self.bands[2].set_coefs(&Biquad::eq_band(2, high, c(s.high_db), EQ_SHELF_SLOPE, sample_rate));
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.bands[0].process(x);
        let y = self.bands[1].process(y);
        self.bands[2].process(y)
    }
}

// ---------------------------------------------------------------------------
// Noise gate (peak detection with hysteresis and hold, gain smoothed in dB)
// ---------------------------------------------------------------------------

/// The gate closes this many dB under the threshold, so a level that hovers
/// around the threshold does not make the gate flutter.
const GATE_HYSTERESIS_DB: f32 = 6.0;

#[derive(Debug, Clone)]
pub struct Gate {
    open_lin: f32,
    close_lin: f32,
    floor_db: f32,
    det_rel: f32,
    att: f32,
    rel: f32,
    hold: u32,
    env: f32,
    hold_left: u32,
    open: bool,
    gain_db: f32,
}

impl Gate {
    pub fn new(s: &GateSettings, sample_rate: f32) -> Self {
        let mut g = Self {
            open_lin: 0.0,
            close_lin: 0.0,
            floor_db: 0.0,
            // 30 ms: slow enough that the level does not dip between the waves of a
            // low voice (a 100 Hz voice has 10 ms between peaks).
            det_rel: time_coef(30.0, sample_rate),
            att: 0.0,
            rel: 0.0,
            hold: 0,
            env: 0.0,
            hold_left: 0,
            open: false,
            gain_db: 0.0,
        };
        g.update(s, sample_rate);
        // Start closed, so the first breath of noise is not let through.
        g.gain_db = g.floor_db;
        g
    }

    /// Change the settings live and keep the gate state.
    pub fn update(&mut self, s: &GateSettings, sample_rate: f32) {
        self.open_lin = db_to_lin(s.threshold_db);
        self.close_lin = db_to_lin(s.threshold_db - GATE_HYSTERESIS_DB);
        self.floor_db = -s.range_db.abs();
        self.att = time_coef(s.attack_ms, sample_rate);
        self.rel = time_coef(s.release_ms, sample_rate);
        self.hold = (s.hold_ms.max(0.0) * sample_rate / 1000.0) as u32;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        // Peak follower: rises at once, falls in about 30 ms.
        let a = x.abs();
        self.env = if a > self.env { a } else { self.det_rel * self.env };
        if self.env > self.open_lin {
            self.open = true;
            self.hold_left = self.hold;
        } else if self.env < self.close_lin {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        }
        let (target, coef) = if self.open { (0.0, self.att) } else { (self.floor_db, self.rel) };
        self.gain_db = coef * self.gain_db + (1.0 - coef) * target;
        x * db_to_lin(self.gain_db)
    }

    /// How much the gate turns the sound down now, in dB (<= 0).
    pub fn reduction_db(&self) -> f32 {
        self.gain_db
    }
}

// ---------------------------------------------------------------------------
// Peak compressor (feed-forward, peak detection, fast)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PeakCompressor {
    s: PeakCompressorSettings,
    att: f32,
    rel: f32,
    env_db: f32,
    makeup: f32,
}

impl PeakCompressor {
    pub fn new(s: &PeakCompressorSettings, sample_rate: f32) -> Self {
        Self {
            att: time_coef(s.attack_ms, sample_rate),
            rel: time_coef(s.release_ms, sample_rate),
            env_db: 0.0,
            makeup: db_to_lin(s.makeup_db),
            s: s.clone(),
        }
    }

    /// Change the settings live and keep the envelope.
    pub fn update(&mut self, s: &PeakCompressorSettings, sample_rate: f32) {
        let env = self.env_db;
        *self = Self::new(s, sample_rate);
        self.env_db = env;
    }

    /// Static curve: gain reduction in dB (<= 0) for an input level in dB.
    pub fn gain_reduction_db(&self, x_db: f32) -> f32 {
        let r = self.s.ratio.max(1.0);
        -(1.0 - 1.0 / r) * soft_over(x_db - self.s.threshold_db, self.s.knee_db)
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let target = self.gain_reduction_db(lin_to_db(x.abs()));
        let c = if target < self.env_db { self.att } else { self.rel };
        self.env_db = c * self.env_db + (1.0 - c) * target;
        x * db_to_lin(self.env_db) * self.makeup
    }

    pub fn reduction_db(&self) -> f32 {
        self.env_db
    }
}

// ---------------------------------------------------------------------------
// Warm compressor (feedback, RMS, program-dependent release)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WarmCompressor {
    threshold: f32,
    slope: f32,
    knee: f32,
    rms_coef: f32,
    att: f32,
    rel_fast: f32,
    rel_slow: f32,
    /// Slow attack of the "memory" envelope: how long compression must hold
    /// before the slow release takes over.
    mem_att: f32,
    mean_sq: f32,
    env_fast: f32,
    env_slow: f32,
    /// Linear gain applied to the previous sample (feedback topology).
    gain: f32,
    makeup: f32,
}

impl WarmCompressor {
    pub fn new(s: &WarmCompressorSettings, sample_rate: f32) -> Self {
        Self {
            threshold: s.threshold_db,
            // In a feedback design, reduction = (R - 1) * output overshoot gives ratio R.
            slope: (s.ratio.max(1.0) - 1.0),
            knee: s.knee_db.max(0.0),
            rms_coef: time_coef(s.rms_ms, sample_rate),
            att: time_coef(s.attack_ms, sample_rate),
            rel_fast: time_coef(s.release_fast_ms, sample_rate),
            rel_slow: time_coef(s.release_slow_ms, sample_rate),
            mem_att: time_coef(400.0, sample_rate),
            mean_sq: 0.0,
            env_fast: 0.0,
            env_slow: 0.0,
            gain: 1.0,
            makeup: db_to_lin(s.makeup_db),
        }
    }

    /// Change the settings live and keep the detector and envelope state.
    pub fn update(&mut self, s: &WarmCompressorSettings, sample_rate: f32) {
        let (ms, ef, es, g) = (self.mean_sq, self.env_fast, self.env_slow, self.gain);
        *self = Self::new(s, sample_rate);
        (self.mean_sq, self.env_fast, self.env_slow, self.gain) = (ms, ef, es, g);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x * self.gain;
        // RMS of the *output* (feedback detection). +3 dB maps a sine's RMS to its peak level.
        self.mean_sq = self.rms_coef * self.mean_sq + (1.0 - self.rms_coef) * y * y;
        let level_db = 10.0 * self.mean_sq.max(1e-18).log10() + 3.0;
        let target = (-self.slope * soft_over(level_db - self.threshold, self.knee)).max(-40.0);

        // Fast envelope: normal attack and short release.
        let c = if target < self.env_fast { self.att } else { self.rel_fast };
        self.env_fast = c * self.env_fast + (1.0 - c) * target;
        // Slow "memory" envelope: builds up only during sustained compression and lets go slowly.
        let c = if target < self.env_slow { self.mem_att } else { self.rel_slow };
        self.env_slow = c * self.env_slow + (1.0 - c) * target;

        // Use whichever asks for more reduction -> release is fast after short peaks
        // and slow after long loud passages, like an optical cell.
        let gr_db = self.env_fast.min(self.env_slow);
        self.gain = db_to_lin(gr_db);
        y * self.makeup
    }

    pub fn reduction_db(&self) -> f32 {
        lin_to_db(self.gain)
    }
}

// ---------------------------------------------------------------------------
// Saturation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Saturation {
    drive: f32,
    bias: f32,
    offset: f32,
    norm: f32,
    mix: f32,
    /// DC blocker state (asymmetric curve creates a small DC offset).
    dc_x1: f32,
    dc_y1: f32,
    dc_r: f32,
}

impl Saturation {
    pub fn new(s: &SaturationSettings, sample_rate: f32) -> Self {
        let drive = db_to_lin(s.drive_db);
        let bias = s.asymmetry.clamp(0.0, 0.5);
        // Normalise so that small signals keep unity gain: d/dx tanh(drive*(x+bias)) at x=0.
        let t = (drive * bias).tanh();
        let norm = 1.0 / (drive * (1.0 - t * t));
        Self {
            drive,
            bias,
            offset: t,
            norm,
            mix: s.mix.clamp(0.0, 1.0),
            dc_x1: 0.0,
            dc_y1: 0.0,
            dc_r: 1.0 - 2.0 * std::f32::consts::PI * 10.0 / sample_rate,
        }
    }

    /// Change the settings live and keep the DC blocker state.
    pub fn update(&mut self, s: &SaturationSettings, sample_rate: f32) {
        let (x1, y1) = (self.dc_x1, self.dc_y1);
        *self = Self::new(s, sample_rate);
        (self.dc_x1, self.dc_y1) = (x1, y1);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let wet = ((self.drive * (x + self.bias)).tanh() - self.offset) * self.norm;
        let y = self.mix * wet + (1.0 - self.mix) * x;
        // 10 Hz DC blocker.
        let out = y - self.dc_x1 + self.dc_r * self.dc_y1;
        self.dc_x1 = y;
        self.dc_y1 = out;
        out
    }
}

// ---------------------------------------------------------------------------
// Peak limiter (instant attack, smooth release). Output never exceeds the ceiling.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Limiter {
    ceiling: f32,
    rel: f32,
    gain: f32,
}

impl Limiter {
    pub fn new(s: &LimiterSettings, sample_rate: f32) -> Self {
        Self { ceiling: db_to_lin(s.ceiling_db), rel: time_coef(s.release_ms, sample_rate), gain: 1.0 }
    }

    /// Change the settings live and keep the current gain.
    pub fn update(&mut self, s: &LimiterSettings, sample_rate: f32) {
        let g = self.gain;
        *self = Self::new(s, sample_rate);
        self.gain = g;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let a = x.abs();
        let target = if a > self.ceiling { self.ceiling / a } else { 1.0 };
        if target < self.gain {
            self.gain = target;
        } else {
            self.gain = self.rel * self.gain + (1.0 - self.rel) * target;
        }
        (x * self.gain).clamp(-self.ceiling, self.ceiling)
    }

    pub fn reduction_db(&self) -> f32 {
        lin_to_db(self.gain)
    }
}

// ---------------------------------------------------------------------------
// Full chain
// ---------------------------------------------------------------------------

/// Gain reduction of each stage in dB (<= 0), for meters.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reduction {
    pub gate: f32,
    pub peak: f32,
    pub warm: f32,
    pub limiter: f32,
}

fn out_vol(s: &ProcessingSettings) -> f32 {
    db_to_lin(s.output_volume_db.min(MAX_OUTPUT_VOLUME_DB))
}

#[derive(Debug, Clone)]
pub struct Chain {
    sample_rate: f32,
    /// Target input gain and the smoothed gain in use (no zipper noise on knob moves).
    input_gain: f32,
    gain_now: f32,
    gain_coef: f32,
    /// Target output volume and the smoothed volume in use.
    out_gain: f32,
    out_now: f32,
    hpf: Biquad,
    gate: Option<Gate>,
    peak: Option<PeakCompressor>,
    warm: Option<WarmCompressor>,
    sat: Option<Saturation>,
    eq: Option<Eq>,
    lim: Option<Limiter>,
}

impl Chain {
    pub fn new(s: &ProcessingSettings, sample_rate: f32) -> Self {
        let input_gain = if s.preamp_enabled { db_to_lin(s.input_gain_db) } else { 1.0 };
        Self {
            sample_rate,
            input_gain,
            gain_now: input_gain,
            gain_coef: time_coef(10.0, sample_rate),
            out_gain: out_vol(s),
            out_now: out_vol(s),
            hpf: Biquad::highpass(if s.preamp_enabled { s.highpass_hz } else { 0.0 }, sample_rate),
            gate: s.gate.enabled.then(|| Gate::new(&s.gate, sample_rate)),
            peak: s.peak_compressor.enabled.then(|| PeakCompressor::new(&s.peak_compressor, sample_rate)),
            warm: s.warm_compressor.enabled.then(|| WarmCompressor::new(&s.warm_compressor, sample_rate)),
            sat: s.saturation.enabled.then(|| Saturation::new(&s.saturation, sample_rate)),
            eq: s.eq.enabled.then(|| Eq::new(&s.eq, sample_rate)),
            lim: s.limiter.enabled.then(|| Limiter::new(&s.limiter, sample_rate)),
        }
    }

    /// Apply new settings while audio runs. Keeps filter and envelope state, so
    /// a knob move does not click. Does not allocate: safe in the audio callback.
    pub fn update(&mut self, s: &ProcessingSettings) {
        let sr = self.sample_rate;
        self.input_gain = if s.preamp_enabled { db_to_lin(s.input_gain_db) } else { 1.0 };
        self.out_gain = out_vol(s);
        self.hpf.set_highpass(if s.preamp_enabled { s.highpass_hz } else { 0.0 }, sr);
        fn upd<T>(slot: &mut Option<T>, enabled: bool, make: impl FnOnce() -> T, update: impl FnOnce(&mut T)) {
            match (enabled, slot.as_mut()) {
                (true, Some(x)) => update(x),
                (true, None) => *slot = Some(make()),
                (false, _) => *slot = None,
            }
        }
        upd(&mut self.gate, s.gate.enabled, || Gate::new(&s.gate, sr), |c| c.update(&s.gate, sr));
        upd(&mut self.peak, s.peak_compressor.enabled, || PeakCompressor::new(&s.peak_compressor, sr), |c| c.update(&s.peak_compressor, sr));
        upd(&mut self.warm, s.warm_compressor.enabled, || WarmCompressor::new(&s.warm_compressor, sr), |c| c.update(&s.warm_compressor, sr));
        upd(&mut self.sat, s.saturation.enabled, || Saturation::new(&s.saturation, sr), |c| c.update(&s.saturation, sr));
        upd(&mut self.eq, s.eq.enabled, || Eq::new(&s.eq, sr), |c| c.update(&s.eq, sr));
        upd(&mut self.lim, s.limiter.enabled, || Limiter::new(&s.limiter, sr), |c| c.update(&s.limiter, sr));
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.gain_now = self.gain_coef * self.gain_now + (1.0 - self.gain_coef) * self.input_gain;
        let mut y = self.hpf.process(x * self.gain_now);
        if let Some(g) = &mut self.gate {
            y = g.process(y);
        }
        if let Some(c) = &mut self.peak {
            y = c.process(y);
        }
        if let Some(c) = &mut self.warm {
            y = c.process(y);
        }
        if let Some(s) = &mut self.sat {
            y = s.process(y);
        }
        if let Some(e) = &mut self.eq {
            y = e.process(y);
        }
        if let Some(l) = &mut self.lim {
            y = l.process(y);
        }
        self.out_now = self.gain_coef * self.out_now + (1.0 - self.gain_coef) * self.out_gain;
        y * self.out_now
    }

    pub fn reduction(&self) -> Reduction {
        Reduction {
            gate: self.gate.as_ref().map_or(0.0, |g| g.reduction_db()),
            peak: self.peak.as_ref().map_or(0.0, |c| c.reduction_db()),
            warm: self.warm.as_ref().map_or(0.0, |c| c.reduction_db()),
            limiter: self.lim.as_ref().map_or(0.0, |l| l.reduction_db()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(SR * secs) as usize)
            .map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / SR).sin())
            .collect()
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    #[test]
    fn highpass_cuts_rumble_and_keeps_voice() {
        let mut f = Biquad::highpass(80.0, SR);
        let low: Vec<f32> = sine(20.0, 1.0, 1.0).into_iter().map(|x| f.process(x)).collect();
        let mut f = Biquad::highpass(80.0, SR);
        let mid: Vec<f32> = sine(1000.0, 1.0, 1.0).into_iter().map(|x| f.process(x)).collect();
        let low_db = lin_to_db(peak(&low[24000..]));
        let mid_db = lin_to_db(peak(&mid[24000..]));
        assert!(low_db < -20.0, "20 Hz should be strongly cut, got {low_db} dB");
        assert!(mid_db.abs() < 0.1, "1 kHz should pass unchanged, got {mid_db} dB");
    }

    #[test]
    fn peak_compressor_static_curve() {
        let c = PeakCompressor::new(&PeakCompressorSettings { knee_db: 0.0, ..Default::default() }, SR);
        assert_eq!(c.gain_reduction_db(-30.0), 0.0);
        // 8 dB over threshold at 8:1 -> 1 dB over -> 7 dB reduction.
        assert!((c.gain_reduction_db(-4.0) + 7.0).abs() < 1e-4);
    }

    #[test]
    fn peak_compressor_catches_sudden_spike_fast() {
        let mut c = PeakCompressor::new(&PeakCompressorSettings::default(), SR);
        let mut sig = sine(300.0, db_to_lin(-30.0), 0.5);
        // 5 ms burst at 0 dBFS.
        let burst = sine(300.0, 1.0, 0.005);
        sig[12000..12000 + burst.len()].copy_from_slice(&burst);
        let out: Vec<f32> = sig.into_iter().map(|x| c.process(x)).collect();
        let burst_out = lin_to_db(peak(&out[12000 + 48..12000 + burst.len()]));
        // Without compression the burst would be 0 dBFS. After 1 ms it must be clearly reduced.
        assert!(burst_out < -6.0, "burst only reduced to {burst_out} dB");
        // Quiet part before the spike is untouched.
        assert!((lin_to_db(peak(&out[6000..12000])) + 30.0).abs() < 0.1);
    }

    #[test]
    fn warm_compressor_reduces_steady_tone_by_ratio() {
        let s = WarmCompressorSettings { knee_db: 0.0, makeup_db: 0.0, ..Default::default() };
        let mut c = WarmCompressor::new(&s, SR);
        // 18 dB over threshold at 2.5:1 -> 7.2 dB over -> output about -18.8 dBFS.
        let out: Vec<f32> = sine(500.0, db_to_lin(-8.0), 3.0).into_iter().map(|x| c.process(x)).collect();
        let out_db = lin_to_db(peak(&out[SR as usize * 2..]));
        assert!((out_db + 18.8).abs() < 1.5, "got {out_db}");
        // Quiet signal is untouched.
        let mut c = WarmCompressor::new(&s, SR);
        let out: Vec<f32> = sine(500.0, db_to_lin(-45.0), 1.0).into_iter().map(|x| c.process(x)).collect();
        assert!((lin_to_db(peak(&out[24000..])) + 45.0).abs() < 0.2);
    }

    #[test]
    fn warm_compressor_release_is_program_dependent() {
        let s = WarmCompressorSettings { makeup_db: 0.0, ..Default::default() };
        let loud = db_to_lin(-6.0);
        let quiet = db_to_lin(-40.0);
        // Measure how much reduction is left 300 ms after the loud part stops.
        let run = |loud_secs: f32| {
            let mut c = WarmCompressor::new(&s, SR);
            for x in sine(500.0, loud, loud_secs) {
                c.process(x);
            }
            for x in sine(500.0, quiet, 0.3) {
                c.process(x);
            }
            c.reduction_db()
        };
        let after_short = run(0.1);
        let after_long = run(4.0);
        assert!(after_long < after_short - 1.0, "short {after_short} long {after_long}");
    }

    #[test]
    fn saturation_keeps_small_signals_and_adds_harmonics() {
        let mut s = Saturation::new(&SaturationSettings::default(), SR);
        let out: Vec<f32> = sine(1000.0, 0.01, 0.5).into_iter().map(|x| s.process(x)).collect();
        assert!((lin_to_db(peak(&out[12000..])) - lin_to_db(0.01)).abs() < 0.3);
        // Loud signal: energy at 2 kHz (2nd harmonic) appears.
        let mut s = Saturation::new(&SaturationSettings::default(), SR);
        let out: Vec<f32> = sine(1000.0, 0.5, 0.5).into_iter().map(|x| s.process(x)).collect();
        let tail = &out[12000..];
        let h2: f32 = {
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, v) in tail.iter().enumerate() {
                let ph = 2.0 * std::f32::consts::PI * 2000.0 * i as f32 / SR;
                re += v * ph.cos();
                im += v * ph.sin();
            }
            (re * re + im * im).sqrt() * 2.0 / tail.len() as f32
        };
        assert!(h2 > 0.001, "2nd harmonic too small: {h2}");
    }

    #[test]
    fn limiter_never_exceeds_ceiling() {
        let s = LimiterSettings::default();
        let ceiling = db_to_lin(s.ceiling_db);
        let mut l = Limiter::new(&s, SR);
        let mut sig = sine(300.0, 0.3, 0.5);
        for i in (1000..sig.len() - 2).step_by(4000) {
            sig[i] = 3.0;
            sig[i + 1] = -2.5;
        }
        let out: Vec<f32> = sig.into_iter().map(|x| l.process(x)).collect();
        assert!(peak(&out) <= ceiling + 1e-6);
    }

    #[test]
    fn chain_output_is_bounded_and_finite() {
        let mut ch = Chain::new(&ProcessingSettings { input_gain_db: 20.0, ..Default::default() }, SR);
        let ceiling = db_to_lin(ProcessingSettings::default().limiter.ceiling_db);
        for x in sine(200.0, 1.0, 1.0) {
            let y = ch.process(x);
            assert!(y.is_finite() && y.abs() <= ceiling + 1e-6);
        }
        let r = ch.reduction();
        assert!(r.peak < -1.0 && r.warm < -1.0);
    }

    #[test]
    fn hot_voice_through_full_chain_stays_under_a_custom_ceiling() {
        // The settings the rack had when the output meter seemed to pass +3:
        // saturation and 6 dB of makeup before a -1.87 dBFS limiter.
        let mut s = ProcessingSettings::default();
        s.input_gain_db = 12.0;
        s.warm_compressor.makeup_db = 6.0;
        s.saturation.drive_db = 2.0;
        s.limiter.ceiling_db = -1.8712;
        s.limiter.release_ms = 58.5;
        let ceiling = db_to_lin(s.limiter.ceiling_db);
        let mut c = Chain::new(&s, SR);
        let mut max = 0.0f32;
        for (i, x) in sine(180.0, 1.0, 2.0).iter().enumerate() {
            // Bursts up to full scale, like loud speech.
            let env = if (i / 4800) % 2 == 0 { 1.0 } else { 0.05 };
            max = max.max(c.process(x * env).abs());
        }
        assert!(max <= ceiling + 1e-6, "peak {} dBFS over ceiling", lin_to_db(max));
    }

    #[test]
    fn output_volume_scales_the_end_of_the_chain_and_never_boosts() {
        let mut s = ProcessingSettings::default();
        let x = sine(1000.0, 0.9, 1.0);
        let run = |s: &ProcessingSettings| {
            let mut c = Chain::new(s, SR);
            let out: Vec<f32> = x.iter().map(|&v| c.process(v)).collect();
            peak(&out[(SR as usize / 2)..])
        };
        let full = run(&s);
        s.output_volume_db = -6.0;
        let half = run(&s);
        assert!((lin_to_db(half) - lin_to_db(full) + 6.0).abs() < 0.1, "{} vs {}", half, full);
        s.output_volume_db = 12.0; // a hand-edited config cannot boost past the ceiling
        assert!(run(&s) <= db_to_lin(s.limiter.ceiling_db) + 1e-6);
    }

    /// Steady-state gain of the EQ at one frequency, in dB.
    fn eq_gain_db(s: &EqSettings, freq: f32) -> f32 {
        let mut e = Eq::new(s, SR);
        let x = sine(freq, 0.1, 0.5);
        let y: Vec<f32> = x.iter().map(|&v| e.process(v)).collect();
        let tail = (SR * 0.25) as usize;
        lin_to_db(peak(&y[tail..]) / peak(&x[tail..]))
    }

    #[test]
    fn flat_eq_does_not_change_the_sound() {
        let s = EqSettings::default();
        for f in [40.0, 100.0, 1000.0, 5000.0, 15000.0] {
            assert!(eq_gain_db(&s, f).abs() < 0.01, "{f} Hz");
        }
    }

    #[test]
    fn eq_bands_are_gentle_and_limited() {
        let low = EqSettings { low_db: 6.0, ..Default::default() };
        assert!((eq_gain_db(&low, 30.0) - 6.0).abs() < 0.6);
        // A soft shelf: half the boost near its frequency, almost nothing in the voice band.
        assert!(eq_gain_db(&low, 1000.0) < 0.5);
        let mid = EqSettings { mid_db: -6.0, ..Default::default() };
        assert!((eq_gain_db(&mid, 1200.0) + 6.0).abs() < 0.2);
        // Wide bell: still some effect one octave away, very little at the ends.
        assert!(eq_gain_db(&mid, 600.0) < -2.0 && eq_gain_db(&mid, 60.0) > -0.6);
        let high = EqSettings { high_db: 6.0, ..Default::default() };
        assert!((eq_gain_db(&high, 18000.0) - 6.0).abs() < 0.8);
        assert!(eq_gain_db(&high, 500.0) < 0.3);
        // Values past the range are limited to +-6 dB.
        let wild = EqSettings { mid_db: 40.0, ..Default::default() };
        assert!((eq_gain_db(&wild, 1200.0) - 6.0).abs() < 0.2);
    }

    #[test]
    fn gate_passes_speech_and_turns_down_the_pauses() {
        let s = GateSettings { enabled: true, threshold_db: -40.0, range_db: 30.0, attack_ms: 1.0, hold_ms: 100.0, release_ms: 100.0 };
        let mut g = Gate::new(&s, SR);
        // 0.5 s of "speech" at -20 dBFS, then 1 s of background noise at -60 dBFS.
        let speech = sine(100.0, 0.1, 0.5);
        let noise = sine(3000.0, 0.001, 1.0);
        let out_s: Vec<f32> = speech.iter().map(|&x| g.process(x)).collect();
        let out_n: Vec<f32> = noise.iter().map(|&x| g.process(x)).collect();
        // Speech passes almost unchanged once the gate has opened.
        assert!((peak(&out_s[2400..]) - 0.1).abs() < 0.002, "speech {}", peak(&out_s[2400..]));
        // After hold + release, the noise is about 30 dB lower.
        let tail = peak(&out_n[(SR * 0.6) as usize..]);
        assert!((lin_to_db(tail) - (-90.0)).abs() < 1.5, "noise at {} dBFS", lin_to_db(tail));
        // The hold keeps the gate open right after the speech.
        assert!(peak(&out_n[..(SR * 0.05) as usize]) > 0.0009);
    }

    #[test]
    fn gate_does_not_flutter_around_the_threshold() {
        let s = GateSettings { enabled: true, threshold_db: -40.0, range_db: 40.0, attack_ms: 1.0, hold_ms: 0.0, release_ms: 50.0 };
        let mut g = Gate::new(&s, SR);
        // Open it, then sit 3 dB under the threshold: inside the hysteresis.
        for x in sine(200.0, 0.1, 0.2) {
            g.process(x);
        }
        let mut min_db = 0.0f32;
        for x in sine(100.0, db_to_lin(-43.0), 1.0) {
            g.process(x);
            min_db = min_db.min(g.reduction_db());
        }
        assert!(min_db > -0.5, "gate closed to {min_db} dB");
    }

    #[test]
    fn live_update_matches_new_chain() {
        let mut s2 = ProcessingSettings::default();
        s2.highpass_hz = 120.0;
        s2.peak_compressor.threshold_db = -18.0;
        s2.warm_compressor.ratio = 4.0;
        s2.saturation.enabled = false;
        s2.limiter.ceiling_db = -3.0;
        let mut a = Chain::new(&ProcessingSettings::default(), SR);
        a.update(&s2);
        let mut b = Chain::new(&s2, SR);
        for i in 0..48_000 {
            let x = 0.8 * (i as f32 * 0.05).sin();
            let (ya, yb) = (a.process(x), b.process(x));
            assert!((ya - yb).abs() < 1e-5, "sample {i}: {ya} vs {yb}");
        }
    }

    #[test]
    fn preamp_bypass_ignores_gain() {
        let mut s = ProcessingSettings::default();
        s.input_gain_db = 12.0;
        s.preamp_enabled = false;
        s.peak_compressor.enabled = false;
        s.warm_compressor.enabled = false;
        s.saturation.enabled = false;
        s.limiter.enabled = false;
        let mut c = Chain::new(&s, SR);
        assert_eq!(c.process(0.1), 0.1);
    }

}
