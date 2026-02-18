//! Intercepts applicationShouldTerminate: (dock right-click Quit) so the app
//! can show a confirmation dialog when tunnels are running.
//!
//! tao (the windowing library used by Tauri) implements applicationWillTerminate:
//! but not applicationShouldTerminate:, so dock quit bypasses RunEvent::ExitRequested.
//! We add the missing method to TaoAppDelegateParent at runtime via class_addMethod.
//!
//! We avoid toggling activation policy and do not manipulate the dock icon.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::commands;
use crate::state::SharedState;

const NS_TERMINATE_NOW: usize = 1;
const NS_TERMINATE_LATER: usize = 2;

static CONTEXT: OnceLock<(SharedState, AppHandle<Wry>)> = OnceLock::new();

#[link(name = "objc")]
extern "C" {
  fn objc_getClass(name: *const i8) -> *mut c_void;
  fn sel_registerName(name: *const i8) -> *const c_void;
  fn class_addMethod(
    cls: *mut c_void,
    name: *const c_void,
    imp: *mut c_void,
    types: *const i8,
  ) -> bool;
  fn objc_msgSend(receiver: *mut c_void, op: *const c_void, ...) -> *mut c_void;
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct QuitRequestedPayload {
  running_count: usize,
}

/// ObjC delegate method: - (NSApplicationTerminateReply)applicationShouldTerminate:(id)sender
/// Type encoding: "Q@:@" — NSUInteger return, id self, SEL _cmd, id sender
unsafe extern "C" fn app_should_terminate(
  _self: *mut c_void,
  _cmd: *const c_void,
  _sender: *mut c_void,
) -> usize {
  let Some((state, app)) = CONTEXT.get() else {
    return NS_TERMINATE_NOW;
  };

  if !commands::get_stop_on_quit(state) {
    return NS_TERMINATE_NOW;
  }

  let running_count = commands::count_running_tunnels(state);
  if running_count == 0 {
    return NS_TERMINATE_NOW;
  }

  state.dock_quit_pending.store(true, Ordering::SeqCst);

  if let Some(window) = app.get_webview_window("main") {
    if !window.is_visible().unwrap_or(false) {
      let _ = window.show();
    }
    let _ = window.set_focus();
    let _ = window.emit("quit_requested", QuitRequestedPayload { running_count });
  } else {
    // No window available; stop tunnels and proceed immediately.
    commands::stop_all(app, state).ok();
    state.dock_quit_pending.store(false, Ordering::SeqCst);
    return NS_TERMINATE_NOW;
  }

  NS_TERMINATE_LATER
}

/// Add applicationShouldTerminate: to TaoAppDelegateParent.
/// Call once from app setup, after tao has registered the class.
pub fn install(state: SharedState, app: AppHandle<Wry>) {
  let _ = CONTEXT.set((state, app));
  unsafe {
    let cls = objc_getClass(b"TaoAppDelegateParent\0".as_ptr() as *const i8);
    if cls.is_null() {
      return;
    }
    let sel = sel_registerName(b"applicationShouldTerminate:\0".as_ptr() as *const i8);
    let enc = b"Q@:@\0".as_ptr() as *const i8;
    class_addMethod(cls, sel, app_should_terminate as *mut c_void, enc);
  }
}

/// Show and focus the main window.
pub fn open_window(app: &AppHandle<Wry>) {
  let app_clone = app.clone();
  let _ = app.run_on_main_thread(move || {
    if let Some(window) = app_clone.get_webview_window("main") {
      let _ = window.show();
      let _ = window.set_focus();
    }
  });
}

/// Call [NSApp replyToApplicationShouldTerminate:YES] to complete a pending dock quit.
pub fn reply_to_terminate() {
  unsafe {
    let Some(nsapp) = get_nsapp() else { return };
    let sel = sel_registerName(b"replyToApplicationShouldTerminate:\0".as_ptr() as *const i8);
    objc_msgSend(nsapp, sel, 1u32);
  }
}

/// Call [NSApp replyToApplicationShouldTerminate:NO] to cancel a pending dock quit.
/// Resets dock_quit_pending so subsequent dock quits work correctly.
pub fn cancel_terminate(state: &SharedState) {
  if !state.dock_quit_pending.load(Ordering::SeqCst) {
    return;
  }
  state.dock_quit_pending.store(false, Ordering::SeqCst);
  unsafe {
    let Some(nsapp) = get_nsapp() else { return };
    let sel = sel_registerName(b"replyToApplicationShouldTerminate:\0".as_ptr() as *const i8);
    objc_msgSend(nsapp, sel, 0u32);
  }
}


unsafe fn get_nsapp() -> Option<*mut c_void> {
  let cls = objc_getClass(b"NSApplication\0".as_ptr() as *const i8);
  if cls.is_null() {
    return None;
  }
  let shared_sel = sel_registerName(b"sharedApplication\0".as_ptr() as *const i8);
  let app = objc_msgSend(cls, shared_sel);
  if app.is_null() { None } else { Some(app) }
}
