# Shafts — Product Requirements Document (PRD)

Version: 1.0  
Status: Draft  
Platform: macOS (Universal: Apple Silicon + Intel)  
Distribution: Outside Mac App Store (Signed + Notarized)  

---

# 1. Overview

## 1.1 Product Summary

**Shafts** is a macOS-native SSH tunnel manager designed for developers and technical users who need a clean, reliable way to create, monitor, and control SSH tunnels.

It simplifies SSH port forwarding and dynamic proxy configuration while maintaining full power for advanced users.

Shafts runs primarily as a menu bar application and provides:

- One-click tunnel start/stop
- Visual tunnel status
- Secure local/remote forwarding
- SOCKS proxy mode
- Auto-reconnect
- Interface binding
- Signed & notarized distribution

---

# 2. Problem Statement

Developers regularly use SSH tunnels for:

- Accessing remote databases
- Connecting to internal services
- Exposing local dev environments
- Secure browsing via SOCKS proxy

Existing solutions are:

- CLI-only and cumbersome
- Overly complex
- Poorly designed for macOS
- Not reliable for persistent background usage

Shafts aims to provide:

- Simplicity without sacrificing control
- macOS-native UX
- Reliable process supervision
- Clean distribution (no Gatekeeper warnings)

---

# 3. Goals

## 3.1 Primary Goals

- Enable easy configuration of SSH tunnels
- Provide menu bar control
- Display real-time tunnel state
- Support universal macOS build
- Signed + notarized distribution

## 3.2 Non-Goals (v1)

- Windows/Linux support
- Cloud sync
- Team collaboration
- Built-in VPN/TUN mode
- SSH key management UI
- Password storage

---

# 4. Target Users

- Software developers
- DevOps engineers
- Security engineers
- Technical consultants
- Advanced macOS users

---

# 5. Core Features

---

# 5.1 Tunnel Types

Instead of exposing SSH terminology directly, UI should use human language.

| User-Friendly Label | SSH Equivalent |
|--------------------|----------------|
| Access remote service locally | Local forward (-L) |
| Expose local service to server | Remote forward (-R) |
| Use server as secure proxy | Dynamic (-D / SOCKS) |

---

# 5.2 Tunnel Configuration

Each tunnel includes:

- Name
- Remote host
- SSH port
- SSH user
- Identity file(s)
- ProxyJump (optional)
- Forward rules
- Bind configuration
- Advanced SSH options
- Auto-start toggle

---

# 5.3 Forward Rules

### Local Forward
Open on my Mac → connect to on server

### Remote Forward
Open on server → forward to on my Mac

### Dynamic (SOCKS)
Create local proxy port

Validation:
- Ports 1–65535
- No duplicate bind/port combinations
- Required fields per tunnel type

---

# 5.4 Runtime Behavior

States:

- stopped
- starting
- running
- reconnecting
- error

Auto-reconnect behavior:
- Exponential backoff: 1s → 2s → 5s → 10s → 30s → max 60s
- Reset after successful connection

---

# 5.5 Menu Bar (Primary UX)

Tray must show:

- Tunnel list
- Status indicator
- Start/Stop per tunnel
- Start All
- Stop All
- Open App
- Quit

Status indicators:

| State | Indicator |
|--------|-----------|
| Running | Green / active |
| Stopped | Gray |
| Error | Red |
| Reconnecting | Yellow |

---

# 5.6 Logs

- Live streaming of stdout/stderr
- Ring buffer (2000 lines)
- Clear logs button
- Per-tunnel log view

---

# 5.7 Interface Binding

User can bind tunnel to:

- 127.0.0.1
- 0.0.0.0
- Specific IP
- Specific interface (e.g., en0)

If interface IP changes:
- Emit warning
- Optional auto-restart

---

# 5.8 Advanced Options

- Compression toggle
- ServerAliveInterval
- ServerAliveCountMax
- ConnectTimeout
- ExitOnForwardFailure
- Auto-reconnect
- Additional raw SSH args (validated)

---

# 6. Architecture

## 6.1 Stack

- Tauri v2
- Rust backend
- React + TypeScript frontend
- macOS only (v1)

## 6.2 Backend Responsibilities

- Process management
- SSH command construction
- Event emission
- State machine
- Log streaming
- Network interface polling

## 6.3 SSH Execution Rules

Always include:
- -N
- -o ExitOnForwardFailure=yes

Support:
- -L
- -R
- -D
- -i
- -J

Never execute via shell string.
Always use argument arrays.

---

# 7. Security

- Do not store private keys
- Do not store passwords
- Rely on ssh-agent
- Do not elevate privileges
- Validate additional arguments

---

# 8. Distribution

## 8.1 Build

- Universal build (aarch64 + x86_64)
- `--target universal-apple-darwin`

## 8.2 Signing

- Developer ID Application certificate
- Code signed during build

## 8.3 Notarization

- App Store Connect API key
- Automated via Tauri
- Stapled before distribution

## 8.4 Verification

- `spctl -a -vv Shafts.app`
- `stapler validate`

---

# 9. Performance Requirements

- Startup < 2s
- Status updates < 1s
- Memory < 100MB
- Stable under 20+ tunnels

---

# 10. Error Handling

Surface actionable messages for:

- Port already in use
- Auth failure
- Host unreachable
- DNS failure
- Forwarding blocked
- SSH binary missing
- Interface missing

---

# 11. Acceptance Criteria (v1)

- Create local forward tunnel
- Start/stop via tray
- Auto-reconnect works
- Logs stream live
- Universal build runs on Intel + Apple Silicon
- Signed and notarized DMG installs without warnings

---

# 12. Future Roadmap (v2+)

- TUN/VPN mode
- Config templates
- SSH config parsing
- Import from ~/.ssh/config
- Automatic proxy toggle
- CI/CD distribution pipeline
- Homebrew formula

---

# 13. Branding

App Name: Shafts  
Positioning: Precision SSH routing for macOS  
Tone: Technical, minimal, engineered  

Icon: Minimal geometric shaft / port design  
Style: Apple-native, restrained, clean  

---

# 14. Risks

- SSH edge cases across server configurations
- macOS notarization changes
- Gatekeeper policy updates
- Complex user networking environments

