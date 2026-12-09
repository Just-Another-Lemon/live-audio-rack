//! Manual check: record 3 s from the mic, loop it to BlackHole, change a knob live.
use live_audio::config::Config;
use live_audio::engine::Engine;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    let mut cfg = Config::load_or_default(&Config::default_path())?;
    cfg.devices.live_output = false; // only the sampler plays
    cfg.devices.monitor = "BlackHole".into();
    let mut e = Engine::start(&cfg)?;
    e.start_sample();
    let mut cols = 0;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        e.pump_sample();
        cols += e.take_live_peaks().len();
    }
    println!("live waveform: {cols} columns while recording (about 100 per second)");
    println!("recorded {:.2} s, state {:?}", e.stop_sample(), e.sampler_state());
    e.set_trim(0.25, 0.5);
    println!("trim 0.25..0.5 -> {:?}", e.trim());
    e.set_trim(0.6, 0.6);
    println!("trim 0.6..0.6 (too short) -> {:?}", e.trim());
    e.set_trim(0.25, 0.5);
    e.play()?;
    let _ = e.meters();
    for i in 0..8 {
        std::thread::sleep(Duration::from_millis(500));
        let m = e.meters();
        if let live_audio::engine::SamplerState::Playing { pos, start, end, .. } = e.sampler_state() {
            assert!(pos >= start - 0.01 && pos <= end + 0.01, "play position {pos} outside loop {start}..{end}");
        }
        println!("t={:.1}s out peak {:6.1} dBFS  {:?}", (i + 1) as f32 * 0.5, m.out_peak_db, e.sampler_state());
        if i == 3 {
            let mut s = cfg.processing.clone();
            s.limiter.ceiling_db = -20.0;
            s.warm_compressor.makeup_db = 18.0;
            e.update_processing(&s);
            println!("-> live change: makeup +18 dB, ceiling -20 dBFS");
        }
    }
    e.stop_play();
    Ok(())
}
