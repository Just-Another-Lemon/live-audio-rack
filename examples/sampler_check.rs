//! Manual check: record 3 s from the mic, loop it to BlackHole, change a knob live.
use live_audio::config::Config;
use live_audio::engine::Engine;
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    let mut cfg = Config::load_or_default(&Config::default_path())?;
    cfg.devices.output.clear(); // no live output, so BlackHole carries only the sampler
    cfg.devices.monitor = "BlackHole".into();
    let mut e = Engine::start(&cfg)?;
    e.start_sample();
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        e.pump_sample();
    }
    println!("recorded {:.2} s, state {:?}", e.stop_sample(), e.sampler_state());
    e.play()?;
    let _ = e.meters();
    for i in 0..8 {
        std::thread::sleep(Duration::from_millis(500));
        let m = e.meters();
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
