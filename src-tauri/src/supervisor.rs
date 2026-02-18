use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::models::{TunnelConfig, TunnelRuntime, TunnelStatus};
use crate::ssh::{build_ssh_args, resolve_local_bind};
use crate::state::{LOG_BUFFER_LIMIT, SharedState};
use crate::tray::refresh_tray;

#[derive(Clone)]
pub struct SupervisorHandle {
  pub stop_flag: Arc<AtomicBool>
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TunnelStatusPayload {
  tunnel_id: String,
  status: TunnelStatus,
  error: Option<String>,
  pid: Option<u32>
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TunnelLogPayload {
  tunnel_id: String,
  stream: String,
  line: String,
  ts: i64
}

struct AskpassHandle {
  path: PathBuf
}

impl AskpassHandle {
  fn new() -> Result<Self> {
    let mut path = std::env::temp_dir();
    let name = format!("ssh-tunnel-askpass-{}", Uuid::new_v4());
    path.push(name);

    let script = [
      "#!/bin/sh",
      "if [ -z \"$SSH_TUNNEL_MANAGER_PASSWORD\" ]; then",
      "  exit 1",
      "fi",
      "printf '%s\\n' \"$SSH_TUNNEL_MANAGER_PASSWORD\"",
      ""
    ]
    .join("\n");

    fs::write(&path, script)?;
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }

    Ok(Self { path })
  }

  fn path(&self) -> &std::path::Path {
    &self.path
  }
}

impl Drop for AskpassHandle {
  fn drop(&mut self) {
    let _ = fs::remove_file(&self.path);
  }
}

fn build_control_path(tunnel_id: &str) -> PathBuf {
  // Truncate to 16 hex chars to keep the total socket path under macOS's
  // 104-byte sockaddr_un.sun_path limit even when SSH appends a temp suffix
  // during ControlMaster socket creation (e.g. ".XXXXXXXXXX").
  let safe_id: String = tunnel_id.chars().filter(|ch| ch.is_ascii_alphanumeric()).take(16).collect();
  let name = format!("shafts-ctl-{}", safe_id);
  let mut path = std::env::temp_dir();
  path.push(name);
  path
}

fn build_target(config: &TunnelConfig) -> String {
  let mut target = String::new();
  if let Some(user) = &config.ssh_user {
    if !user.is_empty() {
      target.push_str(user);
      target.push('@');
    }
  }
  target.push_str(&config.remote_host);
  target
}

fn is_control_master_ready(control_path: &std::path::Path, config: &TunnelConfig) -> bool {
  let status = Command::new("ssh")
    .arg("-S")
    .arg(control_path)
    .arg("-O")
    .arg("check")
    .arg("-o")
    .arg("BatchMode=yes")
    .arg("-p")
    .arg(config.remote_port.to_string())
    .arg(build_target(config))
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status();

  status.map(|value| value.success()).unwrap_or(false)
}

pub fn start_tunnel_supervisor(
  app: AppHandle,
  state: SharedState,
  config: TunnelConfig,
  password: Option<String>
) -> Result<SupervisorHandle> {
  let stop_flag = Arc::new(AtomicBool::new(false));
  let handle = SupervisorHandle {
    stop_flag: stop_flag.clone()
  };

  let password = password.and_then(|value| if value.is_empty() { None } else { Some(value) });
  let askpass = if password.is_some() {
    Some(AskpassHandle::new()?)
  } else {
    None
  };

  let tunnel_id = config.id.clone();
  let app_clone = app.clone();
  let state_clone = state.clone();

  thread::spawn(move || {
    let mut attempt = 0u32;
    loop {
      if stop_flag.load(Ordering::SeqCst) {
        update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Stopped, None, None, Some(0), None);
        break;
      }

      update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Starting, None, None, Some(attempt), None);

      let resolved = match resolve_local_bind(&config) {
        Ok(value) => value,
        Err(err) => {
          update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Error, Some(err.to_string()), None, Some(attempt), None);
          break;
        }
      };

      if let Some(ip) = resolved.interface_ip {
        let mut map = state_clone.interface_bind_ip.lock().unwrap();
        map.insert(tunnel_id.clone(), ip);
      }

      let control_path = build_control_path(&tunnel_id);
      let _ = fs::remove_file(&control_path);
      let mut args = match build_ssh_args(&config, &resolved.local_bind_addr, password.is_some()) {
        Ok(value) => value,
        Err(err) => {
          update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Error, Some(err.to_string()), None, Some(attempt), None);
          break;
        }
      };
      args.splice(
        0..0,
        vec![
          "-o".to_string(),
          "ControlMaster=yes".to_string(),
          "-o".to_string(),
          format!("ControlPath={}", control_path.display()),
          "-o".to_string(),
          "ControlPersist=no".to_string()
        ]
      );

