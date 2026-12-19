import { useCallback, useEffect, useState } from 'react';
import { fetchState, postAction } from './api';
import { ApprovalBanner } from './components/ApprovalBanner';
import type { DaemonUiState, FeedLine, WorkspaceEntry } from './types';
import { FeedView } from './views/FeedView';
import { GalleryView } from './views/GalleryView';
import { OverviewView } from './views/OverviewView';
import { SettingsView, type SettingsTab } from './views/SettingsView';

type MainRoute = 'overview' | 'gallery' | 'feed' | 'settings';

function parseHash(): { route: MainRoute; settingsTab: SettingsTab } {
  const h = window.location.hash.replace(/^#/, '');
  if (h === 'gallery') return { route: 'gallery', settingsTab: 'connection' };
  if (h === 'feed') return { route: 'feed', settingsTab: 'connection' };
  if (h === 'connection' || h === 'settings') return { route: 'settings', settingsTab: 'connection' };
  if (h === 'workspaces' || h === 'access' || h === 'machine' || h === 'about') {
    return { route: 'settings', settingsTab: h };
  }
  return { route: 'overview', settingsTab: 'connection' };
}

export function App() {
  const initial = parseHash();
  const [route, setRoute] = useState<MainRoute>(initial.route);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>(initial.settingsTab);
  const [state, setState] = useState<DaemonUiState | null>(null);
  const [feed, setFeed] = useState<FeedLine[]>([]);
  const [connected, setConnected] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  const notify = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3000);
  }, []);

  useEffect(() => {
    const onHashChange = () => {
      const parsed = parseHash();
      setRoute(parsed.route);
      if (parsed.route === 'settings') {
        setSettingsTab(parsed.settingsTab);
      }
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  useEffect(() => {
    let closed = false;
    fetchState()
      .then((s) => {
        if (!closed) {
          setState(s);
          document.documentElement.setAttribute('data-theme', s.theme || 'plum');
        }
      })
      .catch(() => {});

    const es = new EventSource('/events');
    es.onopen = () => setConnected(true);
    es.onerror = () => setConnected(false);
    es.onmessage = (ev) => {
      try {
        const next: DaemonUiState = JSON.parse(ev.data);
        setState(next);
        document.documentElement.setAttribute('data-theme', next.theme || 'plum');
      } catch {
        // ignore malformed frame
      }
    };
    es.addEventListener('lines', (ev) => {
      try {
        const incoming: FeedLine[] = JSON.parse((ev as MessageEvent).data);
        setFeed((prev) => {
          const map = new Map<number, FeedLine>();
          for (const item of prev) map.set(item.n, item);
          for (const item of incoming) map.set(item.n, item);
          return Array.from(map.values())
            .sort((a, b) => a.n - b.n)
            .slice(-600);
        });
      } catch {
        // ignore
      }
    });

    return () => {
      closed = true;
      es.close();
    };
  }, []);

  const navigate = (nextRoute: MainRoute, nextTab?: SettingsTab) => {
    setRoute(nextRoute);
    if (nextRoute === 'settings') {
      const targetTab = nextTab ?? settingsTab;
      setSettingsTab(targetTab);
      window.location.hash = targetTab;
    } else {
      window.location.hash = nextRoute;
    }
  };

  const handlePost = async (
    path: string,
    body?: unknown,
    sensitive = false,
    okMsg?: string
  ) => {
    try {
      const next = await postAction<DaemonUiState>(path, body, sensitive);
      if (next && typeof next === 'object') {
        if ('config' in next) {
          setState(next);
        } else if ('state' in next && (next as Record<string, unknown>).state) {
          setState((next as unknown as { state: DaemonUiState }).state);
        }
      }
      if (okMsg) notify(okMsg);
    } catch (err) {
      notify(err instanceof Error ? err.message : '操作失败');
    }
  };

  if (!state) {
    return (
      <div className="main" style={{ paddingTop: 64 }}>
        <div className="card">
          <h2 className="card-title">正在连接本地 Daumhost 守护进程...</h2>
          <p className="muted">请确认 daumhostd 正在运行（默认端口 7799）。</p>
        </div>
      </div>
    );
  }

  return (
    <div className="layout">
      <aside className="sidebar">
        <div className="brand">
          <span className="brand-title">daumhost</span>
          <span className={`pill ${connected ? 'ok' : 'warn'}`} style={{ padding: '2px 8px' }}>
            <span className="dot" />
            {connected ? '实时' : '重连'}
          </span>
        </div>

        <nav className="nav">
          <button
            className={`nav-btn ${route === 'overview' ? 'active' : ''}`}
            onClick={() => navigate('overview')}
          >
            <span>总览</span>
            {state.running.length > 0 && <span className="pill ok">{state.running.length}</span>}
          </button>
          <button
            className={`nav-btn ${route === 'gallery' ? 'active' : ''}`}
            onClick={() => navigate('gallery')}
          >
            <span>产出文件</span>
            <span className="muted">{state.shelf.length}</span>
          </button>
          <button
            className={`nav-btn ${route === 'feed' ? 'active' : ''}`}
            onClick={() => navigate('feed')}
          >
            <span>实时日志</span>
            <span className="muted">{feed.length}</span>
          </button>
          <button
            className={`nav-btn ${route === 'settings' ? 'active' : ''}`}
            onClick={() => navigate('settings', settingsTab)}
          >
            <span>设置</span>
            {state.missing.length > 0 && <span className="pill warn">!</span>}
          </button>
        </nav>

        <div className="sidebar-footer">
          <div>v{state.version.name}</div>
          <div className="mono">{state.platform}</div>
        </div>
      </aside>

      <main className="main">
        <ApprovalBanner
          state={state}
          onShellDecide={(id, action) =>
            handlePost('/shell/decide', { id, action }, true, 'Shell 审批已提交')
          }
          onManageDecide={(id, action) =>
            handlePost('/manage/decide', { id, action }, true, '工作区审批已提交')
          }
        />

        {route === 'overview' && (
          <OverviewView
            state={state}
            onPauseToggle={() =>
              handlePost(
                state.config.paused ? '/resume' : '/pause',
                undefined,
                false,
                state.config.paused ? '已恢复接收任务' : '已暂停接收任务'
              )
            }
            onReconnect={() => handlePost('/reconnect', undefined, false, '正在重连隧道')}
            onJumpSettings={(tab) => navigate('settings', tab as SettingsTab)}
          />
        )}

        {route === 'gallery' && (
          <GalleryView
            state={state}
            onReveal={(path, show) => handlePost('/reveal', { path, show }, false)}
          />
        )}

        {route === 'feed' && <FeedView lines={feed} logPath={state.paths.log} />}

        {route === 'settings' && (
          <SettingsView
            state={state}
            tab={settingsTab}
            onTabChange={(t) => navigate('settings', t)}
            onSaveConnection={(ssh, relay) =>
              handlePost('/config', { ssh, relay }, false, '连接设置已保存')
            }
            onSaveWorkspaces={(workspaces: WorkspaceEntry[]) =>
              handlePost('/config', { workspaces }, false, '工作区配置已保存')
            }
            onPost={handlePost}
          />
        )}
      </main>

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
