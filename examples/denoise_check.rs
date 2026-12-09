//! Compares the NR-1 models on real speech with fan noise, keyboard clicks and a second
//! voice. Usage: cargo run --release --example denoise_check -- speech.wav other.wav outdir
//! Both WAV files must be mono 48 kHz. Writes noisy.wav and one output file per model.
use std::time::Duration;

use live_audio::denoise::{DenoiseModel, DenoiseSettings, Denoiser};

const SR: usize = 48_000;

fn read(path: &str) -> Vec<f32> {
    let r = hound::WavReader::open(path).expect("open wav");
    assert_eq!(r.spec().sample_rate as usize, SR);
    r.into_samples::<f32>().map(|s| s.unwrap()).collect()
}

fn write(path: &str, x: &[f32]) {
    let spec = hound::WavSpec { channels: 1, sample_rate: SR as u32, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for &s in x {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let speech = read(&a[1]);
    let other = read(&a[2]);
    let dir = &a[3];

    // Layout: 1.5 s noise only, the speech, 0.5 s gap, the other voice alone, 1 s noise.
    let lead = SR * 3 / 2;
    let gap = SR / 2;
    let n = lead + speech.len() + gap + other.len() + SR;
    let mut clean = vec![0.0f32; n];
    let mut background = vec![0.0f32; n];
    let speech_gain = 0.25 / speech.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for (i, &s) in speech.iter().enumerate() {
        clean[lead + i] = s * speech_gain;
    }
    let other_at = lead + speech.len() + gap;
    let other_gain = 0.2 / other.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    for (i, &s) in other.iter().enumerate() {
        background[other_at + i] += s * other_gain;
    }
    // Fan: brown-ish noise at about -38 dBFS. Keyboard: a click every 180 ms.
    let mut seed = 7u32;
    let mut white = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
    };
    let mut lp = 0.0f32;
    for i in 0..n {
        lp = 0.97 * lp + 0.03 * white();
        background[i] += lp * 0.18;
        let k = i % (SR * 180 / 1000);
        if k < 400 {
            background[i] += white() * 0.15 * (-(k as f32) / 60.0).exp();
        }
    }
    let noisy: Vec<f32> = clean.iter().zip(&background).map(|(c, b)| c + b).collect();
    write(&format!("{dir}/noisy.wav"), &noisy);

    let seg = |x: &[f32], from: usize, to: usize| rms(&x[from..to]);
    let speech_end = lead + speech.len();
    let other_end = other_at + other.len();
    println!("input: noise-only {:.1} dBFS, speech+noise {:.1} dBFS, other voice {:.1} dBFS",
        db(seg(&noisy, SR / 4, lead)), db(seg(&noisy, lead, speech_end)), db(seg(&noisy, other_at, other_end)));

    for (name, model) in [("deepfilter", DenoiseModel::DeepFilter), ("hush", DenoiseModel::Hush)] {
        let mut d = Denoiser::new(&DenoiseSettings { enabled: true, model, reduction_db: 100.0 }, SR as f32);
        let mut out = Vec::with_capacity(n);
        // Warm up so the model is loaded, then run in 10 ms blocks at about 3x real time.
        for _ in 0..100 {
            for _ in 0..480 {
                d.process(0.0);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        for block in noisy.chunks(480) {
            for &x in block {
                out.push(d.process(x));
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        let info = d.info();
        // Find the delay: the shift that best matches the clean speech.
        let max_shift = SR / 5;
        let (mut best, mut best_c) = (0, f32::MIN);
        for sh in (0..max_shift).step_by(8) {
            let c: f32 = (lead..speech_end).step_by(4).map(|i| clean[i] * out.get(i + sh).copied().unwrap_or(0.0)).sum();
            if c > best_c {
                (best, best_c) = (sh, c);
            }
        }
        let coarse = best;
        for sh in coarse.saturating_sub(8)..coarse + 8 {
            let c: f32 = (lead..speech_end).step_by(4).map(|i| clean[i] * out.get(i + sh).copied().unwrap_or(0.0)).sum();
            if c > best_c {
                (best, best_c) = (sh, c);
            }
        }
        let al = |i: usize| out.get(i + best).copied().unwrap_or(0.0);
        let aligned: Vec<f32> = (0..n).map(al).collect();
        // Speech quality: how close the output is to the clean speech, as an SNR.
        let (mut sig, mut err) = (0.0f64, 0.0f64);
        let g = {
            let num: f64 = (lead..speech_end).map(|i| (clean[i] * aligned[i]) as f64).sum();
            let den: f64 = (lead..speech_end).map(|i| (clean[i] * clean[i]) as f64).sum();
            num / den
        };
        for i in lead..speech_end {
            let c = clean[i] as f64 * g;
            sig += c * c;
            err += (aligned[i] as f64 - c).powi(2);
        }
        let in_snr = {
            let s: f64 = (lead..speech_end).map(|i| (clean[i] as f64).powi(2)).sum();
            let e: f64 = (lead..speech_end).map(|i| (background[i] as f64).powi(2)).sum();
            10.0 * (s / e).log10()
        };
        println!(
            "{name}: delay {:.0} ms (measured {:.0} ms), load {:.1} %, underruns {} | noise-only {:.1} dBFS | speech SNR {:.1} dB -> {:.1} dB, speech level {:+.1} dB | other voice {:.1} dBFS",
            info.delay_ms,
            best as f32 * 1000.0 / SR as f32,
            info.load * 100.0,
            info.underruns,
            db(seg(&aligned, SR / 4, lead)),
            in_snr,
            10.0 * (sig / err).log10(),
            20.0 * g.log10(),
            db(seg(&aligned, other_at, other_end)),
        );
        write(&format!("{dir}/out_{name}.wav"), &aligned);
    }
}
