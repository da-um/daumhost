export type ThemeName = 'plum' | 'cream' | 'teal';

export interface SshConfig {
  target: string;
  port: string;
  via: string;
}

export interface RelayConfig {
  enabled: boolean;
  url: string;
  token: string;
}

export interface WorkspaceEntry {
  name: string;
  path: string;
  env: Record<string, string>;
}

export interface ShellRule {
  command: string;
  cwd: string;
}

export interface ShellConfig {
  enabled: boolean;
  yolo: boolean;
  rules: ShellRule[];
}

export interface AppConfig {
  device_id?: string | null;
  ssh: SshConfig;
  relay: RelayConfig;
  workspaces: WorkspaceEntry[];
  parallel: number;
  paused: boolean;
  manage: 'off' | 'ask' | 'allow';
  shell: ShellConfig;
  clipboard: boolean;
  theme: ThemeName;
  autostart: boolean;
  shortcut: boolean;
  auto_update: boolean;
  rest: boolean;
}

export interface TunnelState {
  state: string;
  since?: number | null;
  error?: string | null;
  port?: number | null;
  via?: boolean;
}

export interface RunningJob {
  id: string;
  workspace: string;
  preset: string;
  startedAt: number;
  bytesIn?: number;
  lastLine?: string;
}

export interface QueuedJob {
  id: string;
  workspace: string;
  preset: string;
  queuedAt: number;
  position: number;
}

export interface JobHistoryItem {
  id: string;
  workspace: string;
  preset: string;
  ok: boolean;
  code: number;
  ms: number;
  at: number;
  files: number;
  error?: string | null;
}

export interface PendingShellApproval {
  id: string;
  command: string;
  cwd: string;
  workspace?: string | null;
  reason?: string | null;
  at: number;
}

export interface PendingManageApproval {
  id: string;
  action: string;
  name?: string | null;
  path?: string | null;
  at: number;
}

export interface EnvFieldSpec {
  key: string;
  label?: string | null;
  secret?: boolean;
  optional?: boolean;
}

export interface WorkspaceView {
  name: string;
  error?: string | null;
  fields: EnvFieldSpec[];
  presets: Array<{ name: string; description: string }>;
  missing: string[];
}

export interface MachineHistory {
  t: number;
  cpu: number[];
  mem: number[];
  gpu?: number[] | null;
  cpu_name: string;
  cores: number;
  mem_total: number;
  gpu_name?: string | null;
}

export interface ShelfFile {
  rel: string;
  url: string;
  abs: string;
  size: number;
  kind: 'image' | 'video' | 'text' | 'other';
}

export interface ShelfGroup {
  name: string;
  at: number;
  ms?: number | null;
  what: string;
  files: ShelfFile[];
}

export interface DeviceDescriptor {
  id: string;
  name: string;
  platform: string;
  role: string;
  protocol: number;
  features: string[];
  transport_kind: string;
  online: boolean;
  last_seen_ms: number;
}

export interface SessionInfo {
  id: string;
  kind: string;
  peer_device?: string | null;
  transport: string;
  started_ms: number;
}

export interface FeedLine {
  seq: number;
  at: number;
  kind: string;
  text: string;
}

export interface DaemonUiState {
  tunnel: TunnelState;
  running: RunningJob[];
  queued: QueuedJob[];
  parallel: number;
  manage: {
    mode: 'off' | 'ask' | 'allow';
    pending: PendingManageApproval | null;
    behind: number;
  };
  jobs: JobHistoryItem[];
  today: { done: number; failed: number };
  workerError: string | null;
  config: AppConfig;
  workspaces: WorkspaceView[];
  shell: {
    mode: string;
    admin: boolean;
    workspaces: string[];
    pending: PendingShellApproval | null;
    behind: number;
    rules: ShellRule[];
  };
  elevate: { on: boolean; admin: boolean };
  missing: string[];
  autostart: boolean;
  shortcut: boolean;
  canShortcut: boolean;
  platform: string;
  deviceId: string;
  devices: DeviceDescriptor[];
  sessions: SessionInfo[];
  machine: MachineHistory;
  shelf: ShelfGroup[];
  update: { state: string; at: number | null; message: string };
  version: { name: string; kind: string };
  autoUpdate: boolean;
  clipboard: { on: boolean; last: unknown; going: unknown; waiting: unknown };
  theme: ThemeName;
  paths: { log: string };
  boot: string;
}
