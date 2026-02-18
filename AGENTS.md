# Shafts Agent Notes

## Run
- `npm install`
- `npm run tauri dev`

## Build
- `npm run tauri build`

## Layout
- `src/`: React + TypeScript UI (Vite)
- `src-tauri/`: Rust backend + Tauri config
- `src-tauri/src/`: backend modules (commands, supervisor, ssh builder, storage)

## Conventions
- Backend emits events via Tauri event system: `tunnel_status_changed`, `tunnel_log_line`, `interfaces_changed`.
- Commands live in Rust `src-tauri/src/commands.rs` and are exposed via `invoke`.
- SSH is always executed via `std::process::Command` with argv tokens.

## Config + Logs
- Tunnel configs persist at `~/Library/Application Support/shafts/tunnels.json`.
- Runtime logs are kept in-memory (ring buffer per tunnel, last 2000 lines).
