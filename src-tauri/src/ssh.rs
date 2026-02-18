use anyhow::{anyhow, Context, Result};

use crate::interfaces::resolve_interface_ipv4;
use crate::models::{ForwardRule, LocalBindMode, TunnelConfig, TunnelType};

pub struct ResolvedBind {
  pub local_bind_addr: String,
  pub interface_ip: Option<String>
}

pub fn resolve_local_bind(config: &TunnelConfig) -> Result<ResolvedBind> {
  let addr = match config.local_bind_mode {
    LocalBindMode::Loopback => "127.0.0.1".to_string(),
    LocalBindMode::All => "0.0.0.0".to_string(),
    LocalBindMode::Ip => {
      config
        .local_bind_ip
        .clone()
        .ok_or_else(|| anyhow!("localBindIP required for ip bind mode"))?
    }
    LocalBindMode::Interface => {
      let name = config
        .local_bind_interface
        .clone()
        .ok_or_else(|| anyhow!("localBindInterface required for interface bind mode"))?;
      let ip = resolve_interface_ipv4(&name)
        .ok_or_else(|| anyhow!("no IPv4 address found for interface {name}"))?;
      ip
    }
  };

  let interface_ip = if matches!(config.local_bind_mode, LocalBindMode::Interface) {
    Some(addr.clone())
  } else {
    None
  };

  Ok(ResolvedBind {
    local_bind_addr: addr,
    interface_ip
  })
}

pub fn build_ssh_args(config: &TunnelConfig, bind_addr: &str, allow_password: bool) -> Result<Vec<String>> {
  let mut args: Vec<String> = Vec::new();

  args.push("-N".to_string());
  args.push("-o".to_string());
  args.push(format!("BatchMode={}", if allow_password { "no" } else { "yes" }));
  if allow_password {
    args.push("-o".to_string());
    args.push("NumberOfPasswordPrompts=1".to_string());
  }

  if config.advanced_options.exit_on_forward_failure {
    args.push("-o".to_string());
    args.push("ExitOnForwardFailure=yes".to_string());
  }

  if config.advanced_options.compression {
    args.push("-C".to_string());
  }

  if let Some(interval) = config.advanced_options.server_alive_interval {
    args.push("-o".to_string());
    args.push(format!("ServerAliveInterval={interval}"));
  }

  if let Some(count) = config.advanced_options.server_alive_count_max {
    args.push("-o".to_string());
    args.push(format!("ServerAliveCountMax={count}"));
  }

  if let Some(timeout) = config.advanced_options.connect_timeout {
    args.push("-o".to_string());
    args.push(format!("ConnectTimeout={timeout}"));
  }

  if let Some(identity_files) = &config.identity_files {
    for identity in identity_files {
      args.push("-i".to_string());
      args.push(identity.clone());
    }
  }

  if let Some(proxy) = &config.proxy_jump {
    if proxy.trim().is_empty() {
      // ignore
    } else {
      args.push("-J".to_string());
      args.push(proxy.clone());
    }
  }

  let remote_bind_addr = config
    .remote_bind_ip
    .clone()
    .filter(|value| !value.trim().is_empty())
    .unwrap_or_else(|| "127.0.0.1".to_string());

  for forward in &config.forwards {
    match forward.forward_type {
      TunnelType::Local => {
        let rule = build_local_forward(bind_addr, forward)?;
        args.push("-L".to_string());
        args.push(rule);
      }
      TunnelType::Remote => {
        let rule = build_remote_forward(&remote_bind_addr, forward)?;
        args.push("-R".to_string());
        args.push(rule);
      }
      TunnelType::Dynamic => {
        let rule = build_dynamic_forward(bind_addr, forward)?;
        args.push("-D".to_string());
        args.push(rule);
      }
    }
  }

  if let Some(raw) = &config.additional_args {
    let extra = parse_additional_args(raw)?;
    args.extend(extra);
  }

  let mut target = String::new();
  if let Some(user) = &config.ssh_user {
    if !user.is_empty() {
      target.push_str(user);
      target.push('@');
    }
  }
  target.push_str(&config.remote_host);

  args.push("-p".to_string());
  args.push(config.remote_port.to_string());
  args.push(target);

  Ok(args)
}

pub fn build_ssh_signature_tokens(config: &TunnelConfig, bind_addr: &str) -> Result<Vec<String>> {
  let mut tokens: Vec<String> = Vec::new();

  tokens.push("-N".to_string());

  let remote_bind_addr = config
    .remote_bind_ip
    .clone()
    .filter(|value| !value.trim().is_empty())
    .unwrap_or_else(|| "127.0.0.1".to_string());

  for forward in &config.forwards {
    match forward.forward_type {
      TunnelType::Local => {
        let rule = build_local_forward(bind_addr, forward)?;
        tokens.push("-L".to_string());
        tokens.push(rule);
      }
      TunnelType::Remote => {
        let rule = build_remote_forward(&remote_bind_addr, forward)?;
        tokens.push("-R".to_string());
        tokens.push(rule);
      }
      TunnelType::Dynamic => {
        let rule = build_dynamic_forward(bind_addr, forward)?;
        tokens.push("-D".to_string());
        tokens.push(rule);
      }
    }
  }

  tokens.push("-p".to_string());
  tokens.push(config.remote_port.to_string());

  let mut target = String::new();
  if let Some(user) = &config.ssh_user {
    if !user.is_empty() {
      target.push_str(user);
      target.push('@');
    }
  }
  target.push_str(&config.remote_host);
  tokens.push(target);

  Ok(tokens)
}

