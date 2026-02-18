use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::models::{AppSettings, TunnelConfig};

pub struct ConfigStore {
  path: PathBuf,
  settings_path: PathBuf
}

impl ConfigStore {
  pub fn new() -> Result<Self> {
    let base = dirs::data_dir().context("failed to resolve data dir")?;
    let dir = base.join("shafts");
    if !dir.exists() {
      let legacy_dir = base.join("ssh-tunnel-manager");
      if legacy_dir.exists() {
        // Best-effort migration from the legacy app data directory.
        if fs::rename(&legacy_dir, &dir).is_err() {
          fs::create_dir_all(&dir).context("failed to create app data dir")?;
          for file_name in ["tunnels.json", "settings.json"] {
            let legacy_path = legacy_dir.join(file_name);
            if legacy_path.exists() {
              let _ = fs::copy(&legacy_path, dir.join(file_name));
            }
          }
        }
      } else {
        fs::create_dir_all(&dir).context("failed to create app data dir")?;
      }
    }
    let path = dir.join("tunnels.json");
    let settings_path = dir.join("settings.json");
    Ok(Self { path, settings_path })
  }

  pub fn load(&self) -> Result<Vec<TunnelConfig>> {
    if !self.path.exists() {
      return Ok(Vec::new());
    }
    let data = fs::read_to_string(&self.path).context("failed to read tunnels.json")?;
    let configs: Vec<TunnelConfig> = serde_json::from_str(&data).context("failed to parse tunnels.json")?;
    Ok(configs)
  }

  pub fn save(&self, configs: &[TunnelConfig]) -> Result<()> {
    let data = serde_json::to_string_pretty(configs).context("failed to serialize tunnels")?;
    fs::write(&self.path, data).context("failed to write tunnels.json")?;
    Ok(())
  }

  pub fn load_settings(&self) -> Result<AppSettings> {
    if !self.settings_path.exists() {
      return Ok(AppSettings::default());
    }
    let data = fs::read_to_string(&self.settings_path).context("failed to read settings.json")?;
    let settings: AppSettings = serde_json::from_str(&data).context("failed to parse settings.json")?;
    Ok(settings)
  }

  pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
    let data = serde_json::to_string_pretty(settings).context("failed to serialize settings")?;
    fs::write(&self.settings_path, data).context("failed to write settings.json")?;
    Ok(())
  }
}
