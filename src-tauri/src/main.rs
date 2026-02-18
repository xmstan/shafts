mod autostart;
mod commands;
mod interfaces;
#[cfg(target_os = "macos")]
mod macos_quit;
mod models;
mod processes;
mod ssh;
mod state;
mod store;
mod supervisor;
mod tray;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};

use crate::models::{InterfaceInfo, LocalBindMode, TunnelConfig, TunnelRuntime, TunnelStatus};
use crate::state::{AppState, SharedState};
use crate::store::ConfigStore;
use crate::supervisor::set_error_status;

#[tauri::command]
fn list_tunnels(state: State<SharedState>) -> Vec<TunnelConfig> {
  commands::list_tunnels(state.inner())
}

#[tauri::command]
fn get_tunnel(state: State<SharedState>, id: String) -> Result<TunnelConfig, String> {
  commands::get_tunnel(state.inner(), &id).map_err(|err| err.to_string())
}

#[tauri::command]
fn save_tunnel(app: AppHandle, state: State<SharedState>, config: TunnelConfig) -> Result<TunnelConfig, String> {
  commands::save_tunnel(&app, state.inner(), config).map_err(|err| err.to_string())
}

#[tauri::command]
fn delete_tunnel(app: AppHandle, state: State<SharedState>, id: String) -> Result<(), String> {
  commands::delete_tunnel(&app, state.inner(), &id).map_err(|err| err.to_string())
}

#[tauri::command]
fn start_tunnel(app: AppHandle, state: State<SharedState>, id: String, password: Option<String>) -> Result<(), String> {
  commands::start_tunnel(&app, state.inner(), &id, password).map_err(|err| err.to_string())
}

#[tauri::command]
fn stop_tunnel(app: AppHandle, state: State<SharedState>, id: String) -> Result<(), String> {
  commands::stop_tunnel(&app, state.inner(), &id).map_err(|err| err.to_string())
}

#[tauri::command]
fn restart_tunnel(app: AppHandle, state: State<SharedState>, id: String, password: Option<String>) -> Result<(), String> {
  commands::restart_tunnel(&app, state.inner(), &id, password).map_err(|err| err.to_string())
}

#[tauri::command]
fn get_runtime_state(state: State<SharedState>, id: String) -> TunnelRuntime {
  commands::get_runtime_state(state.inner(), &id)
}

#[tauri::command]
fn get_logs(state: State<SharedState>, id: String, limit: usize) -> Vec<String> {
  commands::get_logs(state.inner(), &id, limit)
}

#[tauri::command]
fn clear_logs(state: State<SharedState>, id: String) {
  commands::clear_logs(state.inner(), &id)
}

#[tauri::command]
fn list_network_interfaces() -> Vec<InterfaceInfo> {
  commands::list_network_interfaces()
}

#[tauri::command]
fn export_config(state: State<SharedState>) -> Result<String, String> {
  commands::export_config(state.inner()).map_err(|err| err.to_string())
}

#[tauri::command]
fn save_export_file(path: String, data: String) -> Result<(), String> {
  commands::save_export_file(&path, &data).map_err(|err| err.to_string())
}

#[tauri::command]
fn import_config_file(app: AppHandle, state: State<SharedState>, path: String, mode: String) -> Result<(), String> {
  commands::import_config_file(&app, state.inner(), &path, &mode).map_err(|err| err.to_string())
}

#[tauri::command]
fn set_launch_at_login(enabled: bool) -> Result<(), String> {
  commands::set_launch_at_login(enabled).map_err(|err| err.to_string())
}

#[tauri::command]
fn get_launch_at_login() -> Result<bool, String> {
  commands::get_launch_at_login().map_err(|err| err.to_string())
}

#[tauri::command]
fn get_stop_on_quit(state: State<SharedState>) -> bool {
  commands::get_stop_on_quit(state.inner())
}

#[tauri::command]
fn set_stop_on_quit(state: State<SharedState>, enabled: bool) -> Result<(), String> {
  commands::set_stop_on_quit(state.inner(), enabled).map_err(|err| err.to_string())
}

#[tauri::command]
fn confirm_quit(app: AppHandle, state: State<SharedState>) {
  let state = state.inner();
  if commands::get_stop_on_quit(state) {
    commands::stop_all(&app, state).ok();
  }
  state.quit_allowed.store(true, Ordering::SeqCst);
  #[cfg(target_os = "macos")]
  if state.dock_quit_pending.load(Ordering::SeqCst) {
    macos_quit::reply_to_terminate();
    return;
  }
  app.exit(0);
}

#[tauri::command]
fn cancel_quit(state: State<SharedState>) {
  #[cfg(target_os = "macos")]
  macos_quit::cancel_terminate(state.inner());
  #[cfg(not(target_os = "macos"))]
  let _ = state;
}

