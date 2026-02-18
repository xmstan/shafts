use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::models::TunnelConfig;
use crate::ssh::{build_ssh_signature_tokens, resolve_local_bind};

struct ProcessInfo {
  pid: u32,
  args: Vec<String>
}

pub fn find_matching_ssh_pid(config: &TunnelConfig) -> Result<Option<u32>> {
  let resolved = match resolve_local_bind(config) {
    Ok(value) => value,
    Err(_) => return Ok(None)
  };

  let signature = build_ssh_signature_tokens(config, &resolved.local_bind_addr)?;
  let processes = list_ssh_processes()?;

  for process in processes {
    if matches_signature(&process.args, &signature) {
      return Ok(Some(process.pid));
    }
  }

  Ok(None)
}

pub fn is_pid_running(pid: u32) -> bool {
  Command::new("kill")
    .arg("-0")
    .arg(pid.to_string())
    .output()
    .map(|output| output.status.success())
    .unwrap_or(false)
}

pub fn kill_pid(pid: u32) -> Result<()> {
  Command::new("kill")
    .arg("-TERM")
    .arg(pid.to_string())
    .output()
    .context("failed to execute kill")?;
  Ok(())
}

pub fn kill_pid_force(pid: u32) -> Result<()> {
  Command::new("kill")
    .arg("-KILL")
    .arg(pid.to_string())
    .output()
    .context("failed to execute kill -KILL")?;
  Ok(())
}

fn list_ssh_processes() -> Result<Vec<ProcessInfo>> {
  let output = Command::new("ps")
    .args(["-ax", "-o", "pid=", "-o", "command="])
    .output()
    .context("failed to execute ps")?;

  let stdout = String::from_utf8_lossy(&output.stdout);
  let mut processes = Vec::new();

  for line in stdout.lines() {
    if line.trim().is_empty() {
      continue;
    }
    let (pid, command) = match split_pid_command(line) {
      Some(value) => value,
      None => continue
    };
    let tokens = split_command_line(command);
    if tokens.is_empty() {
      continue;
    }
    if !is_ssh_binary(&tokens[0]) {
      continue;
    }
    let args = tokens.into_iter().skip(1).collect();
    processes.push(ProcessInfo { pid, args });
  }

  Ok(processes)
}

fn split_pid_command(line: &str) -> Option<(u32, &str)> {
  let trimmed = line.trim_start();
  let mut chars = trimmed.char_indices();
  let mut end = None;
  for (idx, ch) in &mut chars {
    if ch.is_whitespace() {
      end = Some(idx);
      break;
    }
  }
  let end = end?;
  let pid_str = trimmed[..end].trim();
  let pid: u32 = pid_str.parse().ok()?;
  let command = trimmed[end..].trim();
  if command.is_empty() {
    None
  } else {
    Some((pid, command))
  }
}

fn split_command_line(command: &str) -> Vec<String> {
  let mut tokens = Vec::new();
  let mut current = String::new();
  let mut in_single = false;
  let mut in_double = false;
  let mut escape = false;

  for ch in command.chars() {
    if escape {
      current.push(ch);
      escape = false;
      continue;
    }
    match ch {
      '\\' => {
        escape = true;
      }
      '\'' => {
        if !in_double {
          in_single = !in_single;
        } else {
          current.push(ch);
        }
      }
      '"' => {
        if !in_single {
          in_double = !in_double;
        } else {
          current.push(ch);
        }
      }
      ch if ch.is_whitespace() && !in_single && !in_double => {
        if !current.is_empty() {
          tokens.push(current.clone());
          current.clear();
        }
      }
      _ => current.push(ch)
    }
  }

  if !current.is_empty() {
    tokens.push(current);
  }

  tokens
}

fn is_ssh_binary(command: &str) -> bool {
  Path::new(command)
    .file_name()
    .and_then(|name| name.to_str())
    .map(|name| name == "ssh")
    .unwrap_or(false)
}

fn matches_signature(args: &[String], signature: &[String]) -> bool {
  if signature.is_empty() {
    return false;
  }
  let mut index = 0usize;
  for token in args {
    if token == &signature[index] {
      index += 1;
      if index == signature.len() {
        return true;
      }
    }
  }
  false
}
