//! Manual check of the installed driver: write a 440 Hz tone to the hidden
//! "Live Audio Rack Source" device and read it back from the "Live Audio Rack" mic,
//! the same way Google Meet reads it. Then run the real engine and check that its
//! output reaches the mic.
//!   cargo run --example driver_loopback
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use live_audio::config::Config;
use live_audio::engine::Engine;
use live_audio::virtual_out::{MIC_NAME, VirtualOutput};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn capture(secs: f32) -> anyhow::Result<(Vec<f32>, u32)> {
    let host = cpal::default_host();
    let mic = host
        .input_devices()?
        .find(|d| live_audio::engine::device_name(d) == MIC_NAME)
        .ok_or_else(|| anyhow::anyhow!("mic {MIC_NAME} not found"))?;
    let cfg = mic.default_input_config()?;
    let rate = cfg.sample_rate();
    let ch = cfg.channels() as usize;
    let buf = Arc::new(Mutex::new(Vec::new()));
    let b = buf.clone();
    let s = mic.build_input_stream::<f32, _, _>(
        cfg.config(),
        move |d: &[f32], _| b.lock().unwrap().extend(d.chunks_exact(ch).map(|f| f[0])),
        |e| eprintln!("mic error: {e}"),
        None,
    )?;
    s.play()?;
    std::thread::sleep(Duration::from_secs_f32(secs));
    drop(s);
    let v = buf.lock().unwrap().clone();
    Ok((v, rate))
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn main() -> anyhow::Result<()> {
    // 1. Tone through the driver.
    let (dev, rate) = VirtualOutput::probe()?;
    let mut phase = 0.0f64;
    let step = 2.0 * std::f64::consts::PI * 440.0 / rate as f64;
    let out = VirtualOutput::start(
        dev,
        256,
        Box::new(move |m: &mut [f32]| {
            for s in m {
                *s = 0.5 * phase.sin() as f32;
                phase += step;
            }
        }),
    )?;
    std::thread::sleep(Duration::from_millis(300));
    let (got, mic_rate) = capture(2.0)?;
    drop(out);
    let tail = &got[got.len() / 4..];
    let zero_x = tail.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    let freq = zero_x as f32 * mic_rate as f32 / tail.len() as f32;
    let level = rms(tail);
    println!("tone: {} frames at {mic_rate} Hz, rms {level:.3} (want 0.354), frequency {freq:.1} Hz (want 440)", got.len());
    let tone_ok = (level - 0.354).abs() < 0.02 && (freq - 440.0).abs() < 3.0;

    // 2. Silence after the writer stops.
    let (quiet, _) = capture(0.5)?;
    let quiet_ok = rms(&quiet) == 0.0;
    println!("after stop: rms {:.6} (want 0)", rms(&quiet));

    // 3. The real engine: Studio 68c -> chain -> driver -> mic.
    let mut cfg = Config::load_or_default(&Config::default_path())?;
    cfg.devices.live_output = true;
    let e = Engine::start(&cfg)?;
    println!("engine: {:?} -> {:?}, error {:?}", e.info.input_name, e.info.output_name, e.info.output_error);
    std::thread::sleep(Duration::from_millis(500));
    let (live, _) = capture(2.0)?;
    let m = e.meters();
    drop(e);
    let live_rms = rms(&live);
    println!("engine to mic: rms {live_rms:.5} ({:.1} dBFS), meters {m:?}", 20.0 * live_rms.max(1e-9).log10());
    let engine_ok = live_rms > 0.0;

    if tone_ok && quiet_ok && engine_ok {
        println!("PASS");
        Ok(())
    } else {
        anyhow::bail!("FAIL: tone {tone_ok}, silence {quiet_ok}, engine {engine_ok}")
    }
}
