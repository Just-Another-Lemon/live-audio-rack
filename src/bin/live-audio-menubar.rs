//! Menu bar app: keeps the live chain running and gives a one-click record button.

use live_audio::config::Config;
use live_audio::engine::Engine;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Append a line to ~/Library/Logs/LiveAudio.log.
fn log(msg: impl AsRef<str>) {
    use std::io::Write;
    let path = dirs::home_dir().unwrap_or_default().join("Library/Logs/LiveAudio.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), msg.as_ref());
    }
}

enum UserEvent {
    Menu(MenuEvent),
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
    fn new() -> Self {
        Self {
            cfg_path: Config::default_path(),
            engine: None,
            error: None,
            tray: None,
            status: MenuItem::new("Käynnistetään…", false, None),
            level: MenuItem::new("", false, None),
            record: MenuItem::new("Aloita nauhoitus", false, None),
            processing: CheckMenuItem::new("Käsittely päällä (Meet-ääni)", true, true, None),
            open_dir: MenuItem::new("Avaa tallennuskansio", true, None),
            edit_cfg: MenuItem::new("Muokkaa asetuksia…", true, None),
            restart: MenuItem::new("Lataa asetukset uudelleen", true, None),
            quit: MenuItem::new("Lopeta Live Audio", true, None),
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
                .with_tooltip("Live Audio")
                .build()
                .expect("tray icon"),
        );
    }

    fn start_engine(&mut self) {
        if let Some(mut e) = self.engine.take() {
            let _ = e.stop_recording();
        }
        let result = Config::load_or_default(&self.cfg_path).and_then(|cfg| Engine::start(&cfg));
        match result {
            Ok(e) => {
                let i = &e.info;
                let route = match &i.output_name {
                    Some(o) => format!("{} (kan. {}) → {}", i.input_name, i.input_channel, o),
                    None => format!("{} (kan. {}) → vain tallennus", i.input_name, i.input_channel),
                };
                log(format!("engine started: {route}, latency {:.1} ms", i.est_latency_ms));
                self.status.set_text(route);
                e.set_bypass(!self.processing.is_checked());
                self.engine = Some(e);
                self.error = None;
            }
            Err(err) => {
                log(format!("engine failed: {err:#}"));
                self.status.set_text(format!("Virhe: {err:#}"));
                self.error = Some(format!("{err:#}"));
            }
        }
        self.refresh();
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
                        "Tallennettu {:.0} s: {}",
                        secs,
                        p.raw.file_name().unwrap_or_default().to_string_lossy().replace("_raw.wav", "")
                    ));
                }
                Ok(None) => {}
                Err(err) => {
                    log(format!("stop recording failed: {err:#}"));
                    self.last_saved = Some(format!("Tallennusvirhe: {err:#}"));
                }
            }
        } else {
            match e.start_recording() {
                Ok(p) => log(format!("recording started: {}", p.raw.display())),
                Err(err) => {
                    log(format!("start recording failed: {err:#}"));
                    self.last_saved = Some(format!("Nauhoitus ei alkanut: {err:#}"));
                }
            }
        }
        self.refresh();
    }

    fn refresh(&mut self) {
        let recording = self.engine.as_ref().is_some_and(|e| e.is_recording());
        self.record.set_enabled(self.engine.is_some());
        self.record.set_text(if recording { "Lopeta nauhoitus" } else { "Aloita nauhoitus" });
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
        let Some(e) = &self.engine else { return };
        let m = e.meters();
        // Hold the highest value for the 0.5 s display window.
        self.peak_hold.0 = self.peak_hold.0.max(m.in_peak_db);
        self.peak_hold.1 = self.peak_hold.1.max(m.out_peak_db);
        self.peak_hold.2 = self.peak_hold.2.min(m.gr_peak_db + m.gr_warm_db + m.gr_limiter_db);
        if self.last_meter.elapsed() >= Duration::from_millis(500) {
            let (i, o, gr) = self.peak_hold;
            if e.is_recording() || self.last_saved.is_none() {
                self.level.set_text(format!("Sisään {:.0} dB · ulos {:.0} dB · kompressio {:.1} dB", i.max(-90.0), o.max(-90.0), gr));
            }
            self.peak_hold = (-90.0, -90.0, 0.0);
            self.last_meter = Instant::now();
            self.refresh();
        }
    }

    fn handle_menu(&mut self, ev: MenuEvent) -> bool {
        let id = ev.id();
        log(format!("menu event: {:?}", id));
        if id == self.record.id() {
            self.toggle_record();
        } else if id == self.processing.id() {
            if let Some(e) = &self.engine {
                e.set_bypass(!self.processing.is_checked());
            }
        } else if id == self.open_dir.id() {
            let dir = Config::load_or_default(&self.cfg_path).unwrap_or_default().recording.directory_path();
            let _ = std::fs::create_dir_all(&dir);
            let _ = Command::new("open").arg(&dir).spawn();
        } else if id == self.edit_cfg.id() {
            if !self.cfg_path.exists() {
                let _ = Config::default().save(&self.cfg_path);
            }
            let _ = Command::new("open").arg("-t").arg(&self.cfg_path).spawn();
        } else if id == self.restart.id() {
            self.last_saved = None;
            self.start_engine();
        } else if id == self.quit.id() {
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
    let proxy = std::sync::Mutex::new(proxy);
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev| {
        let _ = proxy.lock().unwrap().send_event(UserEvent::Menu(ev));
    })));

    log("app launched");
    let mut app = App::new();
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100));
        match event {
            Event::NewEvents(StartCause::Init) => {
                app.build_tray();
                app.start_engine();
            }
            Event::UserEvent(UserEvent::Menu(ev)) => {
                if app.handle_menu(ev) {
                    app.tray.take();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.tick(),
            _ => {}
        }
    });
}