fn build_local_forward(bind_addr: &str, forward: &ForwardRule) -> Result<String> {
  let local_port = forward
    .local_port
    .ok_or_else(|| anyhow!("localPort required for local forward"))?;
  let remote_host = forward
    .remote_dest_host
    .clone()
    .ok_or_else(|| anyhow!("remoteDestHost required for local forward"))?;
  let remote_port = forward
    .remote_dest_port
    .ok_or_else(|| anyhow!("remoteDestPort required for local forward"))?;
  Ok(format!("{bind_addr}:{local_port}:{remote_host}:{remote_port}"))
}

fn build_remote_forward(bind_addr: &str, forward: &ForwardRule) -> Result<String> {
  let remote_port = forward
    .remote_port
    .ok_or_else(|| anyhow!("remotePort required for remote forward"))?;
  let local_host = forward
    .local_dest_host
    .clone()
    .ok_or_else(|| anyhow!("localDestHost required for remote forward"))?;
  let local_port = forward
    .local_dest_port
    .ok_or_else(|| anyhow!("localDestPort required for remote forward"))?;
  Ok(format!("{bind_addr}:{remote_port}:{local_host}:{local_port}"))
}

fn build_dynamic_forward(bind_addr: &str, forward: &ForwardRule) -> Result<String> {
  let local_port = forward
    .local_port
    .ok_or_else(|| anyhow!("localPort required for dynamic forward"))?;
  Ok(format!("{bind_addr}:{local_port}"))
}

