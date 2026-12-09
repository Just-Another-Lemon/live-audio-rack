//! Menu bar app: keeps the live chain running, gives a one-click record button and
//! opens the rack window, where every processing setting is a knob.

use live_audio::config::Config;
use live_audio::dsp::ProcessingSettings;
use live_audio::engine::{Engine, Meters};
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, EventLoopWindowTargetExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use wry::{WebView, WebViewBuilder};

const RACK_HTML: &str = include_str!("../../ui/rack.html");

/// Append a line to ~/Library/Logs/LiveAudioRack.log.
fn log(msg: impl AsRef<str>) {
    use std::io::Write;
    let path = dirs::home_dir().unwrap_or_default().join("Library/Logs/LiveAudioRack.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg.as_ref());
    }
}

enum UserEvent {
    Menu(MenuEvent),
    /// A JSON message from the rack window.
    Ipc(String),
}

#[derive(serde::Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum UiMsg {
    Ready,
    Set { settings: ProcessingSettings },
    Rec,
    Bypass { on: bool },
    Folder,
    /// `on` is what the user asked for, not a toggle: a second click on a button
    /// whose label has not caught up yet does nothing instead of undoing the first.
    SampleRec { on: bool },
    SamplePlay { on: bool },
    SampleAb { raw: bool },
    /// The loop region from the trim handles, as fractions of the sample.
    SampleTrim { start: f64, end: f64 },
    SetInput { name: String, channel: u16 },
    SavePreset { name: String, settings: ProcessingSettings },
    DeletePreset { name: String },
    /// The view ("simple" or "detailed") and the chosen preset, kept between launches.
    SetUi { mode: String, preset: String },
}

struct Ui {
    window: Window,
    webview: WebView,
    ready: bool,
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Draw a simple microphone glyph as a template image (alpha only; macOS tints it).
fn mic_icon(size: u32) -> Icon {
    let s = size as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let cx = s / 2.0;
    let set = |rgba: &mut Vec<u8>, x: u32, y: u32, a: f32| {
        let i = ((y * size + x) * 4) as usize;
        let a = (a.clamp(0.0, 1.0) * 255.0) as u8;
        if a > rgba[i + 3] {
            rgba[i..i + 4].copy_from_slice(&[0, 0, 0, a]);
        }
    };
    let cap_w = s * 0.30;
    let cap_top = s * 0.08;
    let cap_bot = s * 0.58;
    let r = cap_w / 2.0;
    let ring_r = s * 0.27;
    let ring_cy = s * 0.42;
    let stroke = s * 0.075;
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            // Capsule.
            let cy = py.clamp(cap_top + r, cap_bot - r);
            let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            set(&mut rgba, x, y, r - d + 0.5);
            // Lower half ring (the holder).
            if py > ring_cy {
                let d = ((px - cx).powi(2) + (py - ring_cy).powi(2)).sqrt();
                set(&mut rgba, x, y, stroke / 2.0 - (d - ring_r).abs() + 0.5);
            }
            // Stem and base.
            let stem_top = ring_cy + ring_r;
            if py >= stem_top && py <= s * 0.88 {
                set(&mut rgba, x, y, stroke / 2.0 - (px - cx).abs() + 0.5);
            }
            if (py - s * 0.88).abs() <= stroke / 2.0 && (px - cx).abs() <= s * 0.18 {
                set(&mut rgba, x, y, 1.0);
            }
        }
    }
    Icon::from_rgba(rgba, size, size).expect("valid icon")
}

