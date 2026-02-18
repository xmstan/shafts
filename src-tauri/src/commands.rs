use std::collections::VecDeque;
use std::fs;

use anyhow::{anyhow, Context, Result};
use tauri::AppHandle;
use uuid::Uuid;

use crate::models::{InterfaceInfo, TunnelConfig, TunnelRuntime, TunnelStatus};
use crate::processes;
use crate::ssh::validate_config;
use crate::state::{LOG_BUFFER_LIMIT, SharedState};
use crate::supervisor::{log_system_message, start_tunnel_supervisor, stop_tunnel_supervisor};
use crate::tray::refresh_tray;
use crate::{interfaces, autostart};

pub fn list_tunnels(state: &SharedState) -> Vec<TunnelConfig> {
  let configs = state.configs.lock().unwrap();
  let mut items: Vec<TunnelConfig> = configs.values().cloned().collect();
  items.sort_by(|a, b| a.name.cmp(&b.name));
  items
}

pub fn get_tunnel(state: &SharedState, id: &str) -> Result<TunnelConfig> {
  let configs = state.configs.lock().unwrap();
  configs
    .get(id)
    .cloned()
    .ok_or_else(|| anyhow!("tunnel not found"))
}

pub fn save_tunnel(app: &AppHandle, state: &SharedState, mut config: TunnelConfig) -> Result<TunnelConfig> {
  if config.id.trim().is_empty() {
    config.id = Uuid::new_v4().to_string();
  }
  normalize_config(&mut config);
  validate_config(&config)?;

  let (all, existed): (Vec<TunnelConfig>, bool) = {
    let mut configs = state.configs.lock().unwrap();
    let existed = configs.contains_key(&config.id);
    configs.insert(config.id.clone(), config.clone());
    (configs.values().cloned().collect(), existed)
  };
  state.store.save(&all)?;
  refresh_tray(app, state).ok();
  if existed {
    log_system_message(app, state, &config.id, "Tunnel updated");
  }
  Ok(config)
}

pub fn delete_tunnel(app: &AppHandle, state: &SharedState, id: &str) -> Result<()> {
  stop_tunnel(app, state, id).ok();
  let all: Vec<TunnelConfig> = {
    let mut configs = state.configs.lock().unwrap();
    configs.remove(id);
    configs.values().cloned().collect()
  };
  state.store.save(&all)?;
  state.runtimes.lock().unwrap().remove(id);
  state.logs.lock().unwrap().remove(id);
  refresh_tray(app, state).ok();
  Ok(())
}

pub fn start_tunnel(app: &AppHandle, state: &SharedState, id: &str, password: Option<String>) -> Result<()> {
  start_tunnel_internal(app, state, id, password, false)
}

