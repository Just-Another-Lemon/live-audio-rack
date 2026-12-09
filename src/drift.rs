//! Clock-drift compensation between two audio devices.
//!
//! The input device (e.g. Studio 68c) and the output device (e.g. the Live Audio Rack driver) each run on
//! their own clock. Over minutes the clocks drift apart, so a plain FIFO would slowly run
//! empty or overflow and cause clicks. `DriftReader` reads from the FIFO with a cubic
//! interpolating resampler whose ratio is nudged so that the FIFO fill stays near a target.

use ringbuf::traits::{Consumer, Observer};

pub struct DriftReader {
    /// Nominal input samples per output sample (input_rate / output_rate).
    base_ratio: f64,
    target_fill: f64,
    fill_avg: f64,
    fill_coef: f64,
    ratio: f64,
    frac: f64,
    hist: [f32; 4],
    primed: bool,
    pub underruns: u64,
    pub overruns: u64,
}

impl DriftReader {
    /// `target_fill` is in input samples. `output_rate` is used for the averaging time constant.
    pub fn new(base_ratio: f64, target_fill: usize, output_rate: f64) -> Self {
        Self {
            base_ratio,
            target_fill: target_fill as f64,
            fill_avg: target_fill as f64,
            // ~0.5 s smoothing of the fill measurement, applied once per callback (approx).
            fill_coef: 0.0,
            ratio: base_ratio,
            frac: 0.0,
            hist: [0.0; 4],
            primed: false,
            underruns: 0,
            overruns: 0,
        }
        .with_rate(output_rate)
    }

    fn with_rate(mut self, output_rate: f64) -> Self {
        // Per-sample smoothing coefficient for 0.5 s.
        self.fill_coef = (-1.0 / (0.5 * output_rate)).exp();
        self
    }

    pub fn current_ratio(&self) -> f64 {
        self.ratio
    }

    pub fn fill(&self) -> f64 {
        self.fill_avg
    }

