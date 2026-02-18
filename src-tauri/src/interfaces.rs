use std::collections::HashMap;

use if_addrs::IfAddr;

use crate::models::InterfaceInfo;

pub fn list_interfaces() -> Vec<InterfaceInfo> {
  let mut map: HashMap<String, Vec<String>> = HashMap::new();
  if let Ok(addrs) = if_addrs::get_if_addrs() {
    for iface in addrs {
      if let IfAddr::V4(v4) = iface.addr {
        map.entry(iface.name.clone())
          .or_default()
          .push(v4.ip.to_string());
      }
    }
  }
  let mut items: Vec<InterfaceInfo> = map
    .into_iter()
    .map(|(name, mut ipv4s)| {
      ipv4s.sort();
      InterfaceInfo { name, ipv4s }
    })
    .collect();
  items.sort_by(|a, b| a.name.cmp(&b.name));
  items
}

pub fn resolve_interface_ipv4(name: &str) -> Option<String> {
  if let Ok(addrs) = if_addrs::get_if_addrs() {
    for iface in addrs {
      if iface.name == name {
        if let IfAddr::V4(v4) = iface.addr {
          return Some(v4.ip.to_string());
        }
      }
    }
  }
  None
}