pub fn stop_tunnel(app: &AppHandle, state: &SharedState, id: &str) -> Result<()> {
  log_system_message(app, state, id, "Stop requested");
  let mut supervisors = state.supervisors.lock().unwrap();
  if let Some(handle) = supervisors.remove(id) {
    stop_tunnel_supervisor(&handle)?;
  }
  drop(supervisors);

  let pid = state
    .runtimes
    .lock()
    .unwrap()
    .get(id)
    .and_then(|runtime| runtime.pid)
    .or_else(|| {
      get_tunnel(state, id)
        .ok()
        .and_then(|config| processes::find_matching_ssh_pid(&config).ok().flatten())
    });

  if let Some(pid) = pid {
    if processes::is_pid_running(pid) {
      processes::kill_pid(pid).ok();
      for _ in 0..20 {
        if !processes::is_pid_running(pid) {
          break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
      }
      if processes::is_pid_running(pid) {
        processes::kill_pid_force(pid).ok();
      }
    }
  }
  crate::supervisor::set_runtime_status(app, state, id, TunnelStatus::Stopped, None, None);
  refresh_tray(app, state).ok();
  Ok(())
}

pub fn restart_tunnel(app: &AppHandle, state: &SharedState, id: &str, password: Option<String>) -> Result<()> {
  stop_tunnel(app, state, id).ok();
  start_tunnel_internal(app, state, id, password, true)?;
  Ok(())
}

pub fn get_runtime_state(state: &SharedState, id: &str) -> TunnelRuntime {
  let runtimes = state.runtimes.lock().unwrap();
  runtimes.get(id).cloned().unwrap_or_default()
}

pub fn get_logs(state: &SharedState, id: &str, limit: usize) -> Vec<String> {
  let logs = state.logs.lock().unwrap();
  let mut items = logs.get(id).cloned().unwrap_or_else(VecDeque::new);
  let len = items.len();
  let start = if limit >= len { 0 } else { len - limit };
  items
    .drain(..start)
    .for_each(drop);
  items.into_iter().collect()
}

pub fn clear_logs(state: &SharedState, id: &str) {
  let mut logs = state.logs.lock().unwrap();
  logs.insert(id.to_string(), VecDeque::with_capacity(LOG_BUFFER_LIMIT));
}

pub fn list_network_interfaces() -> Vec<InterfaceInfo> {
  interfaces::list_interfaces()
}

pub fn export_config(state: &SharedState) -> Result<String> {
  let configs = list_tunnels(state);
  let data = serde_json::to_string_pretty(&configs)?;
  Ok(data)
}

pub fn save_export_file(path: &str, data: &str) -> Result<()> {
  fs::write(path, data).context("failed to write export file")?;
  Ok(())
}

pub fn import_config_file(app: &AppHandle, state: &SharedState, path: &str, mode: &str) -> Result<()> {
  let json_string = fs::read_to_string(path).context("failed to read import file")?;
  let configs: Vec<TunnelConfig> = serde_json::from_str(&json_string).context("invalid JSON")?;

  let mut configs = configs;
  for config in &mut configs {
    normalize_config(config);
    validate_config(config)?;
  }

  if mode == "replace" {
    stop_all(app, state).ok();
    let all: Vec<TunnelConfig> = {
      let mut map = state.configs.lock().unwrap();
      map.clear();
      for config in configs {
        map.insert(config.id.clone(), config);
      }
      map.values().cloned().collect()
    };
    state.store.save(&all)?;
    refresh_tray(app, state).ok();
    return Ok(());
  }

  if mode == "merge" {
    let all: Vec<TunnelConfig> = {
      let mut map = state.configs.lock().unwrap();
      for mut config in configs {
        if map.contains_key(&config.id) {
          config.id = Uuid::new_v4().to_string();
        }
        map.insert(config.id.clone(), config);
      }
      map.values().cloned().collect()
    };
    state.store.save(&all)?;
    refresh_tray(app, state).ok();
    return Ok(());
  }

  Err(anyhow!("invalid import mode"))
}

fn normalize_config(config: &mut TunnelConfig) {
  config.ssh_user = clean_string(config.ssh_user.take());
  config.proxy_jump = clean_string(config.proxy_jump.take());
  config.local_bind_ip = clean_string(config.local_bind_ip.take());
  config.local_bind_interface = clean_string(config.local_bind_interface.take());
  config.remote_bind_ip = clean_string(config.remote_bind_ip.take());
  config.additional_args = clean_string(config.additional_args.take());
  if let Some(list) = &mut config.identity_files {
    list.retain(|item| !item.trim().is_empty());
    if list.is_empty() {
      config.identity_files = None;
    }
  }
}

fn clean_string(value: Option<String>) -> Option<String> {
  value
    .and_then(|v| {
      let trimmed = v.trim().to_string();
      if trimmed.is_empty() {
        None
      } else {
        Some(trimmed)
      }
    })
}

pub fn set_launch_at_login(enabled: bool) -> Result<()> {
  autostart::set_launch_at_login(enabled)
}

pub fn get_launch_at_login() -> Result<bool> {
  autostart::get_launch_at_login()
}

pub fn get_stop_on_quit(state: &SharedState) -> bool {
  state.settings.lock().unwrap().stop_on_quit
}

pub fn set_stop_on_quit(state: &SharedState, enabled: bool) -> Result<()> {
  let mut settings = state.settings.lock().unwrap();
  settings.stop_on_quit = enabled;
  state.store.save_settings(&settings)?;
  Ok(())
}

pub fn hydrate_runtime_from_processes(app: &AppHandle, state: &SharedState) -> Result<()> {
  let configs = list_tunnels(state);
  for config in configs {
    match processes::find_matching_ssh_pid(&config) {
      Ok(Some(pid)) => {
        crate::supervisor::set_runtime_status(app, state, &config.id, TunnelStatus::Running, None, Some(pid));
      }
      Ok(None) => {
        crate::supervisor::set_runtime_status(app, state, &config.id, TunnelStatus::Stopped, None, None);
      }
      Err(err) => {
        crate::supervisor::set_runtime_status(app, state, &config.id, TunnelStatus::Error, Some(err.to_string()), None);
      }
    }
  }
  Ok(())
}

fn start_tunnel_internal(
  app: &AppHandle,
  state: &SharedState,
  id: &str,
  password: Option<String>,
  force_restart: bool
) -> Result<()> {
  let config = get_tunnel(state, id)?;

  if force_restart {
    log_system_message(app, state, id, "Restart requested");
  } else {
    log_system_message(app, state, id, "Start requested");
  }

  let mut supervisors = state.supervisors.lock().unwrap();
  if supervisors.contains_key(id) {
    let runtime = get_runtime_state(state, id);
    if matches!(runtime.status, TunnelStatus::Running | TunnelStatus::Starting | TunnelStatus::Reconnecting) {
      if !force_restart {
        return Ok(());
      }
    }
    supervisors.remove(id);
  }
  drop(supervisors);

  let runtime = get_runtime_state(state, id);
  if let Some(pid) = runtime.pid {
    if processes::is_pid_running(pid) {
      if !force_restart && runtime.status == TunnelStatus::Running {
        return Ok(());
      }
      processes::kill_pid(pid).ok();
      for _ in 0..20 {
        if !processes::is_pid_running(pid) {
          break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
      }
    }
  }

  let mut supervisors = state.supervisors.lock().unwrap();
  let handle = start_tunnel_supervisor(app.clone(), state.clone(), config, password)?;
  supervisors.insert(id.to_string(), handle);
  refresh_tray(app, state).ok();
  Ok(())
}

pub fn count_running_tunnels(state: &SharedState) -> usize {
  let configs = list_tunnels(state);
  let runtimes = state.runtimes.lock().unwrap();
  let mut count = 0usize;

  for config in &configs {
    let runtime = runtimes.get(&config.id);
    let status_running = runtime
      .map(|value| matches!(value.status, TunnelStatus::Running | TunnelStatus::Starting | TunnelStatus::Reconnecting))
      .unwrap_or(false);
    let pid_running = runtime
      .and_then(|value| value.pid)
      .map(processes::is_pid_running)
      .unwrap_or(false);

    let mut is_running = status_running || pid_running;
    if !is_running {
      if let Ok(Some(pid)) = processes::find_matching_ssh_pid(config) {
        if processes::is_pid_running(pid) {
          is_running = true;
        }
      }
    }

    if is_running {
      count += 1;
    }
  }

  count
}

pub fn start_all(app: &AppHandle, state: &SharedState) -> Result<()> {
  let configs = list_tunnels(state);
  for config in configs {
    start_tunnel(app, state, &config.id, None).ok();
  }
  Ok(())
}

pub fn stop_all(app: &AppHandle, state: &SharedState) -> Result<()> {
  let configs = list_tunnels(state);
  for config in configs {
    stop_tunnel(app, state, &config.id).ok();
  }
  Ok(())
}
