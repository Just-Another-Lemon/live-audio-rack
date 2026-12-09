use crate::dsp::ProcessingSettings;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DeviceSettings {
    /// Part of the input device name, case-insensitive. Empty = system default input.
    pub input: String,
    /// 1-based input channel that has the microphone.
    pub input_channel: u16,
    /// Send the processed audio to the "Live Audio Rack" microphone (our own driver).
    /// false = record only.
    pub live_output: bool,
    /// Requested hardware buffer size in frames. 0 = device default.
    pub buffer_frames: u32,
    /// Extra safety buffer between input and output, in milliseconds.
    pub latency_ms: f32,
    /// Part of the name of the device the sampler plays to (your headphones).
    /// Empty = the system default output.
    pub monitor: String,
}

impl Default for DeviceSettings {
    fn default() -> Self {
        Self {
            input: String::new(),
            input_channel: 1,
            live_output: true,
            buffer_frames: 256,
            latency_ms: 10.0,
            monitor: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RecordingSettings {
    /// Folder for recordings. `~` is expanded.
    pub directory: String,
}

impl Default for RecordingSettings {
    fn default() -> Self {
        Self { directory: "~/Music/Live Audio Rack".into() }
    }
}

impl RecordingSettings {
    pub fn directory_path(&self) -> PathBuf {
        expand_tilde(&self.directory)
    }
}

/// State of the rack window that is kept between launches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiSettings {
    /// "simple" or "detailed".
    pub mode: String,
    /// Name of the preset that was chosen last. Empty when none.
    pub preset: String,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self { mode: "simple".into(), preset: String::new() }
    }
}

/// A preset that the user saved. The built-in presets are in the rack window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserPreset {
    pub name: String,
    pub settings: ProcessingSettings,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub devices: DeviceSettings,
    pub processing: ProcessingSettings,
    pub recording: RecordingSettings,
    pub ui: UiSettings,
    pub presets: Vec<UserPreset>,
}

impl Config {
    /// Add a preset, or replace the one with the same name (case-insensitive).
    pub fn save_preset(&mut self, name: &str, settings: ProcessingSettings) {
        let name = name.trim().to_string();
        match self.presets.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) {
            Some(p) => (p.name, p.settings) = (name, settings),
            None => self.presets.push(UserPreset { name, settings }),
        }
    }

    pub fn delete_preset(&mut self, name: &str) {
        self.presets.retain(|p| !p.name.eq_ignore_ascii_case(name.trim()));
    }
}

pub fn expand_tilde(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(p)
}

impl Config {
    pub fn default_path() -> PathBuf {
        dirs::home_dir().unwrap_or_default().join(".config/live-audio/config.toml")
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("invalid config in {}", path.display()))
    }

    /// Load the file if it exists, otherwise return defaults.
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if path.exists() { Self::load(path) } else { Ok(Self::default()) }
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config serializes")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_toml())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_partial_file() {
        let c = Config::default();
        let back: Config = toml::from_str(&c.to_toml()).unwrap();
        assert_eq!(c, back);
        // A file with only one value keeps defaults for everything else.
        let partial: Config = toml::from_str("[processing.warm_compressor]\nratio = 4.0\n").unwrap();
        assert_eq!(partial.processing.warm_compressor.ratio, 4.0);
        assert_eq!(partial.devices, DeviceSettings::default());
        assert_eq!(partial.ui.mode, "simple");
    }

    #[test]
    fn presets_save_replace_delete_and_survive_toml() {
        let mut c = Config::default();
        let mut s = ProcessingSettings::default();
        s.simple.compression = 8.0;
        c.save_preset("My voice", s.clone());
        s.simple.compression = 2.0;
        c.save_preset(" my VOICE ", s);
        c.save_preset("Other", ProcessingSettings::default());
        assert_eq!(c.presets.len(), 2);
        assert_eq!(c.presets[0].settings.simple.compression, 2.0);
        let back: Config = toml::from_str(&c.to_toml()).unwrap();
        assert_eq!(back, c);
        c.delete_preset("my voice");
        assert_eq!(c.presets.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Other"]);
    }
}