struct App {
    cfg_path: PathBuf,
    cfg: Config,
    /// Settings changed in the window but not yet written to disk.
    save_due: Option<Instant>,
    proxy: EventLoopProxy<UserEvent>,
    ui: Option<Ui>,
    open_rack: MenuItem,
    engine: Option<Engine>,
    error: Option<String>,
    tray: Option<TrayIcon>,
    status: MenuItem,
    level: MenuItem,
    record: MenuItem,
    processing: CheckMenuItem,
    open_dir: MenuItem,
    edit_cfg: MenuItem,
    restart: MenuItem,
    quit: MenuItem,
    last_saved: Option<String>,
    peak_hold: (f32, f32, f32),
    last_meter: Instant,
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        Self {
            cfg_path: Config::default_path(),
            cfg: Config::default(),
            save_due: None,
            proxy,
            ui: None,
            open_rack: MenuItem::new("Open Rack…", true, None),
            engine: None,
            error: None,
            tray: None,
            status: MenuItem::new("Starting…", false, None),
            level: MenuItem::new("", false, None),
            record: MenuItem::new("Start Recording", false, None),
            processing: CheckMenuItem::new("Processing On (Meet audio)", true, true, None),
            open_dir: MenuItem::new("Open Recordings Folder", true, None),
            edit_cfg: MenuItem::new("Edit Settings File…", true, None),
            restart: MenuItem::new("Reload Settings", true, None),
            quit: MenuItem::new("Quit Live Audio Rack", true, None),
            last_saved: None,
            peak_hold: (-90.0, -90.0, 0.0),
            last_meter: Instant::now(),
        }
    }

    fn build_tray(&mut self) {
        let menu = Menu::new();
        menu.append_items(&[
            &self.status,
            &self.level,
            &PredefinedMenuItem::separator(),
            &self.open_rack,
            &self.record,
            &self.processing,
            &PredefinedMenuItem::separator(),
            &self.open_dir,
            &self.edit_cfg,
            &self.restart,
            &PredefinedMenuItem::separator(),
            &self.quit,
        ])
        .expect("menu");
        self.tray = Some(
            TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_icon_templated(mic_icon(36))
                .with_tooltip("Live Audio Rack")
                .build()
                .expect("tray icon"),
        );
    }

    fn start_engine(&mut self) {
        if let Some(mut e) = self.engine.take() {
            let _ = e.stop_recording();
        }
        self.flush_save();
        let result = Config::load_or_default(&self.cfg_path).and_then(|cfg| {
            self.cfg = cfg;
            Engine::start(&self.cfg)
        });
        match result {
            Ok(e) => {
                let i = &e.info;
                let route = match &i.output_name {
                    Some(o) => format!("{} (ch. {}) → {}", i.input_name, i.input_channel, o),
                    None => format!("{} (ch. {}) → recording only", i.input_name, i.input_channel),
                };
                if let Some(oe) = &i.output_error {
                    log(format!("no live output: {oe}"));
                }
                log(format!("engine started: {route}, latency {:.1} ms", i.est_latency_ms));
                self.status.set_text(route);
                e.set_bypass(!self.processing.is_checked());
                // The engine runs (it can record) even when the driver is missing;
                // the rack shows why Meet gets no audio.
                self.error = e.info.output_error.clone();
                self.engine = Some(e);
            }
            Err(err) => {
                log(format!("engine failed: {err:#}"));
                self.status.set_text(format!("Error: {err:#}"));
                self.error = Some(format!("{err:#}"));
            }
        }
        self.refresh();
        self.send_init();
    }

    // ----- rack window -----

    fn open_window(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        // A Dock icon and Cmd+Tab entry while the window is open.
        target.set_activation_policy_at_runtime(ActivationPolicy::Regular);
        if let Some(ui) = &self.ui {
            ui.window.set_visible(true);
            ui.window.set_focus();
            return;
        }
        // Centre on the main display (the one with the menu bar).
        let (w, h): (f64, f64) = (1100.0, 900.0);
        let mut builder = WindowBuilder::new().with_title("Live Audio Rack").with_inner_size(LogicalSize::new(w, h));
        if let Some(m) = target.primary_monitor() {
            let sz = m.size().to_logical::<f64>(m.scale_factor());
            let pos = m.position().to_logical::<f64>(m.scale_factor());
            let h = h.min(sz.height - 80.0);
            builder = builder
                .with_inner_size(LogicalSize::new(w.min(sz.width - 40.0), h))
                .with_position(LogicalPosition::new(pos.x + (sz.width - w).max(0.0) / 2.0, pos.y + 40.0));
        }
        let window = match builder
            .with_min_inner_size(LogicalSize::new(640.0, 400.0))
            .build(target)
        {
            Ok(w) => w,
            Err(err) => {
                log(format!("window failed: {err}"));
                return;
            }
        };
        let proxy = self.proxy.clone();
        let webview = WebViewBuilder::new()
            .with_html(RACK_HTML)
            .with_background_color((23, 20, 15, 255))
            .with_accept_first_mouse(true)
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(UserEvent::Ipc(req.body().clone()));
            })
            .build(&window);
        match webview {
            Ok(webview) => {
                window.set_focus();
                self.ui = Some(Ui { window, webview, ready: false });
                log("rack window opened");
            }
            Err(err) => log(format!("webview failed: {err}")),
        }
    }

    fn eval(&self, js: &str) {
        if let Some(ui) = &self.ui {
            if ui.ready {
                let _ = ui.webview.evaluate_script(js);
            }
        }
    }

    fn send_init(&self) {
        let (route, bypass) = match &self.engine {
            Some(e) => {
                let i = &e.info;
                (
                    format!("Latency {:.0} ms · {} kHz", i.est_latency_ms, i.input_rate / 1000),
                    e.is_bypassed(),
                )
            }
            None => ("Not running".to_string(), false),
        };
        // Input devices for the selector. Our own microphone is left out: using it as
        // the input would feed the output back into itself.
        let out_name = self.engine.as_ref().and_then(|e| e.info.output_name.clone()).unwrap_or_default();
        let inputs: Vec<_> = live_audio::engine::list_devices()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| d.inputs > 0 && d.name != live_audio::virtual_out::MIC_NAME)
            .map(|d| serde_json::json!({"name": d.name, "channels": d.inputs}))
            .collect();
        let input = self.engine.as_ref().map_or(self.cfg.devices.input.clone(), |e| e.info.input_name.clone());
        let msg = serde_json::json!({
            "inputs": inputs,
            "input": input,
            "channel": self.cfg.devices.input_channel,
            "output": if out_name.is_empty() { None } else { Some(html_escape(&out_name)) },
            "settings": self.cfg.processing,
            "presets": self.cfg.presets,
            "defaults": ProcessingSettings::default(),
            "ui": self.cfg.ui,
            "bypass": bypass,
            "route": route,
            "error": self.error,
        });
        self.eval(&format!("LA.init({msg})"));
    }

    fn send_wave(&self) {
        if let Some(e) = &self.engine {
            let peaks: Vec<f32> = e.sample_waveform(600).iter().map(|p| (p * 1000.0).round() / 1000.0).collect();
            let (start, end) = e.trim();
            self.eval(&format!("LA.wave({},{start},{end})", serde_json::json!(peaks)));
        }
    }

    /// The sampler state at once, so the buttons answer a click without waiting
    /// for the next meter tick.
    fn send_sampler(&self) {
        if let Some(e) = &self.engine {
            self.eval(&format!("LA.sampler({})", serde_json::json!(e.sampler_state())));
        }
    }

    fn send_meters(&self, m: &Meters, rec: Option<f64>) {
        let msg = serde_json::json!({
            "sampler": self.engine.as_ref().map(|e| e.sampler_state()),
            "in": m.in_peak_db.max(-90.0),
            "out": m.out_peak_db.max(-90.0),
            "grG": m.gr_gate_db,
            "grP": m.gr_peak_db,
            "grW": m.gr_warm_db,
            "grL": m.gr_limiter_db,
            "rec": rec,
            "saved": self.last_saved.as_deref().map(|s| s.replace("Saved ", "")),
        });
        self.eval(&format!("LA.meters({msg})"));
    }

    fn handle_ipc(&mut self, body: &str) {
        let msg: UiMsg = match serde_json::from_str(body) {
            Ok(m) => m,
            Err(err) => {
                log(format!("bad ui message: {err}"));
                return;
            }
        };
        match msg {
            UiMsg::Ready => {
                if let Some(ui) = &mut self.ui {
                    ui.ready = true;
                }
                log("rack ui ready");
                self.send_init();
                self.send_wave();
            }
            UiMsg::Set { settings } => {
                if let Some(e) = &mut self.engine {
                    if !e.update_processing(&settings) {
                        log("settings queue full");
                    }
                }
                self.cfg.processing = settings;
                self.save_due = Some(Instant::now() + Duration::from_millis(800));
            }
            UiMsg::Rec => self.toggle_record(),
            UiMsg::Bypass { on } => {
                self.processing.set_checked(!on);
                if let Some(e) = &self.engine {
                    e.set_bypass(on);
                }
            }
            UiMsg::Folder => self.open_folder(),
            UiMsg::SampleRec { on } => {
                let Some(e) = &mut self.engine else { return };
                if on == e.is_sampling() {
                    return;
                }
                if on {
                    e.start_sample();
                    log("sample recording started");
                    self.eval("LA.wave([],0,1)");
                } else {
                    let secs = e.stop_sample();
                    log(format!("sample recorded: {secs:.1} s"));
                    self.send_wave();
                }
                self.send_sampler();
            }
            UiMsg::SamplePlay { on } => {
                let Some(e) = &mut self.engine else { return };
                if on == e.is_playing() {
                    return;
                }
                if on {
                    let was_recording = e.is_sampling();
                    match e.play() {
                        Ok(()) => {
                            log(format!("sample playback started: {:?}", e.sampler_state()));
                            self.eval("LA.error('')");
                        }
                        Err(err) => {
                            log(format!("sample playback failed: {err:#}"));
                            let msg = serde_json::json!(format!("Sample playback failed: {err:#}"));
                            self.eval(&format!("LA.error({msg})"));
                        }
                    }
                    if was_recording {
                        self.send_wave();
                    }
                } else {
                    e.stop_play();
                    log("sample playback stopped");
                }
                self.send_sampler();
            }
            UiMsg::SampleTrim { start, end } => {
                if let Some(e) = &self.engine {
                    e.set_trim(start, end);
                }
            }
            UiMsg::SavePreset { name, settings } => {
                if !name.trim().is_empty() {
                    self.cfg.save_preset(&name, settings);
                    self.cfg.ui.preset = format!("u:{}", name.trim());
                    self.save_now();
                }
                self.eval(&format!("LA.presets({})", serde_json::json!(self.cfg.presets)));
            }
            UiMsg::DeletePreset { name } => {
                self.cfg.delete_preset(&name);
                self.save_now();
                self.eval(&format!("LA.presets({})", serde_json::json!(self.cfg.presets)));
            }
            UiMsg::SetUi { mode, preset } => {
                self.cfg.ui = live_audio::config::UiSettings { mode, preset };
                self.save_due = Some(Instant::now() + Duration::from_millis(800));
            }
            UiMsg::SetInput { name, channel } => {
                log(format!("input changed: {name} ch {channel}"));
                self.flush_save();
                let mut cfg = Config::load_or_default(&self.cfg_path).unwrap_or_else(|_| self.cfg.clone());
                cfg.processing = self.cfg.processing.clone();
                cfg.devices.input = name;
                cfg.devices.input_channel = channel.max(1);
                if let Err(err) = cfg.save(&self.cfg_path) {
                    log(format!("settings save failed: {err:#}"));
                }
                // Reopens the audio streams with the new input; settings come from the file.
                self.start_engine();
            }
            UiMsg::SampleAb { raw } => {
                if let Some(e) = &self.engine {
                    e.set_play_raw(raw);
                }
            }
        }
    }

    fn save_now(&mut self) {
        self.save_due = Some(Instant::now());
        self.flush_save();
    }

    fn flush_save(&mut self) {
        if self.save_due.take().is_some() {
            match self.cfg.save(&self.cfg_path) {
                Ok(()) => log("settings saved"),
                Err(err) => log(format!("settings save failed: {err:#}")),
            }
        }
    }

    fn open_folder(&self) {
        let dir = self.cfg.recording.directory_path();
        let _ = std::fs::create_dir_all(&dir);
        let _ = Command::new("open").arg(&dir).spawn();
    }

    fn toggle_record(&mut self) {
        let Some(e) = self.engine.as_mut() else {
            log("record clicked but engine is not running");
            return;
        };
        if e.is_recording() {
            match e.stop_recording() {
                Ok(Some((p, secs))) => {
                    log(format!("recording saved: {:.1} s, {} + {}", secs, p.raw.display(), p.processed.display()));
                    self.last_saved = Some(format!(
                        "Saved {:.0} s: {}",
                        secs,
                        p.raw.file_name().unwrap_or_default().to_string_lossy().replace("_raw.wav", "")
                    ));
                }
                Ok(None) => {}
                Err(err) => {
                    log(format!("stop recording failed: {err:#}"));
                    self.last_saved = Some(format!("Save error: {err:#}"));
                }
            }
        } else {
            match e.start_recording() {
                Ok(p) => log(format!("recording started: {}", p.raw.display())),
                Err(err) => {
                    log(format!("start recording failed: {err:#}"));
                    self.last_saved = Some(format!("Recording did not start: {err:#}"));
                }
            }
        }
        self.refresh();
    }

    fn refresh(&mut self) {
        let recording = self.engine.as_ref().is_some_and(|e| e.is_recording());
        self.record.set_enabled(self.engine.is_some());
        self.record.set_text(if recording { "Stop Recording" } else { "Start Recording" });
        if let Some(tray) = &self.tray {
            let title = match (&self.engine, &self.error) {
                (_, Some(_)) => Some("!".to_string()),
                (Some(e), _) => e.recording_elapsed().map(|d| {
                    format!("● {:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
                }),
                _ => None,
            };
            tray.set_title(title.as_deref());
        }
        if !recording {
            if let Some(s) = &self.last_saved {
                self.level.set_text(s);
            }
        }
    }

    fn tick(&mut self) {
        if self.save_due.is_some_and(|t| Instant::now() >= t) {
            self.flush_save();
        }
        if let Some(e) = &mut self.engine {
            let stopped = e.pump_sample();
            if !stopped && e.is_sampling() {
                let peaks: Vec<f32> = e.take_live_peaks().iter().map(|p| (p * 1000.0).round() / 1000.0).collect();
                if !peaks.is_empty() {
                    self.eval(&format!("LA.waveLive({})", serde_json::json!(peaks)));
                }
            }
            if stopped {
                log("sample reached the maximum length");
                self.send_wave();
            }
        }
        let Some(e) = &self.engine else { return };
        let m = e.meters();
        let rec = e.recording_elapsed().map(|d| d.as_secs_f64());
        self.send_meters(&m, rec);
        let Some(e) = &self.engine else { return };
        // Hold the highest value for the 0.5 s display window.
        self.peak_hold.0 = self.peak_hold.0.max(m.in_peak_db);
        self.peak_hold.1 = self.peak_hold.1.max(m.out_peak_db);
        self.peak_hold.2 = self.peak_hold.2.min(m.gr_peak_db + m.gr_warm_db + m.gr_limiter_db);
        if self.last_meter.elapsed() >= Duration::from_millis(500) {
            let (i, o, gr) = self.peak_hold;
            if e.is_recording() || self.last_saved.is_none() {
                self.level.set_text(format!("In {:.0} dB · out {:.0} dB · compression {:.1} dB", i.max(-90.0), o.max(-90.0), gr));
            }
            self.peak_hold = (-90.0, -90.0, 0.0);
            self.last_meter = Instant::now();
            self.refresh();
        }
    }

    fn handle_menu(&mut self, ev: MenuEvent, target: &EventLoopWindowTarget<UserEvent>) -> bool {
        let id = ev.id();
        log(format!("menu event: {:?}", id));
        if id == self.open_rack.id() {
            self.open_window(target);
        } else if id == self.record.id() {
            self.toggle_record();
        } else if id == self.processing.id() {
            if let Some(e) = &self.engine {
                e.set_bypass(!self.processing.is_checked());
            }
            self.send_init();
        } else if id == self.open_dir.id() {
            self.open_folder();
        } else if id == self.edit_cfg.id() {
            self.flush_save();
            if !self.cfg_path.exists() {
                let _ = Config::default().save(&self.cfg_path);
            }
            let _ = Command::new("open").arg("-t").arg(&self.cfg_path).spawn();
        } else if id == self.restart.id() {
            self.last_saved = None;
            self.start_engine();
        } else if id == self.quit.id() {
            self.flush_save();
            if let Some(mut e) = self.engine.take() {
                let _ = e.stop_recording();
            }
            return true;
        }
        false
    }
}

