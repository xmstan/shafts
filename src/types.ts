export type TunnelType = 'local' | 'remote' | 'dynamic';
export type LocalBindMode = 'loopback' | 'all' | 'ip' | 'interface';

export interface ForwardRule {
  id: string;
  type: TunnelType;
  localPort?: number;
  remotePort?: number;
  remoteDestHost?: string;
  remoteDestPort?: number;
  localDestHost?: string;
  localDestPort?: number;
}

export interface AdvancedOptions {
  compression: boolean;
  serverAliveInterval?: number;
  serverAliveCountMax?: number;
  connectTimeout?: number;
  exitOnForwardFailure: boolean;
  autoReconnect: boolean;
  reconnectBackoffMaxSeconds?: number;
}

export interface TunnelConfig {
  id: string;
  name: string;
  type: TunnelType;
  sshUser?: string;
  remoteHost: string;
  remotePort: number;
  identityFiles?: string[];
  proxyJump?: string;
  localBindMode: LocalBindMode;
  localBindIP?: string;
  localBindInterface?: string;
  remoteBindIP?: string;
  forwards: ForwardRule[];
  autoStart: boolean;
  advancedOptions: AdvancedOptions;
  additionalArgs?: string;
}

export interface TunnelRuntime {
  status: 'stopped' | 'starting' | 'running' | 'error' | 'reconnecting';
  pid?: number;
  lastError?: string;
  reconnectAttempts: number;
  startedAt?: number;
}

export interface InterfaceInfo {
  name: string;
  ipv4s: string[];
}

export interface TunnelStatusChangedEvent {
  tunnelId: string;
  status: TunnelRuntime['status'];
  error?: string;
  pid?: number;
}

export interface TunnelLogLineEvent {
  tunnelId: string;
  stream: 'stdout' | 'stderr';
  line: string;
  ts: number;
}

export interface InterfacesChangedEvent {
  interfaces: InterfaceInfo[];
}
