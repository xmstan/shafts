use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const PLIST_LABEL: &str = "com.shafts.shafts";
const LEGACY_PLIST_LABEL: &str = "com.shafts.ssh-tunnel-manager";

pub fn set_launch_at_login(enabled: bool) -> Result<()> {
  #[cfg(not(target_os = "macos"))]
  {
    if enabled {
      return Err(anyhow!("launch at login is only supported on macOS"));
    }
    return Ok(());
  }

  #[cfg(target_os = "macos")]
  {
    let plist_path = plist_path_for(PLIST_LABEL)?;
    let legacy_plist_path = plist_path_for(LEGACY_PLIST_LABEL)?;
    if enabled {
      if legacy_plist_path.exists() {
        let _ = Command::new("launchctl")
          .arg("unload")
          .arg("-w")
          .arg(&legacy_plist_path)
          .status();
        fs::remove_file(&legacy_plist_path).ok();
      }
      let exe = std::env::current_exe().context("failed to resolve app path")?;
      if let Some(parent) = plist_path.parent() {
        fs::create_dir_all(parent).context("failed to create LaunchAgents directory")?;
      }
      let contents = render_plist(&exe.to_string_lossy());
      fs::write(&plist_path, contents).context("failed to write launch agent plist")?;
    } else {
      if plist_path.exists() {
        let _ = Command::new("launchctl")
          .arg("unload")
          .arg("-w")
          .arg(&plist_path)
          .status();
        fs::remove_file(&plist_path).ok();
      }
      if legacy_plist_path.exists() {
        let _ = Command::new("launchctl")
          .arg("unload")
          .arg("-w")
          .arg(&legacy_plist_path)
          .status();
        fs::remove_file(&legacy_plist_path).ok();
      }
    }
    Ok(())
  }
}

pub fn get_launch_at_login() -> Result<bool> {
  #[cfg(not(target_os = "macos"))]
  {
    return Ok(false);
  }

  #[cfg(target_os = "macos")]
  {
    let plist_path = plist_path_for(PLIST_LABEL)?;
    Ok(plist_path.exists())
  }
}

#[cfg(target_os = "macos")]
fn plist_path_for(label: &str) -> Result<PathBuf> {
  let home = dirs::home_dir().context("failed to resolve home dir")?;
  Ok(home
    .join("Library")
    .join("LaunchAgents")
    .join(format!("{label}.plist")))
}

#[cfg(target_os = "macos")]
fn render_plist(exe: &str) -> String {
  format!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{}</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>{}</string>\n  </array>\n  <key>RunAtLoad</key>\n  <true/>\n  <key>KeepAlive</key>\n  <false/>\n</dict>\n</plist>\n",
    PLIST_LABEL, exe
  )
}