fn main() {
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let proxy = event_loop.create_proxy();
    let app_proxy = proxy.clone();
    let proxy = std::sync::Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Menu(ev));
    })));

    log("app launched");
    let mut app = App::new(app_proxy);
    let mut next_tick = Instant::now();
    event_loop.run(move |event, target, control_flow| {
        // Meters run at ~30 fps while the rack window is open, 10 fps otherwise.
        // A fixed deadline, so a stream of mouse events cannot starve the meters.
        let now = Instant::now();
        if now >= next_tick {
            app.tick();
            let period = if app.ui.is_some() { 33 } else { 100 };
            next_tick = now + Duration::from_millis(period);
        }
        *control_flow = ControlFlow::WaitUntil(next_tick);
        match event {
            Event::NewEvents(StartCause::Init) => {
                app.build_tray();
                app.start_engine();
                app.open_window(target);
            }
            Event::UserEvent(UserEvent::Menu(ev)) => {
                if app.handle_menu(ev, target) {
                    app.ui.take();
                    app.tray.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(UserEvent::Ipc(body)) => app.handle_ipc(&body),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // Free the web view's memory; the audio keeps running.
                app.ui.take();
                target.set_activation_policy_at_runtime(ActivationPolicy::Accessory);
                log("rack window closed");
            }
            _ => {}
        }
    });
}