      let mut command = Command::new("ssh");
      command.args(args);
      command.stdout(Stdio::piped());
      command.stderr(Stdio::piped());
      if let (Some(ref password), Some(ref askpass)) = (&password, &askpass) {
        command.env("SSH_ASKPASS", askpass.path());
        command.env("SSH_ASKPASS_REQUIRE", "force");
        command.env("DISPLAY", "1");
        command.env("SSH_TUNNEL_MANAGER_PASSWORD", password);
      }

      let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
          let message = if err.kind() == std::io::ErrorKind::NotFound {
            "ssh binary not found".to_string()
          } else {
            format!("failed to start ssh: {err}")
          };
          update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Error, Some(message), None, Some(attempt), None);
          break;
        }
      };

      let pid = child.id();
      update_status(
        &app_clone,
        &state_clone,
        &tunnel_id,
        TunnelStatus::Starting,
        None,
        Some(pid),
        Some(attempt),
        None
      );

      let stdout = child.stdout.take();
      let stderr = child.stderr.take();

      if let Some(reader) = stdout {
        spawn_log_reader(
          app_clone.clone(),
          state_clone.clone(),
          tunnel_id.clone(),
          "stdout",
          reader
        );
      }

      if let Some(reader) = stderr {
        spawn_log_reader(
          app_clone.clone(),
          state_clone.clone(),
          tunnel_id.clone(),
          "stderr",
          reader
        );
      }

      let mut exit_status = None;
      let mut connected = false;
      let mut last_check = Instant::now() - Duration::from_secs(1);
      loop {
        if stop_flag.load(Ordering::SeqCst) {
          let _ = child.kill();
          exit_status = child.wait().ok();
          break;
        }
        if !connected && last_check.elapsed() >= Duration::from_millis(500) {
          last_check = Instant::now();
          if is_control_master_ready(&control_path, &config) {
            connected = true;
            update_status(
              &app_clone,
              &state_clone,
              &tunnel_id,
              TunnelStatus::Running,
              None,
              Some(pid),
              Some(0),
              Some(now_ms())
            );
          }
        }
        match child.try_wait() {
          Ok(Some(status)) => {
            exit_status = Some(status);
            break;
          }
          Ok(None) => {
            thread::sleep(Duration::from_millis(200));
          }
          Err(_) => {
            break;
          }
        }
      }
      let _ = fs::remove_file(&control_path);

      if stop_flag.load(Ordering::SeqCst) {
        update_status(&app_clone, &state_clone, &tunnel_id, TunnelStatus::Stopped, None, None, Some(0), None);
        break;
      }

      let mut auto_reconnect = config.advanced_options.auto_reconnect;
      if auto_reconnect {
        if let Some(last_error) = state_clone
          .runtimes
          .lock()
          .unwrap()
          .get(&tunnel_id)
          .and_then(|runtime| runtime.last_error.clone())
        {
          if is_fatal_error(&last_error) {
            auto_reconnect = false;
          }
        }
      }

      if auto_reconnect {
        attempt = attempt.saturating_add(1);
        update_status(
          &app_clone,
          &state_clone,
          &tunnel_id,
          TunnelStatus::Reconnecting,
          None,
          None,
          Some(attempt),
          None
        );

        let backoff = compute_backoff_seconds(
          attempt,
          config
            .advanced_options
            .reconnect_backoff_max_seconds
            .unwrap_or(60)
        );
        thread::sleep(Duration::from_secs(backoff as u64));
        continue;
      }

      let message = exit_status
        .map(|status| format!("ssh exited: {status}"))
        .unwrap_or_else(|| "ssh exited".to_string());

      let existing_error = state_clone
        .runtimes
        .lock()
        .unwrap()
        .get(&tunnel_id)
        .and_then(|runtime| runtime.last_error.clone());

      let message = existing_error.unwrap_or(message);

      update_status(
        &app_clone,
        &state_clone,
        &tunnel_id,
        TunnelStatus::Error,
        Some(message),
        None,
        Some(attempt),
        None
      );
      break;
    }
  });

  Ok(handle)
}

