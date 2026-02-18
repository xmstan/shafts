use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TunnelStatus {
  Stopped,
  Starting,
  Running,
  Error,
  Reconnecting
}

impl std::fmt::Display for TunnelStatus {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let s = match self {
      TunnelStatus::Stopped => "stopped",
      TunnelStatus::Starting => "starting",
      TunnelStatus::Running => "running",
      TunnelStatus::Error => "error",
      TunnelStatus::Reconnecting => "reconnecting"
    };
    write!(f, "{s}")
  }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TunnelType {
  Local,
  Remote,
  Dynamic
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LocalBindMode {
  Loopback,
  All,
  Ip,
  Interface
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForwardRule {
  pub id: String,
  #[serde(rename = "type")]
  pub forward_type: TunnelType,
  pub local_port: Option<u16>,
  pub remote_port: Option<u16>,
  pub remote_dest_host: Option<String>,
  pub remote_dest_port: Option<u16>,
  pub local_dest_host: Option<String>,
  pub local_dest_port: Option<u16>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedOptions {
  pub compression: bool,
  pub server_alive_interval: Option<u16>,
  pub server_alive_count_max: Option<u16>,
  pub connect_timeout: Option<u16>,
  #[serde(default = "default_exit_on_forward_failure")]
  pub exit_on_forward_failure: bool,
  #[serde(default = "default_auto_reconnect")]
  pub auto_reconnect: bool,
  pub reconnect_backoff_max_seconds: Option<u16>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelConfig {
  pub id: String,
  pub name: String,
  #[serde(rename = "type")]
  pub tunnel_type: TunnelType,
  pub ssh_user: Option<String>,
  pub remote_host: String,
  #[serde(default = "default_remote_port")]
  pub remote_port: u16,
  pub identity_files: Option<Vec<String>>,
  pub proxy_jump: Option<String>,
  pub local_bind_mode: LocalBindMode,
  pub local_bind_ip: Option<String>,
  pub local_bind_interface: Option<String>,
  pub remote_bind_ip: Option<String>,
  #[serde(default)]
  pub forwards: Vec<ForwardRule>,
  #[serde(default)]
  pub auto_start: bool,
  #[serde(default)]
  pub advanced_options: AdvancedOptions,
  pub additional_args: Option<String>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelRuntime {
  pub status: TunnelStatus,
  pub pid: Option<u32>,
  pub last_error: Option<String>,
  pub reconnect_attempts: u32,
  pub started_at: Option<i64>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
  #[serde(default, alias = "stopOnClose")]
  pub stop_on_quit: bool
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InterfaceInfo {
  pub name: String,
  pub ipv4s: Vec<String>
}

impl Default for TunnelRuntime {
  fn default() -> Self {
    Self {
      status: TunnelStatus::Stopped,
      pid: None,
      last_error: None,
      reconnect_attempts: 0,
      started_at: None
    }
  }
}

impl Default for AdvancedOptions {
  fn default() -> Self {
    Self {
      compression: false,
      server_alive_interval: None,
      server_alive_count_max: None,
      connect_timeout: None,
      exit_on_forward_failure: default_exit_on_forward_failure(),
      auto_reconnect: default_auto_reconnect(),
      reconnect_backoff_max_seconds: Some(60)
    }
  }
}

impl Default for AppSettings {
  fn default() -> Self {
    Self { stop_on_quit: false }
  }
}

fn default_remote_port() -> u16 {
  22
}

fn default_exit_on_forward_failure() -> bool {
  true
}

fn default_auto_reconnect() -> bool {
  true
}
