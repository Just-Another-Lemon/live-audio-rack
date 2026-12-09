use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use live_audio::config::Config;
use live_audio::dsp::Chain;
use live_audio::engine::{self, Engine};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "live-audio", version, about = "Live microphone processing with raw + processed recording")]
struct Cli {
    /// Config file (default: ~/.config/live-audio/config.toml)
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List audio devices
    List,
    /// Run live processing (input -> chain -> output)
    Run {
        /// Input device name (part of it is enough)
        #[arg(short, long)]
        input: Option<String>,
        /// 1-based input channel
        #[arg(short, long)]
        channel: Option<u16>,
        /// Output device name (e.g. "BlackHole 2ch")
        #[arg(short, long)]
        output: Option<String>,
        /// Do not send audio to any output device
        #[arg(long)]
        no_output: bool,
        /// Record raw + processed WAV files from the start
        #[arg(short, long)]
        record: bool,
        /// Stop automatically after this many seconds
        #[arg(short, long)]
        duration: Option<f64>,
        /// Recording folder
        #[arg(long)]
        dir: Option<String>,
        /// Print one line per second instead of a live meter
        #[arg(long)]
        plain: bool,
    },
    /// Manage the config file
    Config {
        #[command(subcommand)]
        action: ConfigCmd,
    },
    /// Process an existing WAV file offline with the same chain (e.g. a raw recording)
    Process {
        input: PathBuf,
        /// Output file (default: <input>_processed.wav)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// 1-based channel to use from a multichannel file
        #[arg(short, long, default_value_t = 1)]
        channel: u16,
    },
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Print the config file path
    Path,
    /// Print the effective config (file + defaults)
    Show,
    /// Write a config file with all default values (use --force to overwrite)
    Init {
        #[arg(long)]
        force: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg_path = cli.config.clone().unwrap_or_else(Config::default_path);
    let mut cfg = Config::load_or_default(&cfg_path)?;

    match cli.cmd {
        Cmd::List => list(),
        Cmd::Run { input, channel, output, no_output, record, duration, dir, plain } => {
            if let Some(v) = input {
                cfg.devices.input = v;
            }
            if let Some(v) = channel {
                cfg.devices.input_channel = v;
            }
            if let Some(v) = output {
                cfg.devices.output = v;
            }
            if no_output {
                cfg.devices.output.clear();
            }
            if let Some(v) = dir {
                cfg.recording.directory = v;
            }
            run(&cfg, record, duration, plain)
        }
        Cmd::Process { input, output, channel } => process(&cfg, &input, output, channel),
        Cmd::Config { action } => match action {
            ConfigCmd::Path => {
                println!("{}", cfg_path.display());
                Ok(())
            }
            ConfigCmd::Show => {
                print!("{}", cfg.to_toml());
                Ok(())
            }
            ConfigCmd::Init { force } => {
                if cfg_path.exists() && !force {
                    bail!("{} already exists (use --force to overwrite)", cfg_path.display());
                }
                Config::default().save(&cfg_path)?;
                println!("Wrote {}", cfg_path.display());
                Ok(())
            }
        },
    }
}

fn list() -> Result<()> {
    println!("{:<40} {:>4} {:>4} {:>7}", "DEVICE", "IN", "OUT", "RATE");
    for d in engine::list_devices()? {
        let mut flags = String::new();
        if d.is_default_input {
            flags.push_str(" [default in]");
        }
        if d.is_default_output {
            flags.push_str(" [default out]");
        }
        println!(
            "{:<40} {:>4} {:>4} {:>7}{flags}",
            d.name,
            d.inputs,
            d.outputs,
            d.sample_rate.map_or("-".into(), |r| r.to_string())
        );
    }
    Ok(())
}

fn bar(db: f32, width: usize) -> String {
    // -60 dB .. 0 dB
    let n = (((db + 60.0) / 60.0).clamp(0.0, 1.0) * width as f32).round() as usize;
    format!("{}{}", "#".repeat(n), "-".repeat(width - n))
}

fn run(cfg: &Config, record: bool, duration: Option<f64>, plain: bool) -> Result<()> {
    let mut engine = Engine::start(cfg)?;
    let i = &engine.info;
    eprintln!("Input : {} (channel {}/{}, {} Hz)", i.input_name, i.input_channel, i.input_channels, i.input_rate);
    match &i.output_name {
        Some(o) => eprintln!("Output: {o} ({} Hz), estimated latency {:.1} ms", i.output_rate.unwrap(), i.est_latency_ms),
        None => eprintln!("Output: none (record only)"),
    }
    if record {
        let p = engine.start_recording()?;
        eprintln!("Recording:\n  {}\n  {}", p.raw.display(), p.processed.display());
    }
    eprintln!("Press Ctrl-C to stop.");

    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    ctrlc::set_handler(move || s.store(true, Ordering::SeqCst)).context("cannot set Ctrl-C handler")?;

    let started = Instant::now();
    let tick = if plain { Duration::from_secs(1) } else { Duration::from_millis(100) };
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(tick);
        let m = engine.meters();
        let rec = engine.recording_elapsed().map_or(String::new(), |d| format!(" REC {:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60));
        if plain {
            eprintln!(
                "in {:6.1} dB  out {:6.1} dB  GR peak {:5.1} warm {:5.1} lim {:5.1}  drift {:+6.1} ppm  xruns {}/{}  dropped {}  errors {}{rec}",
                m.in_peak_db, m.out_peak_db, m.gr_peak_db, m.gr_warm_db, m.gr_limiter_db, m.drift_ppm,
                m.underruns, m.overruns, m.rec_dropped, m.stream_errors
            );
        } else {
            eprint!(
                "\rIN {} {:6.1}  OUT {} {:6.1}  GR pk {:5.1} warm {:5.1} lim {:4.1}{rec}   ",
                bar(m.in_peak_db, 20), m.in_peak_db, bar(m.out_peak_db, 20), m.out_peak_db,
                m.gr_peak_db, m.gr_warm_db, m.gr_limiter_db
            );
        }
        if duration.is_some_and(|d| started.elapsed().as_secs_f64() >= d) {
            break;
        }
    }
    eprintln!();
    let m = engine.meters();
    if let Some((p, secs)) = engine.stop_recording()? {
        eprintln!("Saved {:.1} s:\n  {}\n  {}", secs, p.raw.display(), p.processed.display());
    }
    eprintln!("Stats: underruns {}, overruns {}, dropped recording samples {}, stream errors {}", m.underruns, m.overruns, m.rec_dropped, m.stream_errors);
    Ok(())
}

fn process(cfg: &Config, input: &PathBuf, output: Option<PathBuf>, channel: u16) -> Result<()> {
    let mut r = hound::WavReader::open(input).with_context(|| format!("cannot open {}", input.display()))?;
    let spec = r.spec();
    let nch = spec.channels as usize;
    if channel == 0 || channel as usize > nch {
        bail!("file has {nch} channels");
    }
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>()?
        }
    };
    let out_path = output.unwrap_or_else(|| {
        let stem = input.file_stem().unwrap_or_default().to_string_lossy().replace("_raw", "");
        input.with_file_name(format!("{stem}_processed.wav"))
    });
    let mut chain = Chain::new(&cfg.processing, spec.sample_rate as f32);
    let mut w = hound::WavWriter::create(
        &out_path,
        hound::WavSpec { channels: 1, sample_rate: spec.sample_rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float },
    )?;
    let (mut pin, mut pout) = (0f32, 0f32);
    for frame in samples.chunks_exact(nch) {
        let x = frame[channel as usize - 1];
        let y = chain.process(x);
        pin = pin.max(x.abs());
        pout = pout.max(y.abs());
        w.write_sample(y)?;
    }
    w.finalize()?;
    live_audio::engine::mark_mono_center(&out_path)?;
    println!(
        "Wrote {} (peak in {:.1} dBFS, peak out {:.1} dBFS)",
        out_path.display(),
        live_audio::dsp::lin_to_db(pin),
        live_audio::dsp::lin_to_db(pout)
    );
    Ok(())
}
