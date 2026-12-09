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
            input: "Studio 68c".into(),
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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub devices: DeviceSettings,
    pub processing: ProcessingSettings,
    pub recording: RecordingSettings,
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
    }
}