    #[inline]
    fn hermite(h: &[f32; 4], t: f32) -> f32 {
        let (y0, y1, y2, y3) = (h[0], h[1], h[2], h[3]);
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * t + c2) * t + c1) * t + c0
    }

    /// Fill `out` with resampled audio taken from `cons`.
    pub fn read<C: Consumer<Item = f32> + Observer>(&mut self, cons: &mut C, out: &mut [f32]) {
        let fill = cons.occupied_len() as f64;

        if !self.primed {
            if fill < self.target_fill {
                out.fill(0.0);
                return;
            }
            self.primed = true;
            self.fill_avg = fill;
        }

        // Far too much buffered (e.g. output stalled): drop down to target.
        if fill > self.target_fill * 4.0 {
            let drop = (fill - self.target_fill) as usize;
            cons.skip(drop);
            self.overruns += 1;
            self.fill_avg = self.target_fill;
        }

        // Smooth the fill level over the whole callback.
        let n = out.len() as i32;
        let a = self.fill_coef.powi(n);
        self.fill_avg = a * self.fill_avg + (1.0 - a) * cons.occupied_len() as f64;

        // P-controller: +-0.2 % max adjustment, far beyond real clock drift (~0.01 %).
        let err = (self.fill_avg - self.target_fill) / self.target_fill;
        let adj = (err * 0.002).clamp(-0.002, 0.002);
        self.ratio = self.base_ratio * (1.0 + adj);

        for o in out.iter_mut() {
            *o = Self::hermite(&self.hist, self.frac as f32);
            self.frac += self.ratio;
            while self.frac >= 1.0 {
                self.frac -= 1.0;
                let next = match cons.try_pop() {
                    Some(s) => s,
                    None => {
                        // Ran dry: hold last sample and re-prime.
                        self.underruns += 1;
                        self.primed = false;
                        self.hist[3]
                    }
                };
                self.hist = [self.hist[1], self.hist[2], self.hist[3], next];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::{HeapRb, traits::{Producer, Split}};

    /// Simulate an input clock that is `ppm` faster than the output clock.
    fn simulate(ppm: f64, secs: f64) -> (DriftReader, Vec<f64>) {
        let rb = HeapRb::<f32>::new(48_000);
        let (mut prod, mut cons) = rb.split();
        let target = 576;
        let mut r = DriftReader::new(1.0, target, 48_000.0);
        let block = 256usize;
        let in_rate = 48_000.0 * (1.0 + ppm * 1e-6);
        let mut in_pos = 0.0f64;
        let mut out_buf = vec![0.0f32; block];
        let mut fills = Vec::new();
        let blocks = (secs * 48_000.0 / block as f64) as usize;
        let mut phase = 0.0f64;
        for _ in 0..blocks {
            // Produce whatever the input clock generated during one output block.
            in_pos += block as f64 * in_rate / 48_000.0;
            while in_pos >= block as f64 {
                in_pos -= block as f64;
                for _ in 0..block {
                    phase += 2.0 * std::f64::consts::PI * 440.0 / 48_000.0;
                    let _ = prod.try_push(phase.sin() as f32 * 0.5);
                }
            }
            r.read(&mut cons, &mut out_buf);
            fills.push(cons.occupied_len() as f64);
        }
        (r, fills)
    }

    #[test]
    fn keeps_fill_bounded_with_fast_input_clock() {
        let (r, fills) = simulate(200.0, 120.0);
        let last = &fills[fills.len() - 1000..];
        let max = last.iter().cloned().fold(0.0, f64::max);
        assert!(max < 576.0 * 2.5, "fill grew to {max}");
        assert_eq!(r.overruns, 0);
        assert!(r.underruns <= 1, "underruns {}", r.underruns);
        assert!(r.current_ratio() > 1.0);
    }

    #[test]
    fn keeps_fill_bounded_with_slow_input_clock() {
        let (r, fills) = simulate(-200.0, 120.0);
        let last = &fills[fills.len() - 1000..];
        let min = last.iter().cloned().fold(f64::MAX, f64::min);
        assert!(min > 0.0, "fill dropped to {min}");
        assert!(r.underruns <= 1, "underruns {}", r.underruns);
        assert!(r.current_ratio() < 1.0);
    }

    /// Any input rate into the 48 kHz driver: the fill stays bounded and a 440 Hz
    /// tone comes out at 440 Hz.
    #[test]
    fn converts_common_input_rates_to_48k() {
        for in_nom in [16_000.0, 24_000.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0f64] {
            let out_rate = 48_000.0;
            let rb = HeapRb::<f32>::new(in_nom as usize);
            let (mut prod, mut cons) = rb.split();
            let in_block = (in_nom / 48_000.0 * 256.0).round() as usize;
            let target = (in_nom * 0.01) as usize + 2 * in_block;
            let mut r = DriftReader::new(in_nom / out_rate, target, out_rate);
            let mut out = vec![0.0f32; 256];
            let (mut in_pos, mut phase, mut produced) = (0.0f64, 0.0f64, Vec::new());
            for _ in 0..(20.0 * out_rate / 256.0) as usize {
                in_pos += 256.0 * in_nom / out_rate;
                while in_pos >= in_block as f64 {
                    in_pos -= in_block as f64;
                    for _ in 0..in_block {
                        phase += 2.0 * std::f64::consts::PI * 440.0 / in_nom;
                        let _ = prod.try_push(phase.sin() as f32 * 0.5);
                    }
                }
                r.read(&mut cons, &mut out);
                produced.extend_from_slice(&out);
            }
            assert_eq!(r.overruns, 0, "{in_nom} Hz: overruns");
            assert!(r.underruns <= 1, "{in_nom} Hz: underruns {}", r.underruns);
            // Count rising zero crossings over the last 10 s.
            let tail = &produced[produced.len() - 480_000..];
            let ups = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
            assert!((ups / 10.0 - 440.0).abs() < 2.0, "{in_nom} Hz: tone at {} Hz", ups / 10.0);
        }
    }
}
