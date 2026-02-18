use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::sync::atomic::AtomicBool;

use crate::models::{AppSettings, InterfaceInfo, TunnelConfig, TunnelRuntime};
use crate::store::ConfigStore;
use crate::supervisor::SupervisorHandle;

pub const LOG_BUFFER_LIMIT: usize = 2000;

pub struct AppState {
  pub store: ConfigStore,
  pub configs: Mutex<HashMap<String, TunnelConfig>>,
  pub settings: Mutex<AppSettings>,
  pub runtimes: Mutex<HashMap<String, TunnelRuntime>>,
  pub logs: Mutex<HashMap<String, VecDeque<String>>>,
  pub supervisors: Mutex<HashMap<String, SupervisorHandle>>,
  pub interface_cache: Mutex<Vec<InterfaceInfo>>,
  pub interface_bind_ip: Mutex<HashMap<String, String>>,
  pub tray: Mutex<Option<tauri::tray::TrayIcon<tauri::Wry>>>,
  pub quit_allowed: AtomicBool,
  /// Set when we returned NSTerminateLater from applicationShouldTerminate:.
  /// confirm_quit must call replyToApplicationShouldTerminate: instead of
  /// app.exit(0) so macOS can complete the termination sequence.
  pub dock_quit_pending: AtomicBool
}

impl AppState {
  pub fn new(store: ConfigStore, configs: Vec<TunnelConfig>, settings: AppSettings) -> Self {
    let config_map = configs
      .into_iter()
      .map(|config| (config.id.clone(), config))
      .collect();
    Self {
      store,
      configs: Mutex::new(config_map),
      settings: Mutex::new(settings),
      runtimes: Mutex::new(HashMap::new()),
      logs: Mutex::new(HashMap::new()),
      supervisors: Mutex::new(HashMap::new()),
      interface_cache: Mutex::new(Vec::new()),
      interface_bind_ip: Mutex::new(HashMap::new()),
      tray: Mutex::new(None),
      quit_allowed: AtomicBool::new(false),
      dock_quit_pending: AtomicBool::new(false)
    }
  }
}

pub type SharedState = Arc<AppState>;
