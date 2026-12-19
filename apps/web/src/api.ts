import type { DaemonUiState } from './types';

declare global {
  interface Window {
    __DAUMHOST_LOCAL_TOKEN__?: string;
  }
}

function getLocalToken(): string {
  return window.__DAUMHOST_LOCAL_TOKEN__ ?? '';
}

export async function fetchState(): Promise<DaemonUiState> {
  const res = await fetch('/state', { cache: 'no-store' });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  return res.json();
}

export async function postAction<T = DaemonUiState>(
  path: string,
  body?: unknown,
  sensitive = false
): Promise<T> {
  const headers: Record<string, string> = {
    'x-daumhost': '1'
  };
  if (body !== undefined) {
    headers['content-type'] = 'application/json';
  }
  if (sensitive) {
    headers['x-shell-local'] = getLocalToken();
  }
  const res = await fetch(path, {
    method: 'POST',
    headers,
    body: body !== undefined ? JSON.stringify(body) : undefined
  });
  const text = await res.text();
  const data = text ? JSON.parse(text) : {};
  if (!res.ok) {
    throw new Error(data.error || `请求失败 (${res.status})`);
  }
  return data as T;
}

export function formatBytes(bytes: number): string {
  if (!bytes || bytes < 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  return `${val < 10 && idx > 0 ? val.toFixed(1) : Math.round(val)} ${units[idx]}`;
}

export function formatDuration(ms: number): string {
  if (ms < 1000) return `${ms}ms`;
  const s = ms / 1000;
  if (s < 60) return `${s.toFixed(1)}s`;
  const m = Math.floor(s / 60);
  const rem = Math.round(s % 60);
  return `${m}m ${rem}s`;
}

export function formatTime(ts: number): string {
  if (!ts) return '';
  const d = new Date(ts);
  return d.toLocaleTimeString('zh-CN', { hour12: false });
}