pub fn parse_additional_args(raw: &str) -> Result<Vec<String>> {
  let mut args = Vec::new();
  let mut current = String::new();
  let mut chars = raw.chars().peekable();
  let mut in_single = false;
  let mut in_double = false;

  while let Some(ch) = chars.next() {
    match ch {
      '\\' => {
        if let Some(next) = chars.next() {
          current.push(next);
        }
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
      ' ' | '\t' | '\n' if !in_single && !in_double => {
        if !current.is_empty() {
          args.push(current.clone());
          current.clear();
        }
      }
      _ => current.push(ch)
    }
  }

  if in_single || in_double {
    return Err(anyhow!("unterminated quote in additionalArgs"));
  }

  if !current.is_empty() {
    args.push(current);
  }

  for token in &args {
    if token == "-L" || token.starts_with("-L") {
      return Err(anyhow!("additionalArgs cannot include -L"));
    }
    if token == "-R" || token.starts_with("-R") {
      return Err(anyhow!("additionalArgs cannot include -R"));
    }
    if token == "-D" || token.starts_with("-D") {
      return Err(anyhow!("additionalArgs cannot include -D"));
    }
    if token == "-N" || token.starts_with("-N") {
      return Err(anyhow!("additionalArgs cannot include -N"));
    }
  }

  Ok(args)
}

pub fn validate_ports(config: &TunnelConfig) -> Result<()> {
  validate_port(config.remote_port, "remotePort")?;
  for forward in &config.forwards {
    match forward.forward_type {
      TunnelType::Local => {
        validate_port_opt(forward.local_port, "localPort")?;
        validate_port_opt(forward.remote_dest_port, "remoteDestPort")?;
        if forward.remote_dest_host.as_ref().map(|v| v.trim().is_empty()).unwrap_or(true) {
          return Err(anyhow!("remoteDestHost required for local forward"));
        }
      }
      TunnelType::Remote => {
        validate_port_opt(forward.remote_port, "remotePort")?;
        validate_port_opt(forward.local_dest_port, "localDestPort")?;
        if forward.local_dest_host.as_ref().map(|v| v.trim().is_empty()).unwrap_or(true) {
          return Err(anyhow!("localDestHost required for remote forward"));
        }
      }
      TunnelType::Dynamic => {
        validate_port_opt(forward.local_port, "localPort")?;
      }
    }
  }
  Ok(())
}

fn validate_port(port: u16, label: &str) -> Result<()> {
  if port == 0 {
    return Err(anyhow!("{label} must be between 1 and 65535"));
  }
  Ok(())
}

fn validate_port_opt(port: Option<u16>, label: &str) -> Result<()> {
  match port {
    Some(value) => validate_port(value, label),
    None => Err(anyhow!("{label} required"))
  }
}

pub fn validate_config(config: &TunnelConfig) -> Result<()> {
  if config.name.trim().is_empty() {
    return Err(anyhow!("name is required"));
  }
  if config.remote_host.trim().is_empty() {
    return Err(anyhow!("remoteHost is required"));
  }

  match config.local_bind_mode {
    LocalBindMode::Ip => {
      if config.local_bind_ip.as_ref().map(|v| v.trim().is_empty()).unwrap_or(true) {
        return Err(anyhow!("localBindIP required for ip bind mode"));
      }
    }
    LocalBindMode::Interface => {
      if config.local_bind_interface.as_ref().map(|v| v.trim().is_empty()).unwrap_or(true) {
        return Err(anyhow!("localBindInterface required for interface bind mode"));
      }
    }
    _ => {}
  }

  if config.forwards.is_empty() {
    return Err(anyhow!("at least one forward rule is required"));
  }

  validate_ports(config)?;

  if let Some(raw) = &config.additional_args {
    parse_additional_args(raw)?;
  }

  ensure_no_duplicate_local_binds(config)?;

  Ok(())
}

fn ensure_no_duplicate_local_binds(config: &TunnelConfig) -> Result<()> {
  use std::collections::HashSet;

  let mut seen: HashSet<String> = HashSet::new();
  let bind_key = match config.local_bind_mode {
    LocalBindMode::Loopback => "127.0.0.1".to_string(),
    LocalBindMode::All => "0.0.0.0".to_string(),
    LocalBindMode::Ip => config.local_bind_ip.clone().unwrap_or_default(),
    LocalBindMode::Interface => format!("interface:{}", config.local_bind_interface.clone().unwrap_or_default())
  };

  for forward in &config.forwards {
    match forward.forward_type {
      TunnelType::Local | TunnelType::Dynamic => {
        let local_port = forward.local_port.context("localPort required for bind check")?;
        let key = format!("{bind_key}:{local_port}");
        if seen.contains(&key) {
          return Err(anyhow!("duplicate local bind for {key}"));
        }
        seen.insert(key);
      }
      TunnelType::Remote => {}
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::models::{AdvancedOptions, ForwardRule, LocalBindMode, TunnelConfig, TunnelType};

  fn base_config() -> TunnelConfig {
    TunnelConfig {
      id: "test".to_string(),
      name: "Test".to_string(),
      tunnel_type: TunnelType::Local,
      ssh_user: Some("user".to_string()),
      remote_host: "example.com".to_string(),
      remote_port: 22,
      identity_files: None,
      proxy_jump: None,
      local_bind_mode: LocalBindMode::Loopback,
      local_bind_ip: None,
      local_bind_interface: None,
      remote_bind_ip: None,
      forwards: Vec::new(),
      auto_start: false,
      advanced_options: AdvancedOptions::default(),
      additional_args: None
    }
  }

  #[test]
  fn builds_local_forward_args() {
    let mut config = base_config();
    config.forwards = vec![ForwardRule {
      id: "f1".to_string(),
      forward_type: TunnelType::Local,
      local_port: Some(8080),
      remote_port: None,
      remote_dest_host: Some("10.0.0.1".to_string()),
      remote_dest_port: Some(80),
      local_dest_host: None,
      local_dest_port: None
    }];

    let args = build_ssh_args(&config, "127.0.0.1", false).unwrap();
    assert!(args.contains(&"-L".to_string()));
    assert!(args.contains(&"127.0.0.1:8080:10.0.0.1:80".to_string()));
    assert!(args.contains(&"-N".to_string()));
  }

  #[test]
  fn builds_remote_forward_args() {
    let mut config = base_config();
    config.forwards = vec![ForwardRule {
      id: "f1".to_string(),
      forward_type: TunnelType::Remote,
      local_port: None,
      remote_port: Some(9090),
      remote_dest_host: None,
      remote_dest_port: None,
      local_dest_host: Some("127.0.0.1".to_string()),
      local_dest_port: Some(3000)
    }];

    let args = build_ssh_args(&config, "127.0.0.1", false).unwrap();
    assert!(args.contains(&"-R".to_string()));
    assert!(args.contains(&"127.0.0.1:9090:127.0.0.1:3000".to_string()));
  }

  #[test]
  fn builds_dynamic_forward_args() {
    let mut config = base_config();
    config.forwards = vec![ForwardRule {
      id: "f1".to_string(),
      forward_type: TunnelType::Dynamic,
      local_port: Some(1080),
      remote_port: None,
      remote_dest_host: None,
      remote_dest_port: None,
      local_dest_host: None,
      local_dest_port: None
    }];

    let args = build_ssh_args(&config, "0.0.0.0", false).unwrap();
    assert!(args.contains(&"-D".to_string()));
    assert!(args.contains(&"0.0.0.0:1080".to_string()));
  }

  #[test]
  fn resolves_bind_ip_mode() {
    let mut config = base_config();
    config.local_bind_mode = LocalBindMode::Ip;
    config.local_bind_ip = Some("192.168.1.10".to_string());
    let resolved = resolve_local_bind(&config).unwrap();
    assert_eq!(resolved.local_bind_addr, "192.168.1.10");
  }

  #[test]
  fn rejects_additional_args_with_forward_flags() {
    let result = parse_additional_args("-L 8080:example.com:80");
    assert!(result.is_err());
  }
}
