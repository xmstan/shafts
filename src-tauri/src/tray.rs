use anyhow::Result;
use tauri::{AppHandle, Wry};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;

use crate::commands;
use crate::models::TunnelStatus;
use crate::state::SharedState;

const ITEM_OPEN_APP: &str = "open_app";
const ITEM_QUIT: &str = "quit";
const ITEM_START_ALL: &str = "start_all";
const ITEM_STOP_ALL: &str = "stop_all";

pub fn init_tray(app: &AppHandle<Wry>, state: SharedState) -> Result<()> {
  let menu = build_tray_menu(app, &state)?;
  let icon = Image::from_bytes(include_bytes!("../icons/tray.png"))?;
  let state_for_menu = state.clone();

  let tray = TrayIconBuilder::<Wry>::with_id("main")
    .icon(icon)
    .menu(&menu)
    .on_menu_event(move |app, event| {
      let id = event.id().as_ref();
      if id == ITEM_OPEN_APP {
        #[cfg(target_os = "macos")]
        crate::macos_quit::open_window(app);
        #[cfg(not(target_os = "macos"))]
        if let Some(window) = app.get_webview_window("main") {
          let _ = window.show();
          let _ = window.set_focus();
        }
        return;
      }
      if id == ITEM_QUIT {
        app.exit(0);
        return;
      }
      if id == ITEM_START_ALL {
        commands::start_all(app, &state_for_menu).ok();
        return;
      }
      if id == ITEM_STOP_ALL {
        commands::stop_all(app, &state_for_menu).ok();
        return;
      }
      if let Some(id) = id.strip_prefix("tunnel:start:") {
        commands::start_tunnel(app, &state_for_menu, id, None).ok();
        return;
      }
      if let Some(id) = id.strip_prefix("tunnel:stop:") {
        commands::stop_tunnel(app, &state_for_menu, id).ok();
        return;
      }
    })
    .build(app)?;

  let mut guard = state.tray.lock().unwrap();
  *guard = Some(tray);
  Ok(())
}

pub fn refresh_tray(app: &AppHandle<Wry>, state: &SharedState) -> Result<()> {
  let menu = build_tray_menu(app, state)?;
  let guard = state.tray.lock().unwrap();
  if let Some(tray) = guard.as_ref() {
    tray.set_menu(Some(menu))?;
  }
  Ok(())
}

fn build_tray_menu(app: &AppHandle<Wry>, state: &SharedState) -> Result<Menu<Wry>> {
  let menu = Menu::new(app)?;

  let configs = commands::list_tunnels(state);
  for config in configs {
    let runtime = commands::get_runtime_state(state, &config.id);
    let status_label = format!("{} ({})", config.name, runtime.status);
    let action_label = if runtime.status == TunnelStatus::Running { "Stop" } else { "Start" };
    let action_id = if runtime.status == TunnelStatus::Running {
      format!("tunnel:stop:{}", config.id)
    } else {
      format!("tunnel:start:{}", config.id)
    };
    let item = MenuItemBuilder::new(format!("{} - {}", action_label, status_label))
      .id(action_id)
      .enabled(true)
      .build(app)?;
    menu.append(&item)?;
  }

  if !commands::list_tunnels(state).is_empty() {
    menu.append(&PredefinedMenuItem::separator(app)?)?;
  }

  let start_all = MenuItemBuilder::new("Start All")
    .id(ITEM_START_ALL)
    .enabled(true)
    .build(app)?;
  let stop_all = MenuItemBuilder::new("Stop All")
    .id(ITEM_STOP_ALL)
    .enabled(true)
    .build(app)?;
  let open_app = MenuItemBuilder::new("Open App")
    .id(ITEM_OPEN_APP)
    .enabled(true)
    .build(app)?;
  let quit = MenuItemBuilder::new("Quit")
    .id(ITEM_QUIT)
    .enabled(true)
    .build(app)?;

  menu.append(&start_all)?;
  menu.append(&stop_all)?;
  menu.append(&PredefinedMenuItem::separator(app)?)?;
  menu.append(&open_app)?;
  menu.append(&quit)?;

  Ok(menu)
}