fn main() {
  let store = ConfigStore::new().expect("failed to create config store");
  let configs = store.load().unwrap_or_default();
  let settings = store.load_settings().unwrap_or_default();

  let state = Arc::new(AppState::new(store, configs, settings));

  let app = tauri::Builder::default()
    .manage(state.clone())
    .plugin(tauri_plugin_dialog::init())
    .on_window_event(|window, event| {
      if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" {
          api.prevent_close();
          let _ = window.hide();
        }
      }
    })
    .setup(move |app| {
      #[cfg(target_os = "macos")]
      let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
      tray::init_tray(app.handle(), state.clone())?;
      commands::hydrate_runtime_from_processes(app.handle(), &state).ok();
      #[cfg(target_os = "macos")]
      macos_quit::install(state.clone(), app.handle().clone());
      start_interface_watcher(app.handle(), state.clone());
      start_auto_tunnels(app.handle(), state.clone());
      Ok(())
    })
    .invoke_handler(tauri::generate_handler![
      list_tunnels,
      get_tunnel,
      save_tunnel,
      delete_tunnel,
      start_tunnel,
      stop_tunnel,
      restart_tunnel,
      get_runtime_state,
      get_logs,
      clear_logs,
      list_network_interfaces,
      export_config,
      save_export_file,
      import_config_file,
      set_launch_at_login,
      get_launch_at_login,
      get_stop_on_quit,
      set_stop_on_quit,
      confirm_quit,
      cancel_quit
    ])
    .build(tauri::generate_context!())
    .expect("error while running tauri application");

  app.run(|app, event| match event {
    #[cfg(target_os = "macos")]
    RunEvent::Ready => {
      if let Some(window) = app.get_webview_window("main") {
        if !window.is_visible().unwrap_or(false) {
          let _ = window.show();
        }
        let _ = window.set_focus();
      }
    }
    #[cfg(target_os = "macos")]
    RunEvent::Reopen { has_visible_windows, .. } => {
      if !has_visible_windows {
        macos_quit::open_window(app);
      } else if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_focus();
      }
    }
    RunEvent::ExitRequested { api, .. } => {
      let state = app.state::<SharedState>();
      if state.quit_allowed.load(Ordering::SeqCst) {
        return;
      }
      if !commands::get_stop_on_quit(&state) {
        return;
      }
      let running_count = commands::count_running_tunnels(&state);
      if running_count == 0 {
        return;
      }
      api.prevent_exit();
      if let Some(window) = app.get_webview_window("main") {
        if !window.is_visible().unwrap_or(false) {
          let _ = window.show();
          let _ = window.set_focus();
        }
        let _ = window.emit("quit_requested", QuitRequestedPayload { running_count });
      } else {
        commands::stop_all(app, &state).ok();
        state.quit_allowed.store(true, Ordering::SeqCst);
        app.exit(0);
      }
    }
    _ => {}
  });
}

fn start_auto_tunnels(app: &AppHandle, state: SharedState) {
  let configs = commands::list_tunnels(&state);
  for config in configs {
    if config.auto_start {
      commands::start_tunnel(app, &state, &config.id, None).ok();
    }
  }
}

fn start_interface_watcher(app: &AppHandle, state: SharedState) {
  let app_handle = app.clone();
  thread::spawn(move || loop {
    let interfaces = interfaces::list_interfaces();
    let mut cache = state.interface_cache.lock().unwrap();
    let changed = *cache != interfaces;
    if changed {
      *cache = interfaces.clone();
      let _ = app_handle.emit("interfaces_changed", InterfacesPayload { interfaces: interfaces.clone() });
    }
    drop(cache);

    if changed {
      let configs = commands::list_tunnels(&state);
      for config in configs {
        if config.local_bind_mode == LocalBindMode::Interface {
          let runtime = commands::get_runtime_state(&state, &config.id);
          if runtime.status != TunnelStatus::Running {
            continue;
          }
          let current = config
            .local_bind_interface
            .as_ref()
            .and_then(|name| interfaces::resolve_interface_ipv4(name));
          let mut map = state.interface_bind_ip.lock().unwrap();
          if let Some(previous) = map.get(&config.id) {
            if current.as_ref() != Some(previous) {
              set_error_status(
                &app_handle,
                &state,
                &config.id,
                "Interface IP changed; restart required"
              );
              if config.advanced_options.auto_reconnect {
                commands::restart_tunnel(&app_handle, &state, &config.id, None).ok();
              }
              if let Some(ip) = current.clone() {
                map.insert(config.id.clone(), ip);
              }
            }
          }
        }
      }
    }

    thread::sleep(Duration::from_secs(5));
  });
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InterfacesPayload {
  interfaces: Vec<InterfaceInfo>
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct QuitRequestedPayload {
  running_count: usize
}