pub fn stop_tunnel_supervisor(handle: &SupervisorHandle) -> Result<()> {
  handle.stop_flag.store(true, Ordering::SeqCst);
  Ok(())
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(
  app: AppHandle,
  state: SharedState,
  tunnel_id: String,
  stream: &str,
  reader: R
) {
  let stream_name = stream.to_string();
  thread::spawn(move || {
    let buf = BufReader::new(reader);
    for line_result in buf.lines() {
      let line = match line_result {
        Ok(line) => line,
        Err(_) => break
      };
      let ts = now_ms();
      append_log(&app, &state, &tunnel_id, &stream_name, &line, ts);
      if stream_name == "stderr" {
        if let Some(message) = detect_error(&line) {
          update_status(&app, &state, &tunnel_id, TunnelStatus::Error, Some(message), None, None, None);
        }
      }
    }
  });
}

fn append_log(
  app: &AppHandle,
  state: &SharedState,
  tunnel_id: &str,
  stream: &str,
  line: &str,
  ts: i64
) {
  let mut logs = state.logs.lock().unwrap();
  let entry = logs.entry(tunnel_id.to_string()).or_insert_with(VecDeque::new);
  let formatted = format!("[{ts}] [{stream}] {line}");
  entry.push_back(formatted);
  while entry.len() > LOG_BUFFER_LIMIT {
    entry.pop_front();
  }
  drop(logs);

  let payload = TunnelLogPayload {
    tunnel_id: tunnel_id.to_string(),
    stream: stream.to_string(),
    line: line.to_string(),
    ts
  };
  let _ = app.emit("tunnel_log_line", payload);
}

pub fn log_system_message(app: &AppHandle, state: &SharedState, tunnel_id: &str, message: &str) {
  append_log(app, state, tunnel_id, "system", message, now_ms());
}

fn update_status(
  app: &AppHandle,
  state: &SharedState,
  tunnel_id: &str,
  status: TunnelStatus,
  error: Option<String>,
  pid: Option<u32>,
  reconnect_attempts: Option<u32>,
  started_at: Option<i64>
) {
  let mut runtimes = state.runtimes.lock().unwrap();
  let entry = runtimes
    .entry(tunnel_id.to_string())
    .or_insert_with(TunnelRuntime::default);

  entry.status = status.clone();
  if status == TunnelStatus::Running {
    entry.last_error = None;
  }
  if error.is_some() {
    entry.last_error = error.clone();
  }
  if let Some(pid) = pid {
    entry.pid = Some(pid);
  } else if matches!(status, TunnelStatus::Stopped | TunnelStatus::Error) {
    entry.pid = None;
  }

  if let Some(attempts) = reconnect_attempts {
    entry.reconnect_attempts = attempts;
  }

  if let Some(started) = started_at {
    entry.started_at = Some(started);
  } else if matches!(status, TunnelStatus::Stopped | TunnelStatus::Error) {
    entry.started_at = None;
  }

  drop(runtimes);

  let payload = TunnelStatusPayload {
    tunnel_id: tunnel_id.to_string(),
    status: status.clone(),
    error,
    pid
  };
  let _ = app.emit("tunnel_status_changed", payload);

  let _ = refresh_tray(app, state);
}

pub fn set_error_status(app: &AppHandle, state: &SharedState, tunnel_id: &str, message: &str) {
  update_status(
    app,
    state,
    tunnel_id,
    TunnelStatus::Error,
    Some(message.to_string()),
    None,
    None,
    None
  );
}

pub fn set_runtime_status(
  app: &AppHandle,
  state: &SharedState,
  tunnel_id: &str,
  status: TunnelStatus,
  error: Option<String>,
  pid: Option<u32>
) {
  update_status(
    app,
    state,
    tunnel_id,
    status,
    error,
    pid,
    None,
    None
  );
}

fn detect_error(line: &str) -> Option<String> {
  if line.contains("Permission denied (publickey,password)") {
    return Some("Permission denied (publickey,password) - check key file or password".to_string());
  }

  let candidates = [
    "Address already in use",
    "Permission denied",
    "Could not resolve hostname",
    "Host key verification failed"
  ];
  for candidate in candidates {
    if line.contains(candidate) {
      if candidate == "Permission denied" {
        return Some("Permission denied - check key file or password".to_string());
      }
      return Some(candidate.to_string());
    }
  }
  None
}

fn is_fatal_error(message: &str) -> bool {
  let fatal = [
    "Permission denied",
    "Could not resolve hostname",
    "Host key verification failed"
  ];
  fatal.iter().any(|needle| message.contains(needle))
}

fn compute_backoff_seconds(attempt: u32, max_seconds: u16) -> u16 {
  let sequence = [1u16, 2, 5, 10, 30];
  let idx = (attempt.saturating_sub(1)) as usize;
  let mut value = if idx < sequence.len() { sequence[idx] } else { *sequence.last().unwrap() };
  if value > max_seconds {
    value = max_seconds;
  }
  value
}

fn now_ms() -> i64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .unwrap_or_else(|_| Duration::from_secs(0))
    .as_millis() as i64
}
