import { useEffect, useState } from 'react';
import type { DaemonUiState, ThemeName, WorkspaceEntry } from '../types';

export type SettingsTab = 'connection' | 'workspaces' | 'access' | 'machine' | 'about';

interface SettingsViewProps {
  state: DaemonUiState;
  tab: SettingsTab;
  onTabChange: (tab: SettingsTab) => void;
  onSaveConnection: (ssh: { target: string; port: string; via: string }, relay: { enabled: boolean; url: string; token: string }) => Promise<void>;
  onSaveWorkspaces: (entries: WorkspaceEntry[]) => Promise<void>;
  onPost: (path: string, body?: unknown, sensitive?: boolean, okMsg?: string) => Promise<void>;
}

const TABS: Array<{ id: SettingsTab; label: string }> = [
  { id: 'connection', label: '连接与传输' },
  { id: 'workspaces', label: '工作区' },
  { id: 'access', label: '权限与安全' },
  { id: 'machine', label: '本机与外观' },
  { id: 'about', label: '关于' }
];

export function SettingsView({
  state,
  tab,
  onTabChange,
  onSaveConnection,
  onSaveWorkspaces,
  onPost
}: SettingsViewProps) {
  const [sshTarget, setSshTarget] = useState(state.config.ssh.target);
  const [sshPort, setSshPort] = useState(state.config.ssh.port);
  const [sshVia, setSshVia] = useState(state.config.ssh.via);
  const [relayEnabled, setRelayEnabled] = useState(state.config.relay.enabled);
  const [relayUrl, setRelayUrl] = useState(state.config.relay.url);
  const [relayToken, setRelayToken] = useState(state.config.relay.token);
  const [wsDraft, setWsDraft] = useState<WorkspaceEntry[]>(state.config.workspaces);
  const [parallelVal, setParallelVal] = useState(state.parallel);

  useEffect(() => {
    setSshTarget(state.config.ssh.target);
    setSshPort(state.config.ssh.port);
    setSshVia(state.config.ssh.via);
    setRelayEnabled(state.config.relay.enabled);
    setRelayUrl(state.config.relay.url);
    setRelayToken(state.config.relay.token);
  }, [state.config.ssh, state.config.relay]);

  useEffect(() => {
    setWsDraft(state.config.workspaces);
  }, [state.config.workspaces]);

  useEffect(() => {
    setParallelVal(state.parallel);
  }, [state.parallel]);

  const addWorkspaceRow = () => {
    setWsDraft([...wsDraft, { name: '', path: '', env: {} }]);
  };

  const updateWorkspaceRow = (index: number, patch: Partial<WorkspaceEntry>) => {
    setWsDraft(wsDraft.map((item, idx) => (idx === index ? { ...item, ...patch } : item)));
  };

  const updateWorkspaceEnv = (index: number, key: string, value: string) => {
    setWsDraft(
      wsDraft.map((item, idx) =>
        idx === index ? { ...item, env: { ...item.env, [key]: value } } : item
      )
    );
  };

  const removeWorkspaceRow = (index: number) => {
    setWsDraft(wsDraft.filter((_, idx) => idx !== index));
  };

  return (
    <div className="card">
      <div className="subtabs">
        {TABS.map((t) => (
          <button
            key={t.id}
            className={`btn ${tab === t.id ? 'primary' : ''}`}
            onClick={() => onTabChange(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {tab === 'connection' && (
        <div>
          <h3 className="card-title" style={{ marginBottom: 12 }}>SSH 反向隧道</h3>
          <div className="grid-2">
            <div className="field">
              <label>SSH 目标（例如 user@server）</label>
              <input
                className="input mono"
                value={sshTarget}
                onChange={(e) => setSshTarget(e.target.value)}
                placeholder="user@your-server"
              />
            </div>
            <div className="field">
              <label>SSH 端口（留空默认 22）</label>
              <input
                className="input mono"
                value={sshPort}
                onChange={(e) => setSshPort(e.target.value)}
                placeholder="22"
              />
            </div>
          </div>
          <div className="field">
            <label>HTTP Bridge 隧道地址（可选，直连不通时经由 daumhost-bridge 转发）</label>
            <input
              className="input mono"
              value={sshVia}
              onChange={(e) => setSshVia(e.target.value)}
              placeholder="https://example.com/<bridge-token>"
            />
          </div>

          <h3 className="card-title" style={{ margin: '18px 0 12px' }}>
            中继 / 未来传输扩展（Relay / Daumsg 预留）
          </h3>
          <div className="switch-row">
            <div>
              <div>启用中继传输配置</div>
              <div className="muted">不绑定 SSH 的通用中继配置项，供未来 Daumsg 或多设备中继接入</div>
            </div>
            <input
              type="checkbox"
              checked={relayEnabled}
              onChange={(e) => setRelayEnabled(e.target.checked)}
            />
          </div>
          <div className="grid-2" style={{ marginTop: 10 }}>
            <div className="field">
              <label>中继地址</label>
              <input
                className="input mono"
                value={relayUrl}
                onChange={(e) => setRelayUrl(e.target.value)}
                placeholder="wss://relay.example.com/v2"
              />
            </div>
            <div className="field">
              <label>访问令牌</label>
              <input
                className="input mono"
                type="password"
                value={relayToken}
                onChange={(e) => setRelayToken(e.target.value)}
                placeholder="可选"
              />
            </div>
          </div>

          <div className="btn-row" style={{ marginTop: 8 }}>
            <button
              className="btn primary"
              onClick={() =>
                onSaveConnection(
                  { target: sshTarget, port: sshPort, via: sshVia },
                  { enabled: relayEnabled, url: relayUrl, token: relayToken }
                )
              }
            >
              保存连接设置
            </button>
          </div>
        </div>
      )}

      {tab === 'workspaces' && (
        <div>
          <div className="card-header">
            <div>
              <h3 className="card-title">本地工作区</h3>
              <div className="muted">每个工作区指向包含 daumhost.json 的本地目录</div>
            </div>
            <button className="btn" onClick={addWorkspaceRow}>
              添加工作区
            </button>
          </div>

          {wsDraft.length === 0 ? (
            <div className="muted" style={{ marginBottom: 12 }}>尚未配置工作区。</div>
          ) : (
            wsDraft.map((ws, idx) => {
              const resolved = state.workspaces.find((w) => w.name === ws.name);
              return (
                <div
                  key={idx}
                  className="card"
                  style={{ marginBottom: 12, padding: 14, boxShadow: 'none' }}
                >
                  <div className="grid-2">
                    <div className="field">
                      <label>名称</label>
                      <input
                        className="input mono"
                        value={ws.name}
                        onChange={(e) => updateWorkspaceRow(idx, { name: e.target.value })}
                        placeholder="留空自动使用目录名"
                      />
                    </div>
                    <div className="field">
                      <label>本地目录绝对路径</label>
                      <input
                        className="input mono"
                        value={ws.path}
                        onChange={(e) => updateWorkspaceRow(idx, { path: e.target.value })}
                        placeholder="/path/to/workspace"
                      />
                    </div>
                  </div>
                  {resolved?.error && (
                    <div className="muted" style={{ color: 'var(--err)', marginBottom: 8 }}>
                      配置读取异常：{resolved.error}
                    </div>
                  )}
                  {resolved && resolved.fields.length > 0 && (
                    <div style={{ marginTop: 6 }}>
                      <div className="muted" style={{ marginBottom: 6 }}>环境变量</div>
                      <div className="grid-2">
                        {resolved.fields.map((f) => (
                          <div className="field" key={f.key}>
                            <label>
                              {f.label || f.key} ({f.key}){f.optional ? ' · 可选' : ''}
                            </label>
                            <input
                              className="input mono"
                              type={f.secret ? 'password' : 'text'}
                              value={ws.env?.[f.key] ?? ''}
                              onChange={(e) => updateWorkspaceEnv(idx, f.key, e.target.value)}
                            />
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                  {resolved && resolved.presets.length > 0 && (
                    <div className="muted" style={{ marginBottom: 8 }}>
                      可用预设：{resolved.presets.map((p) => p.name).join('、')}
                    </div>
                  )}
                  <button className="btn danger" onClick={() => removeWorkspaceRow(idx)}>
                    移除此工作区
                  </button>
                </div>
              );
            })
          )}

          <button className="btn primary" onClick={() => onSaveWorkspaces(wsDraft)}>
            保存工作区配置
          </button>
        </div>
      )}

      {tab === 'access' && (
        <div>
          <h3 className="card-title" style={{ marginBottom: 8 }}>远程访问与审批策略</h3>
          <div className="switch-row">
            <div>
              <div>允许远程 Shell 任务</div>
              <div className="muted">开启后只读命令自动放行，写操作或未知命令需在此界面审批</div>
            </div>
            <input
              type="checkbox"
              checked={state.config.shell.enabled}
              onChange={(e) => onPost('/shell/enabled', { on: e.target.checked }, true, 'Shell 开关已更新')}
            />
          </div>

          <div className="switch-row">
            <div>
              <div>Shell YOLO 模式（免审批）</div>
              <div className="muted">仅在管理员权限且已开启 Shell 时可用</div>
            </div>
            <input
              type="checkbox"
              checked={state.config.shell.yolo}
              disabled={!state.shell.admin || !state.config.shell.enabled}
              onChange={(e) => onPost('/shell/yolo', { on: e.target.checked }, true, 'Shell 模式已更新')}
            />
          </div>

          <div className="switch-row">
            <div>
              <div>允许服务器管理本地工作区</div>
              <div className="muted">控制 CLI 的 workspace add/set/remove 与目录浏览权限</div>
            </div>
            <select
              className="select"
              style={{ width: 160 }}
              value={state.manage.mode}
              onChange={(e) => onPost('/manage', { mode: e.target.value }, true, '工作区管理策略已更新')}
            >
              <option value="off">关闭 (off)</option>
              <option value="ask">每次询问 (ask)</option>
              <option value="allow">始终允许 (allow)</option>
            </select>
          </div>

          <div className="switch-row">
            <div>
              <div>允许远程同步剪贴板</div>
              <div className="muted">开启后支持通过 CLI 的 clip 命令读写本机剪贴板</div>
            </div>
            <input
              type="checkbox"
              checked={state.clipboard.on}
              onChange={(e) => onPost('/clipboard', { on: e.target.checked }, true, '剪贴板权限已更新')}
            />
          </div>

          <h4 className="card-title" style={{ marginTop: 18, marginBottom: 8 }}>
            已记住的 Shell 白名单规则 ({state.shell.rules.length})
          </h4>
          {state.shell.rules.length === 0 ? (
            <div className="muted">暂无已记住的审批规则。</div>
          ) : (
            <table className="table">
              <thead>
                <tr>
                  <th>命令</th>
                  <th>工作目录</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {state.shell.rules.map((rule, idx) => (
                  <tr key={`${rule.command}-${rule.cwd}-${idx}`}>
                    <td className="mono">{rule.command}</td>
                    <td className="mono muted">{rule.cwd}</td>
                    <td>
                      <button
                        className="btn danger"
                        style={{ padding: '3px 8px', fontSize: 12 }}
                        onClick={() => onPost('/shell/remove', { index: idx }, true, '规则已删除')}
                      >
                        删除
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      )}

      {tab === 'machine' && (
        <div>
          <h3 className="card-title" style={{ marginBottom: 12 }}>调度与界面偏好</h3>
          <div className="switch-row">
            <div>
              <div>并发任务上限 (1 - 16)</div>
              <div className="muted">同一工作区内始终串行执行，跨工作区按此上限并发</div>
            </div>
            <div className="btn-row">
              <input
                className="input"
                type="number"
                min={1}
                max={16}
                style={{ width: 76 }}
                value={parallelVal}
                onChange={(e) => setParallelVal(Number(e.target.value))}
              />
              <button
                className="btn"
                onClick={() => onPost('/parallel', { n: parallelVal }, false, '并发数已保存')}
              >
                应用
              </button>
            </div>
          </div>

          <div className="switch-row">
            <div>
              <div>界面主题</div>
              <div className="muted">保留原有三套配色方案</div>
            </div>
            <div className="btn-row">
              {(['plum', 'cream', 'teal'] as ThemeName[]).map((name) => (
                <button
                  key={name}
                  className={`btn ${state.theme === name ? 'primary' : ''}`}
                  onClick={() => onPost('/theme', { name }, false, '主题已切换')}
                >
                  {name === 'plum' ? '深梅 (Plum)' : name === 'cream' ? '米白 (Cream)' : '深青 (Teal)'}
                </button>
              ))}
            </div>
          </div>

          <div className="switch-row">
            <div>
              <div>开机自启动</div>
              <div className="muted">记录自启偏好（桌面端启动时生效）</div>
            </div>
            <input
              type="checkbox"
              checked={state.autostart}
              onChange={(e) => onPost('/autostart', { on: e.target.checked }, false, '自启动设置已更新')}
            />
          </div>

          <div className="switch-row">
            <div>
              <div>空闲自动休眠 / 息屏</div>
              <div className="muted">允许在无任务且空闲时触发省电策略</div>
            </div>
            <input
              type="checkbox"
              checked={state.config.rest}
              onChange={(e) =>
                onPost(e.target.checked ? '/rest-on' : '/rest-off', undefined, false, '省电策略已更新')
              }
            />
          </div>

          <div className="switch-row">
            <div>
              <div>自动检查更新</div>
              <div className="muted">使用 Ed25519 签名校验新版本发布包</div>
            </div>
            <input
              type="checkbox"
              checked={state.autoUpdate}
              onChange={(e) => onPost('/autoupdate', { on: e.target.checked }, false, '更新设置已更新')}
            />
          </div>
        </div>
      )}

      {tab === 'about' && (
        <div>
          <h3 className="card-title" style={{ marginBottom: 12 }}>关于 Daumhost</h3>
          <table className="table">
            <tbody>
              <tr>
                <th>版本</th>
                <td className="mono">{state.version.name} ({state.version.kind})</td>
              </tr>
              <tr>
                <th>设备 ID</th>
                <td className="mono">{state.deviceId}</td>
              </tr>
              <tr>
                <th>平台</th>
                <td className="mono">{state.platform}</td>
              </tr>
              <tr>
                <th>管理员权限</th>
                <td>{state.shell.admin ? '是' : '否'}</td>
              </tr>
              <tr>
                <th>日志文件</th>
                <td className="mono">{state.paths.log}</td>
              </tr>
            </tbody>
          </table>
          <div className="btn-row" style={{ marginTop: 16 }}>
            <button
              className="btn danger"
              onClick={() => onPost('/quit', undefined, false, '守护进程正在退出')}
            >
              退出守护进程
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
