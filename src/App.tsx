import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { listen } from '@tauri-apps/api/event';

import './styles.css';
import {
  AdvancedOptions,
  ForwardRule,
  InterfaceInfo,
  InterfacesChangedEvent,
  LocalBindMode,
  TunnelConfig,
  TunnelLogLineEvent,
  TunnelRuntime,
  TunnelStatusChangedEvent,
  TunnelType
} from './types';

const DEFAULT_ADVANCED: AdvancedOptions = {
  compression: false,
  exitOnForwardFailure: true,
  autoReconnect: true,
  reconnectBackoffMaxSeconds: 60
};

const makeId = () => {
  if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) {
    return crypto.randomUUID();
  }
  return `id-${Date.now()}-${Math.random().toString(16).slice(2)}`;
};

const createForward = (type: TunnelType): ForwardRule => {
  if (type === 'local') {
    return {
      id: makeId(),
      type,
      localPort: 8080,
      remoteDestHost: '127.0.0.1',
      remoteDestPort: 80
    };
  }
  if (type === 'remote') {
    return {
      id: makeId(),
      type,
      remotePort: 9090,
      localDestHost: '127.0.0.1',
      localDestPort: 3000
    };
  }
  return {
    id: makeId(),
    type,
    localPort: 1080
  };
};

const createEmptyConfig = (): TunnelConfig => ({
  id: '',
  name: 'New Tunnel',
  type: 'local',
  sshUser: '',
  remoteHost: '',
  remotePort: 22,
  identityFiles: [],
  proxyJump: '',
  localBindMode: 'loopback',
  localBindIP: '',
  localBindInterface: '',
  remoteBindIP: '',
  forwards: [createForward('local')],
  autoStart: false,
  advancedOptions: { ...DEFAULT_ADVANCED },
  additionalArgs: ''
});

const statusPillClass = (status: TunnelRuntime['status']) => {
  if (status === 'running') return 'status-pill running';
  if (status === 'error') return 'status-pill error';
  if (status === 'reconnecting' || status === 'starting') return 'status-pill reconnecting';
  return 'status-pill';
};

const statusLabel = (status: TunnelRuntime['status']) => {
  if (status === 'starting' || status === 'reconnecting') return 'connecting';
  return status;
};

const formatRemote = (tunnel: TunnelConfig) => {
  const user = tunnel.sshUser ? `${tunnel.sshUser}@` : '';
  const port = tunnel.remotePort && tunnel.remotePort !== 22 ? `:${tunnel.remotePort}` : '';
  return `${user}${tunnel.remoteHost}${port}`;
};

const formatTypeLabel = (type: TunnelType) => {
  if (type === 'local') return 'LOCAL';
  if (type === 'remote') return 'REMOTE';
  return 'PROXY';
};

const formatTypeTooltip = (type: TunnelType) => {
  if (type === 'local') return 'Accessing remote server ports locally';
  if (type === 'remote') return 'Remote server accesses local ports';
  return 'Internet traffic is routed via remote server';
};

const formatForwards = (tunnel: TunnelConfig) => {
  if (!tunnel.forwards || tunnel.forwards.length === 0) return '-';
  return tunnel.forwards
    .map((forward) => {
      if (forward.type === 'local') {
        const from = forward.remoteDestPort ?? '?';
        const to = forward.localPort ?? '?';
        return `${from} -> ${to}`;
      }
      if (forward.type === 'remote') {
        const from = forward.localDestPort ?? '?';
        const to = forward.remotePort ?? '?';
        return `${from} -> ${to}`;
      }
      const to = forward.localPort ?? '?';
      return `${to} -> SOCKS`;
    })
    .join(', ');
};

const forwardSourceHost = (config: TunnelConfig) => {
  if (config.type === 'remote') {
    return config.remoteBindIP?.trim() || '127.0.0.1';
  }
  if (config.localBindMode === 'loopback') return '127.0.0.1';
  if (config.localBindMode === 'all') return '0.0.0.0';
  if (config.localBindMode === 'ip') return config.localBindIP?.trim() || 'Local IP';
  if (config.localBindMode === 'interface') return config.localBindInterface?.trim() || 'Interface';
  return '127.0.0.1';
};

const portValid = (value?: number) => value !== undefined && value >= 1 && value <= 65535;

type PasswordPromptState = {
  tunnelId: string;
  tunnelName: string;
  password: string;
  action: 'start' | 'restart';
};

type DeletePromptState = {
  tunnelId: string;
  tunnelName: string;
  step: 1 | 2;
};

type ImportPromptState = {
  path: string;
  step: 'choose' | 'confirm-overwrite';
};

const logTimestampFormatter = new Intl.DateTimeFormat(undefined, {
  year: 'numeric',
  month: 'short',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit'
});

const formatLogEntry = (ts: number, stream: string, line: string) => {
  const date = new Date(ts);
  const formatted = Number.isNaN(date.getTime()) ? String(ts) : logTimestampFormatter.format(date);
  return `[${formatted}] [${stream}] ${line}`;
};

const formatLogLine = (line: string) => {
  const match = line.match(/^\[(\d+)\]\s+\[([^\]]+)\]\s(.*)$/);
  if (!match) return line;
  const ts = Number(match[1]);
  if (!Number.isFinite(ts)) return line;
  return formatLogEntry(ts, match[2], match[3]);
};

export default function App() {
  const [activeTab, setActiveTab] = useState<'tunnels' | 'logs' | 'settings'>('tunnels');
  const [tunnels, setTunnels] = useState<TunnelConfig[]>([]);
  const [runtimeMap, setRuntimeMap] = useState<Record<string, TunnelRuntime>>({});
  const [interfaces, setInterfaces] = useState<InterfaceInfo[]>([]);
  const [editorOpen, setEditorOpen] = useState(false);
  const [editing, setEditing] = useState<TunnelConfig | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [showBinding, setShowBinding] = useState(false);
  const [selectedLogTunnel, setSelectedLogTunnel] = useState<string>('');
  const [logLines, setLogLines] = useState<string[]>([]);
  const [launchAtLogin, setLaunchAtLogin] = useState(false);
  const [stopOnQuit, setStopOnQuit] = useState(false);
  const [passwordPrompt, setPasswordPrompt] = useState<PasswordPromptState | null>(null);
  const [deletePrompt, setDeletePrompt] = useState<DeletePromptState | null>(null);
  const [importPrompt, setImportPrompt] = useState<ImportPromptState | null>(null);
  const [quitPromptCount, setQuitPromptCount] = useState<number | null>(null);
  const [typeStepComplete, setTypeStepComplete] = useState(true);
  const [globalError, setGlobalError] = useState<string | null>(null);

  const selectedRuntime = runtimeMap[selectedLogTunnel];

  const refreshTunnels = async () => {
    try {
      const list = await invoke<TunnelConfig[]>('list_tunnels');
      setTunnels(list);
      const runtimeEntries = await Promise.all(
        list.map(async (tunnel) => [tunnel.id, await invoke<TunnelRuntime>('get_runtime_state', { id: tunnel.id })])
      );
      const map: Record<string, TunnelRuntime> = {};
      runtimeEntries.forEach(([id, runtime]) => {
        map[id as string] = runtime as TunnelRuntime;
      });
      setRuntimeMap(map);
    } catch (err) {
      console.error('refreshTunnels failed', err);
    }
  };

  const refreshInterfaces = async () => {
    try {
      const list = await invoke<InterfaceInfo[]>('list_network_interfaces');
      setInterfaces(list);
    } catch (err) {
      console.error('refreshInterfaces failed', err);
    }
  };

  const refreshLaunchAtLogin = async () => {
    try {
      const enabled = await invoke<boolean>('get_launch_at_login');
      setLaunchAtLogin(enabled);
    } catch {
      setLaunchAtLogin(false);
    }
  };

  const refreshStopOnQuit = async () => {
    try {
      const enabled = await invoke<boolean>('get_stop_on_quit');
      setStopOnQuit(enabled);
    } catch {
      setStopOnQuit(false);
    }
  };

  useEffect(() => {
    refreshTunnels();
    refreshInterfaces();
    refreshLaunchAtLogin();
    refreshStopOnQuit();

    const unlistenStatus = listen<TunnelStatusChangedEvent>('tunnel_status_changed', (event) => {
      setRuntimeMap((prev) => ({
        ...prev,
        [event.payload.tunnelId]: {
          ...(prev[event.payload.tunnelId] ?? { status: 'stopped', reconnectAttempts: 0 }),
          status: event.payload.status,
          pid: event.payload.pid,
          lastError: event.payload.error
        }
      }));
    });

    const unlistenInterfaces = listen<InterfacesChangedEvent>('interfaces_changed', (event) => {
      setInterfaces(event.payload.interfaces);
    });

    const unlistenQuit = listen<{ runningCount: number }>('quit_requested', (event) => {
      setQuitPromptCount(event.payload.runningCount);
    });

    return () => {
      unlistenStatus.then((fn) => fn());
      unlistenInterfaces.then((fn) => fn());
      unlistenQuit.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const unlistenLog = listen<TunnelLogLineEvent>('tunnel_log_line', (event) => {
      if (event.payload.tunnelId === selectedLogTunnel) {
        setLogLines((prev) => {
          const next = [...prev, formatLogEntry(event.payload.ts, event.payload.stream, event.payload.line)];
          return next.slice(-2000);
        });
      }
    });

    return () => {
      unlistenLog.then((fn) => fn());
    };
  }, [selectedLogTunnel]);

  const openEditor = (config?: TunnelConfig) => {
    setErrors({});
    setShowAdvanced(false);
    setShowBinding(false);
    if (config) {
      const forwards = config.forwards.length > 0 ? config.forwards : [createForward(config.type)];
      setEditing({ ...config, forwards });
      setTypeStepComplete(true);
    } else {
      setEditing(createEmptyConfig());
      setTypeStepComplete(false);
    }
    setEditorOpen(true);
  };

  const closeEditor = () => {
    setEditorOpen(false);
    setEditing(null);
  };

  const updateEditing = (patch: Partial<TunnelConfig>) => {
    if (!editing) return;
    setEditing({ ...editing, ...patch });
  };

  const updateAdvanced = (patch: Partial<AdvancedOptions>) => {
    if (!editing) return;
    setEditing({ ...editing, advancedOptions: { ...editing.advancedOptions, ...patch } });
  };

  const syncForwardType = (type: TunnelType) => {
    if (!editing) return;
    const updated = editing.forwards.length > 0 ? editing.forwards.map(() => createForward(type)) : [createForward(type)];
    setEditing({ ...editing, type, forwards: updated });
    setTypeStepComplete(true);
  };

  const validate = (config: TunnelConfig) => {
    const nextErrors: Record<string, string> = {};
    if (!config.name.trim()) nextErrors.name = 'Name is required.';
    if (!config.remoteHost.trim()) nextErrors.remoteHost = 'Remote host is required.';
    if (!portValid(config.remotePort)) nextErrors.remotePort = 'Remote port must be 1-65535.';
    if (config.localBindMode === 'ip' && !config.localBindIP?.trim()) {
      nextErrors.localBindIP = 'Local bind IP required.';
    }
    if (config.localBindMode === 'interface' && !config.localBindInterface?.trim()) {
      nextErrors.localBindInterface = 'Interface required.';
    }
    if (config.forwards.length === 0) nextErrors.forwards = 'Add at least one forward.';

    config.forwards.forEach((rule, index) => {
      if (config.type === 'local') {
        if (!portValid(rule.localPort)) nextErrors[`localPort-${index}`] = 'Local port required.';
        if (!rule.remoteDestHost?.trim()) nextErrors[`remoteDestHost-${index}`] = 'Remote host required.';
        if (!portValid(rule.remoteDestPort)) nextErrors[`remoteDestPort-${index}`] = 'Remote port required.';
      }
      if (config.type === 'remote') {
        if (!portValid(rule.remotePort)) nextErrors[`remotePort-${index}`] = 'Remote port required.';
        if (!rule.localDestHost?.trim()) nextErrors[`localDestHost-${index}`] = 'Local host required.';
        if (!portValid(rule.localDestPort)) nextErrors[`localDestPort-${index}`] = 'Local port required.';
      }
      if (config.type === 'dynamic') {
        if (!portValid(rule.localPort)) nextErrors[`localPort-${index}`] = 'Local port required.';
      }
    });

    return nextErrors;
  };

  const saveConfig = async () => {
    if (!editing) return;
    const nextErrors = validate(editing);
    if (Object.keys(nextErrors).length > 0) {
      setErrors(nextErrors);
      return;
    }
    try {
      const saved = await invoke<TunnelConfig>('save_tunnel', { config: editing });
      await refreshTunnels();
      closeEditor();
      setSelectedLogTunnel(saved.id);
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const deleteTunnel = async (id: string) => {
    try {
      await invoke('delete_tunnel', { id });
      await refreshTunnels();
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const openDeletePrompt = (tunnel: TunnelConfig) => {
    setDeletePrompt({ tunnelId: tunnel.id, tunnelName: tunnel.name, step: 1 });
  };

  const advanceDeletePrompt = async () => {
    if (!deletePrompt) return;
    if (deletePrompt.step === 1) {
      setDeletePrompt({ ...deletePrompt, step: 2 });
      return;
    }
    const { tunnelId } = deletePrompt;
    setDeletePrompt(null);
    await deleteTunnel(tunnelId);
  };

  const needsPasswordPrompt = (tunnel: TunnelConfig) => (tunnel.identityFiles ?? []).length === 0;

  const openPasswordPrompt = (tunnel: TunnelConfig, action: PasswordPromptState['action']) => {
    setPasswordPrompt({
      tunnelId: tunnel.id,
      tunnelName: tunnel.name,
      password: '',
      action
    });
  };

  const submitPasswordPrompt = async () => {
    if (!passwordPrompt) return;
    const { tunnelId, password, action } = passwordPrompt;
    setPasswordPrompt(null);
    const payload: { id: string; password?: string } = { id: tunnelId };
    if (password) {
      payload.password = password;
    }
    try {
      if (action === 'restart') {
        await invoke('restart_tunnel', payload);
      } else {
        await invoke('start_tunnel', payload);
      }
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const toggleStart = async (id: string) => {
    const status = runtimeMap[id]?.status ?? 'stopped';
    try {
      if (status === 'running' || status === 'reconnecting' || status === 'starting') {
        await invoke('stop_tunnel', { id });
      } else {
        const tunnel = tunnels.find((item) => item.id === id);
        if (tunnel && needsPasswordPrompt(tunnel)) {
          openPasswordPrompt(tunnel, 'start');
          return;
        }
        await invoke('start_tunnel', { id });
      }
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const restartTunnel = async (id: string) => {
    const tunnel = tunnels.find((item) => item.id === id);
    if (tunnel && needsPasswordPrompt(tunnel)) {
      openPasswordPrompt(tunnel, 'restart');
      return;
    }
    try {
      await invoke('restart_tunnel', { id });
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const loadLogs = async (id: string) => {
    if (!id) {
      setSelectedLogTunnel('');
      setLogLines([]);
      return;
    }
    setSelectedLogTunnel(id);
    try {
      const lines = await invoke<string[]>('get_logs', { id, limit: 400 });
      setLogLines(lines.map(formatLogLine));
    } catch (err) {
      console.error('loadLogs failed', err);
    }
  };

  const clearLogs = async () => {
    if (!selectedLogTunnel) return;
    try {
      await invoke('clear_logs', { id: selectedLogTunnel });
    } catch (err) {
      console.error('clearLogs failed', err);
    }
    setLogLines([]);
  };

  const saveExportToFile = async () => {
    try {
      const data = await invoke<string>('export_config');
      const now = new Date();
      const yyyy = now.getFullYear();
      const mm = String(now.getMonth() + 1).padStart(2, '0');
      const dd = String(now.getDate()).padStart(2, '0');
      const path = await save({
        title: 'Save tunnel export',
        defaultPath: `${yyyy}-${mm}-${dd}-shafts-backup.json`,
        filters: [{ name: 'JSON', extensions: ['json'] }]
      });
      if (!path) return;
      await invoke('save_export_file', { path, data });
      alert('Export saved.');
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const importFromFile = async () => {
    const path = await open({
      title: 'Import tunnel export',
      filters: [{ name: 'JSON', extensions: ['json'] }]
    });
    if (!path || Array.isArray(path)) return;
    setImportPrompt({ path, step: 'choose' });
  };

  const runImport = async (path: string, mode: 'merge' | 'replace') => {
    try {
      await invoke('import_config_file', { path, mode });
      await refreshTunnels();
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const toggleLaunchAtLogin = async () => {
    const next = !launchAtLogin;
    try {
      await invoke('set_launch_at_login', { enabled: next });
      setLaunchAtLogin(next);
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const toggleStopOnQuit = async () => {
    const next = !stopOnQuit;
    try {
      await invoke('set_stop_on_quit', { enabled: next });
      setStopOnQuit(next);
    } catch (err) {
      setGlobalError(String(err));
    }
  };

  const sortedInterfaces = useMemo(() => interfaces, [interfaces]);

  return (
    <div className="app-shell">
      <div className="header">
        <div>
          <div className="title">Shafts</div>
          <div className="subtitle">macOS SSH tunnel manager.</div>
        </div>
        <div className="tabs">
          <button className={`tab-button ${activeTab === 'tunnels' ? 'active' : ''}`} onClick={() => setActiveTab('tunnels')}>
            Tunnels
          </button>
          <button className={`tab-button ${activeTab === 'logs' ? 'active' : ''}`} onClick={() => setActiveTab('logs')}>
            Logs
          </button>
          <button className={`tab-button ${activeTab === 'settings' ? 'active' : ''}`} onClick={() => setActiveTab('settings')}>
            Settings
          </button>
        </div>
      </div>

      {globalError && (
        <div className="error-banner">
          <span>{globalError}</span>
          <button className="button ghost" onClick={() => setGlobalError(null)}>Dismiss</button>
        </div>
      )}

      {activeTab === 'tunnels' && (
        <div className="panel">
          <div className="section-header">
            <div>
              <strong>Tunnels</strong>
              <div className="subtitle">Create and control SSH tunnels.</div>
            </div>
            <button className="button" onClick={() => openEditor()}>New Tunnel</button>
          </div>
          <table className="table">
            <thead>
              <tr>
                <th>Name</th>
                <th>Type</th>
                <th>Remote</th>
                <th>Forwards</th>
                <th>Status</th>
                <th>AutoStart</th>
                <th className="actions-header">Actions</th>
              </tr>
            </thead>
            <tbody>
              {tunnels.map((tunnel) => {
                const runtime = runtimeMap[tunnel.id] ?? { status: 'stopped', reconnectAttempts: 0 };
                const isRunning = runtime.status === 'running' || runtime.status === 'starting' || runtime.status === 'reconnecting';
                return (
                  <tr key={tunnel.id}>
                    <td>{tunnel.name}</td>
                    <td>
                      <span className="type-pill" title={formatTypeTooltip(tunnel.type)}>
                        {formatTypeLabel(tunnel.type)}
                      </span>
                    </td>
                    <td>{formatRemote(tunnel)}</td>
                    <td>{formatForwards(tunnel)}</td>
                    <td>
                      <span className={statusPillClass(runtime.status)}>{statusLabel(runtime.status)}</span>
                      {runtime.lastError && <div className="error-text">{runtime.lastError}</div>}
                    </td>
                    <td>
                      <span className={`autostart-indicator ${tunnel.autoStart ? 'on' : 'off'}`}>
                        {tunnel.autoStart ? (
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <path
                              d="M5 12.5l4.2 4.2L19 7"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2.4"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                          </svg>
                        ) : (
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <path
                              d="M7 7l10 10M17 7L7 17"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2.4"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                          </svg>
                        )}
                      </span>
                    </td>
                    <td className="actions-cell">
                      <div className="inline-actions actions-right">
                        <button
                          className={`icon-button ${isRunning ? 'danger' : 'accent'}`}
                          onClick={() => toggleStart(tunnel.id)}
                          title={isRunning ? 'Stop tunnel' : 'Start tunnel'}
                          aria-label={isRunning ? 'Stop tunnel' : 'Start tunnel'}
                        >
                          {isRunning ? (
                            <svg viewBox="0 0 24 24" aria-hidden="true">
                              <rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" />
                            </svg>
                          ) : (
                            <svg viewBox="0 0 24 24" aria-hidden="true">
                              <path d="M8 5l11 7-11 7V5z" fill="currentColor" />
                            </svg>
                          )}
                        </button>
                        <button
                          className="icon-button"
                          onClick={() => restartTunnel(tunnel.id)}
                          title="Restart tunnel"
                          aria-label="Restart tunnel"
                        >
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <path
                              d="M20 7h-4V3"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                            <path
                              d="M20 3v4h-4"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                            <path
                              d="M20 11a8 8 0 0 0-13.66-5.66L4 7"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                            <path
                              d="M4 17h4v4"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                            <path
                              d="M4 21v-4h4"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                            <path
                              d="M4 13a8 8 0 0 0 13.66 5.66L20 17"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                              strokeLinejoin="round"
                            />
                          </svg>
                        </button>
                        <button
                          className="icon-button"
                          onClick={() => openEditor(tunnel)}
                          title="Edit tunnel"
                          aria-label="Edit tunnel"
                        >
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <path
                              d="M12 20h9"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                            />
                            <path
                              d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4 12.5-12.5z"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinejoin="round"
                            />
                          </svg>
                        </button>
                        <button
                          className="icon-button danger"
                          onClick={() => openDeletePrompt(tunnel)}
                          title="Delete tunnel"
                          aria-label="Delete tunnel"
                        >
                          <svg viewBox="0 0 24 24" aria-hidden="true">
                            <path
                              d="M3 6h18"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                            />
                            <path
                              d="M8 6V4h8v2"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                            />
                            <rect
                              x="6"
                              y="6"
                              width="12"
                              height="14"
                              rx="2"
                              fill="none"
                              stroke="currentColor"
                              strokeWidth="2"
                            />
                          </svg>
                        </button>
                      </div>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {activeTab === 'logs' && (
        <div className="panel">
          <div className="section-header">
            <div>
              <strong>Logs</strong>
              <div className="subtitle">Live output from ssh processes.</div>
            </div>
            <div className="inline-actions">
              <select value={selectedLogTunnel} onChange={(e) => loadLogs(e.target.value)}>
                <option value="">Select tunnel</option>
                {tunnels.map((tunnel) => (
                  <option key={tunnel.id} value={tunnel.id}>{tunnel.name}</option>
                ))}
              </select>
              <button className="button ghost" onClick={clearLogs}>Clear</button>
            </div>
          </div>
          <div className="log-area">
            {selectedRuntime?.status && (
              <div className="badge">Status: {statusLabel(selectedRuntime.status)}</div>
            )}
            {logLines.map((line, idx) => (
              <div key={idx}>{line}</div>
            ))}
          </div>
        </div>
      )}

      {activeTab === 'settings' && (
        <div className="panel">
          <div className="section-header">
            <div>
              <strong>Settings</strong>
              <div className="subtitle">System and data controls.</div>
            </div>
          </div>
          <div className="settings-list">
            <div className="settings-row">
              <div>
                <div className="settings-title">Launch at login</div>
                <div className="settings-subtitle">{launchAtLogin ? 'Enabled' : 'Disabled'}</div>
              </div>
              <div className="settings-control">
                <label className="switch">
                  <input type="checkbox" checked={launchAtLogin} onChange={toggleLaunchAtLogin} />
                  <span className="switch-slider" />
                </label>
              </div>
            </div>
            <div className="settings-row">
              <div>
                <div className="settings-title">Stop tunnels on quit</div>
                <div className="settings-subtitle">{stopOnQuit ? 'Enabled' : 'Disabled'}</div>
              </div>
              <div className="settings-control">
                <label className="switch">
                  <input type="checkbox" checked={stopOnQuit} onChange={toggleStopOnQuit} />
                  <span className="switch-slider" />
                </label>
              </div>
            </div>
            <div className="settings-row">
              <div>
                <div className="settings-title">Import / Export</div>
                <div className="settings-subtitle">Manage tunnel backup files.</div>
              </div>
              <div className="settings-control">
                <button className="button secondary" onClick={saveExportToFile}>Export to file</button>
                <button className="button ghost" onClick={importFromFile}>Import from file</button>
              </div>
            </div>
          </div>
        </div>
      )}

      {editorOpen && editing && (
        <div className="modal-backdrop">
          <div className="modal">
            <h3>{editing.id ? 'Edit Tunnel' : 'New Tunnel'}</h3>
            <div className="type-selector">
              <div className="type-selector-title">What are you trying to do?</div>
              <div className="type-tiles">
                <button
                  type="button"
                  className={`type-tile ${editing.type === 'local' ? 'selected' : ''}`}
                  onClick={() => syncForwardType('local')}
                >
                  <div className="type-tile-title">Access a remote service locally</div>
                  <div className="type-tile-desc">Access a remote service as if it were running on your Mac.</div>
                  <div className="type-tile-desc">Example: connect to a remote database on port 5432 through SSH.</div>
                  <details className="type-tile-more">
                    <summary>More info</summary>
                    <div className="type-tile-simple">“I want to open something on the remote server from my laptop.”</div>
                    <div className="type-tile-examples">Examples:</div>
                    <ul className="type-tile-list">
                      <li>Connect to remote PostgreSQL</li>
                      <li>Access internal company API</li>
                      <li>Open admin panel not publicly exposed</li>
                    </ul>
                    <div className="type-tile-advanced">
                      <span className="advanced-hint" title="Local Port Forwarding (-L)">
                        Advanced: Local Port Forwarding (-L)
                      </span>
                    </div>
                  </details>
                </button>
                <button
                  type="button"
                  className={`type-tile ${editing.type === 'remote' ? 'selected' : ''}`}
                  onClick={() => syncForwardType('remote')}
                >
                  <div className="type-tile-title">Expose my local service to the remote server</div>
                  <div className="type-tile-desc">Let the remote server access something running on your Mac.</div>
                  <div className="type-tile-desc">Example: share your local dev server with a remote machine.</div>
                  <details className="type-tile-more">
                    <summary>More info</summary>
                    <div className="type-tile-simple">“I want the server to connect back to my laptop.”</div>
                    <div className="type-tile-examples">Examples:</div>
                    <ul className="type-tile-list">
                      <li>Share local web server</li>
                      <li>Remote debugging</li>
                      <li>CI server accessing local service</li>
                    </ul>
                    <div className="type-tile-advanced">
                      <span className="advanced-hint" title="Remote Port Forwarding (-R)">
                        Advanced: Remote Port Forwarding (-R)
                      </span>
                    </div>
                  </details>
                </button>
                <button
                  type="button"
                  className={`type-tile ${editing.type === 'dynamic' ? 'selected' : ''}`}
                  onClick={() => syncForwardType('dynamic')}
                >
                  <div className="type-tile-title">Use the remote server as a secure proxy</div>
                  <div className="type-tile-desc">Route your internet traffic securely through the remote server.</div>
                  <div className="type-tile-desc">Example: use SSH as a SOCKS proxy.</div>
                  <details className="type-tile-more">
                    <summary>More info</summary>
                    <div className="type-tile-simple">“I want my traffic to go through the server.”</div>
                    <div className="type-tile-examples">Examples:</div>
                    <ul className="type-tile-list">
                      <li>Secure browsing on public WiFi</li>
                      <li>Access region-locked services</li>
                      <li>Testing traffic routing</li>
                    </ul>
                    <div className="type-tile-advanced">
                      <span className="advanced-hint" title="Dynamic Port Forwarding (-D, SOCKS proxy)">
                        Advanced: Dynamic Port Forwarding (-D)
                      </span>
                    </div>
                  </details>
                </button>
              </div>
            </div>

            {!typeStepComplete && (
              <div className="subtitle" style={{ marginTop: 12 }}>
                Select a goal to continue.
              </div>
            )}

            {typeStepComplete && (
              <>
                <div className="editor-section">
                  <div className="section-header">
                    <h4>General</h4>
                  </div>
                  <div className="form-list">
                    <div className="form-row">
                      <div className="form-label">Name</div>
                      <div className="form-control">
                        <input value={editing.name} onChange={(e) => updateEditing({ name: e.target.value })} />
                        {errors.name && <span className="error-text">{errors.name}</span>}
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Remote host + port</div>
                      <div className="form-control">
                        <div className="form-inline">
                          <input
                            className="host-input"
                            placeholder="example.com"
                            autoCapitalize="none"
                            autoCorrect="off"
                            spellCheck={false}
                            value={editing.remoteHost}
                            onChange={(e) => updateEditing({ remoteHost: e.target.value })}
                          />
                          <input
                            className="port-input"
                            type="number"
                            value={editing.remotePort}
                            onChange={(e) => updateEditing({ remotePort: Number(e.target.value) })}
                          />
                        </div>
                        {errors.remoteHost && <span className="error-text">{errors.remoteHost}</span>}
                        {errors.remotePort && <span className="error-text">{errors.remotePort}</span>}
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">SSH User</div>
                      <div className="form-control">
                        <input
                          autoCapitalize="none"
                          autoCorrect="off"
                          spellCheck={false}
                          value={editing.sshUser ?? ''}
                          onChange={(e) => updateEditing({ sshUser: e.target.value })}
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Identity files</div>
                      <div className="form-control">
                        <textarea
                          value={(editing.identityFiles ?? []).join('\n')}
                          onChange={(e) =>
                            updateEditing({
                              identityFiles: e.target.value
                                .split(/\r?\n/)
                                .map((line) => line.trim())
                                .filter(Boolean)
                            })
                          }
                        />
                        <span className="subtitle">
                          If no key files are listed, you will be prompted for a password when starting. The password is used
                          only for the session and is not stored. Key files are recommended.
                        </span>
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Auto start</div>
                      <div className="form-control">
                        <div className="form-inline">
                          <label className="switch">
                            <input
                              type="checkbox"
                              checked={editing.autoStart}
                              onChange={(e) => updateEditing({ autoStart: e.target.checked })}
                            />
                            <span className="switch-slider" />
                          </label>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>

                <div className="editor-section">
                  <div className="section-header">
                    <h4>Forwards</h4>
                  </div>
                  {errors.forwards && <div className="error-text">{errors.forwards}</div>}
                  <div className="form-list">
                    <div className="form-row forward-header">
                      <div className="form-label"></div>
                      <div className="form-control">
                        <div className="forward-row forward-row-head">
                          <span className="forward-col-label">
                            {editing.type === 'local' ? 'Remote Server' : 'Local'}
                          </span>
                          <span className="forward-col-label">
                            {editing.type === 'local' ? 'Remote Port' : 'Local Port'}
                          </span>
                          <span className="forward-col-label"></span>
                          {editing.type !== 'dynamic' && (
                            <>
                              <span className="forward-col-label">
                                {editing.type === 'local' ? 'Local' : 'Remote Server'}
                              </span>
                              <span className="forward-col-label">
                                {editing.type === 'local' ? 'Local Port' : 'Remote Port'}
                              </span>
                            </>
                          )}
                          <span className="forward-col-label"></span>
                        </div>
                      </div>
                    </div>
                    {editing.forwards.map((rule, index) => {
                      const actualIndex = index;
                      const isLocal = editing.type === 'local';
                      const isRemote = editing.type === 'remote';
                      const isDynamic = editing.type === 'dynamic';
                      return (
                        <div className="form-row" key={rule.id}>
                          <div className="form-label">{index === 0 ? 'Forward' : `Forward ${index + 1}`}</div>
                          <div className="form-control">
                            <div className="forward-row">
                              {isDynamic ? (
                                <>
                                  <span className="forward-host" title="Local interface">
                                    {forwardSourceHost(editing)}
                                  </span>
                                  <input
                                    className="port-input"
                                    type="number"
                                    placeholder="Local port"
                                    value={rule.localPort ?? ''}
                                    onChange={(e) => {
                                      const next = [...editing.forwards];
                                      next[actualIndex] = { ...rule, localPort: Number(e.target.value) };
                                      updateEditing({ forwards: next });
                                    }}
                                  />
                                  <span className="forward-dynamic-text">REMOTE SERVER -&gt; INTERNET/INTRANET</span>
                                </>
                              ) : (
                                <>
                                  {isLocal ? (
                                    <input
                                      className="host-input"
                                      placeholder="Remote server"
                                      value={rule.remoteDestHost ?? ''}
                                      onChange={(e) => {
                                        const next = [...editing.forwards];
                                        next[actualIndex] = { ...rule, remoteDestHost: e.target.value };
                                        updateEditing({ forwards: next });
                                      }}
                                    />
                                  ) : (
                                    <input
                                      className="host-input"
                                      placeholder="Local host"
                                      value={rule.localDestHost ?? ''}
                                      onChange={(e) => {
                                        const next = [...editing.forwards];
                                        next[actualIndex] = { ...rule, localDestHost: e.target.value };
                                        updateEditing({ forwards: next });
                                      }}
                                    />
                                  )}
                                  <input
                                    className="port-input"
                                    type="number"
                                    placeholder="From port"
                                    value={isRemote ? rule.localDestPort ?? '' : rule.remoteDestPort ?? ''}
                                    onChange={(e) => {
                                      const next = [...editing.forwards];
                                      if (isRemote) {
                                        next[actualIndex] = { ...rule, localDestPort: Number(e.target.value) };
                                      } else {
                                        next[actualIndex] = { ...rule, remoteDestPort: Number(e.target.value) };
                                      }
                                      updateEditing({ forwards: next });
                                    }}
                                  />
                                  <span className="forward-arrow">→</span>
                                  {isRemote ? (
                                    <span className="forward-host" title="Remote server">
                                      {formatRemote(editing)}
                                    </span>
                                  ) : (
                                    <span className="forward-host" title="Local interface">
                                      {forwardSourceHost(editing)}
                                    </span>
                                  )}
                                  <input
                                    className="port-input"
                                    type="number"
                                    placeholder="Destination port"
                                    value={isLocal ? rule.localPort ?? '' : rule.remotePort ?? ''}
                                    onChange={(e) => {
                                      const next = [...editing.forwards];
                                      if (isLocal) {
                                        next[actualIndex] = { ...rule, localPort: Number(e.target.value) };
                                      } else {
                                        next[actualIndex] = { ...rule, remotePort: Number(e.target.value) };
                                      }
                                      updateEditing({ forwards: next });
                                    }}
                                  />
                                </>
                              )}
                              {index > 0 && (
                                <button
                                  className="icon-button danger forward-remove"
                                  onClick={() => {
                                    const next = editing.forwards.filter((_, idx) => idx !== actualIndex);
                                    updateEditing({ forwards: next });
                                  }}
                                  aria-label="Remove forward"
                                  title="Remove forward"
                                >
                                  <svg viewBox="0 0 24 24" aria-hidden="true">
                                    <path
                                      d="M3 6h18"
                                      fill="none"
                                      stroke="currentColor"
                                      strokeWidth="2"
                                      strokeLinecap="round"
                                    />
                                    <path
                                      d="M8 6V4h8v2"
                                      fill="none"
                                      stroke="currentColor"
                                      strokeWidth="2"
                                      strokeLinecap="round"
                                    />
                                    <rect
                                      x="6"
                                      y="6"
                                      width="12"
                                      height="14"
                                      rx="2"
                                      fill="none"
                                      stroke="currentColor"
                                      strokeWidth="2"
                                    />
                                  </svg>
                                </button>
                              )}
                            </div>
                            {isDynamic && errors[`localPort-${actualIndex}`] && (
                              <div className="error-text">{errors[`localPort-${actualIndex}`]}</div>
                            )}
                            {isLocal && errors[`remoteDestHost-${actualIndex}`] && (
                              <div className="error-text">{errors[`remoteDestHost-${actualIndex}`]}</div>
                            )}
                            {isLocal && errors[`remoteDestPort-${actualIndex}`] && (
                              <div className="error-text">{errors[`remoteDestPort-${actualIndex}`]}</div>
                            )}
                            {isLocal && errors[`localPort-${actualIndex}`] && (
                              <div className="error-text">{errors[`localPort-${actualIndex}`]}</div>
                            )}
                            {isRemote && errors[`localDestHost-${actualIndex}`] && (
                              <div className="error-text">{errors[`localDestHost-${actualIndex}`]}</div>
                            )}
                            {isRemote && errors[`localDestPort-${actualIndex}`] && (
                              <div className="error-text">{errors[`localDestPort-${actualIndex}`]}</div>
                            )}
                            {isRemote && errors[`remotePort-${actualIndex}`] && (
                              <div className="error-text">{errors[`remotePort-${actualIndex}`]}</div>
                            )}
                          </div>
                        </div>
                      );
                    })}
                    <div className="form-row">
                      <div className="form-label"></div>
                      <div className="form-control">
                        <button
                          className="button secondary"
                          onClick={() => updateEditing({ forwards: [...editing.forwards, createForward(editing.type)] })}
                        >
                          Add new forward
                        </button>
                      </div>
                    </div>
                  </div>
                </div>

                <div className="editor-section">
                  <div className="section-head-row">
                    <button
                      type="button"
                      className="section-toggle"
                      onClick={() => setShowBinding((prev) => !prev)}
                      aria-expanded={showBinding}
                    >
                      <span>Adapter Binding</span>
                      <svg viewBox="0 0 24 24" aria-hidden="true" className={showBinding ? 'chevron open' : 'chevron'}>
                        <path
                          d="M6 9l6 6 6-6"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="2"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                    </button>
                  </div>
                  {showBinding && (
                    <div className="form-list section-body">
                    <div className="form-row">
                      <div className="form-label">Local bind mode</div>
                      <div className="form-control">
                        <select
                          value={editing.localBindMode}
                          onChange={(e) => updateEditing({ localBindMode: e.target.value as LocalBindMode })}
                        >
                          <option value="loopback">Loopback (127.0.0.1)</option>
                          <option value="all">All (0.0.0.0)</option>
                          <option value="ip">Specific IP</option>
                          <option value="interface">Interface</option>
                        </select>
                      </div>
                    </div>
                    {editing.localBindMode === 'ip' && (
                      <div className="form-row">
                        <div className="form-label">Local bind IP</div>
                        <div className="form-control">
                          <input
                            value={editing.localBindIP ?? ''}
                            onChange={(e) => updateEditing({ localBindIP: e.target.value })}
                          />
                          {errors.localBindIP && <span className="error-text">{errors.localBindIP}</span>}
                        </div>
                      </div>
                    )}
                    {editing.localBindMode === 'interface' && (
                      <div className="form-row">
                        <div className="form-label">Local bind interface</div>
                        <div className="form-control">
                          <select
                            value={editing.localBindInterface ?? ''}
                            onChange={(e) => updateEditing({ localBindInterface: e.target.value })}
                          >
                            <option value="">Select interface</option>
                            {sortedInterfaces.map((iface) => (
                              <option key={iface.name} value={iface.name}>
                                {iface.name} ({iface.ipv4s.join(', ')})
                              </option>
                            ))}
                          </select>
                          {errors.localBindInterface && <span className="error-text">{errors.localBindInterface}</span>}
                        </div>
                      </div>
                    )}
                    {editing.type === 'remote' && (
                      <div className="form-row">
                        <div className="form-label">Remote bind IP</div>
                        <div className="form-control">
                          <input
                            value={editing.remoteBindIP ?? ''}
                            onChange={(e) => updateEditing({ remoteBindIP: e.target.value })}
                          />
                        </div>
                      </div>
                    )}
                    </div>
                  )}
                </div>

                <div className="editor-section">
                  <div className="section-head-row">
                    <button
                      type="button"
                      className="section-toggle"
                      onClick={() => setShowAdvanced((prev) => !prev)}
                      aria-expanded={showAdvanced}
                    >
                      <span>Advanced</span>
                      <svg viewBox="0 0 24 24" aria-hidden="true" className={showAdvanced ? 'chevron open' : 'chevron'}>
                        <path
                          d="M6 9l6 6 6-6"
                          fill="none"
                          stroke="currentColor"
                          strokeWidth="2"
                          strokeLinecap="round"
                          strokeLinejoin="round"
                        />
                      </svg>
                    </button>
                  </div>
                  {showAdvanced && (
                    <div className="form-list section-body">
                    <div className="form-row">
                      <div className="form-label">ProxyJump</div>
                      <div className="form-control">
                        <input
                          autoCapitalize="none"
                          autoCorrect="off"
                          spellCheck={false}
                          value={editing.proxyJump ?? ''}
                          onChange={(e) => updateEditing({ proxyJump: e.target.value })}
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Compression (-C)</div>
                      <div className="form-control">
                        <label className="switch">
                          <input
                            type="checkbox"
                            checked={editing.advancedOptions.compression}
                            onChange={(e) => updateAdvanced({ compression: e.target.checked })}
                          />
                          <span className="switch-slider" />
                        </label>
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Exit on forward failure</div>
                      <div className="form-control">
                        <label className="switch">
                          <input
                            type="checkbox"
                            checked={editing.advancedOptions.exitOnForwardFailure}
                            onChange={(e) => updateAdvanced({ exitOnForwardFailure: e.target.checked })}
                          />
                          <span className="switch-slider" />
                        </label>
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Auto reconnect</div>
                      <div className="form-control">
                        <label className="switch">
                          <input
                            type="checkbox"
                            checked={editing.advancedOptions.autoReconnect}
                            onChange={(e) => updateAdvanced({ autoReconnect: e.target.checked })}
                          />
                          <span className="switch-slider" />
                        </label>
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">ServerAliveInterval</div>
                      <div className="form-control">
                        <input
                          type="number"
                          value={editing.advancedOptions.serverAliveInterval ?? ''}
                          onChange={(e) => updateAdvanced({ serverAliveInterval: Number(e.target.value) || undefined })}
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">ServerAliveCountMax</div>
                      <div className="form-control">
                        <input
                          type="number"
                          value={editing.advancedOptions.serverAliveCountMax ?? ''}
                          onChange={(e) => updateAdvanced({ serverAliveCountMax: Number(e.target.value) || undefined })}
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">ConnectTimeout</div>
                      <div className="form-control">
                        <input
                          type="number"
                          value={editing.advancedOptions.connectTimeout ?? ''}
                          onChange={(e) => updateAdvanced({ connectTimeout: Number(e.target.value) || undefined })}
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Reconnect backoff max seconds</div>
                      <div className="form-control">
                        <input
                          type="number"
                          value={editing.advancedOptions.reconnectBackoffMaxSeconds ?? ''}
                          onChange={(e) =>
                            updateAdvanced({ reconnectBackoffMaxSeconds: Number(e.target.value) || undefined })
                          }
                        />
                      </div>
                    </div>
                    <div className="form-row">
                      <div className="form-label">Additional args</div>
                      <div className="form-control">
                        <textarea
                          value={editing.additionalArgs ?? ''}
                          onChange={(e) => updateEditing({ additionalArgs: e.target.value })}
                        />
                        <span className="subtitle">Do not include -L/-R/-D/-N here.</span>
                      </div>
                    </div>
                    </div>
                  )}
                </div>
              </>
            )}

            <div className="footer-row">
              <button className="button ghost" onClick={closeEditor}>Cancel</button>
              <button className="button" onClick={saveConfig} disabled={!typeStepComplete}>Save</button>
            </div>
          </div>
        </div>
      )}

      {passwordPrompt && (
        <div className="modal-backdrop">
          <div className="modal" style={{ maxWidth: 520 }}>
            <h3>SSH Password</h3>
            <div className="subtitle">
              No key files are configured for this tunnel. The password will be used only for this session and is not
              stored. Key files are recommended.
            </div>
            <div className="form-grid" style={{ marginTop: 12 }}>
              <div className="field">
                <label>Password for {passwordPrompt.tunnelName}</label>
                <input
                  type="password"
                  value={passwordPrompt.password}
                  autoFocus
                  onChange={(e) => setPasswordPrompt({ ...passwordPrompt, password: e.target.value })}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      submitPasswordPrompt();
                    }
                  }}
                />
                <span className="subtitle">Leave blank to use your SSH agent.</span>
              </div>
            </div>
            <div className="footer-row">
              <button className="button ghost" onClick={() => setPasswordPrompt(null)}>Cancel</button>
              <button className="button" onClick={submitPasswordPrompt}>
                {passwordPrompt.action === 'restart' ? 'Restart' : 'Start'}
              </button>
            </div>
          </div>
        </div>
      )}

      {deletePrompt && (
        <div className="modal-backdrop">
          <div className="modal" style={{ maxWidth: 520 }}>
            <h3>Delete Tunnel</h3>
            {deletePrompt.step === 1 ? (
              <div className="subtitle">
                Delete <strong>{deletePrompt.tunnelName}</strong>? This cannot be undone.
              </div>
            ) : (
              <div className="subtitle">
                This will permanently delete the tunnel configuration for <strong>{deletePrompt.tunnelName}</strong>.
                Are you absolutely sure?
              </div>
            )}
            <div className="footer-row">
              <button className="button ghost" onClick={() => setDeletePrompt(null)}>Cancel</button>
              <button className="button danger" onClick={advanceDeletePrompt}>
                {deletePrompt.step === 1 ? 'Continue' : 'Delete'}
              </button>
            </div>
          </div>
        </div>
      )}

      {importPrompt && (
        <div className="modal-backdrop">
          <div className="modal" style={{ maxWidth: 520 }}>
            <h3>Import Tunnels</h3>
            {importPrompt.step === 'choose' ? (
              <>
                <div className="subtitle">Choose how to import tunnels from the selected file.</div>
                <div className="footer-row">
                  <button className="button ghost" onClick={() => setImportPrompt(null)}>Cancel</button>
                  <button
                    className="button ghost"
                    onClick={async () => {
                      const path = importPrompt.path;
                      setImportPrompt(null);
                      await runImport(path, 'merge');
                    }}
                  >
                    Add to existing
                  </button>
                  <button
                    className="button danger"
                    onClick={() => setImportPrompt({ ...importPrompt, step: 'confirm-overwrite' })}
                  >
                    Overwrite
                  </button>
                </div>
              </>
            ) : (
              <>
                <div className="subtitle">
                  This will stop all running tunnels and replace your current list with the imported file. Continue?
                </div>
                <div className="footer-row">
                  <button className="button ghost" onClick={() => setImportPrompt(null)}>Cancel</button>
                  <button
                    className="button danger"
                    onClick={async () => {
                      const path = importPrompt.path;
                      setImportPrompt(null);
                      await runImport(path, 'replace');
                    }}
                  >
                    Yes, overwrite
                  </button>
                </div>
              </>
            )}
          </div>
        </div>
      )}

      {quitPromptCount !== null && (
        <div className="modal-backdrop">
          <div className="modal" style={{ maxWidth: 520 }}>
            <h3>Quit Shafts?</h3>
            <div className="subtitle">
              {quitPromptCount} tunnel{quitPromptCount === 1 ? '' : 's'} are running and will be stopped.
            </div>
            <div className="footer-row">
              <button
                className="button ghost"
                onClick={async () => {
                  setQuitPromptCount(null);
                  await invoke('cancel_quit');
                }}
              >
                Cancel
              </button>
              <button
                className="button danger"
                onClick={async () => {
                  setQuitPromptCount(null);
                  await invoke('confirm_quit');
                }}
              >
                Quit and stop tunnels
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
