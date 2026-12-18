import type { DaemonUiState } from '../types';

interface ApprovalBannerProps {
  state: DaemonUiState;
  onShellDecide: (id: string, action: 'once' | 'remember' | 'deny') => void;
  onManageDecide: (id: string, action: 'allow' | 'deny') => void;
}

export function ApprovalBanner({ state, onShellDecide, onManageDecide }: ApprovalBannerProps) {
  const shellPending = state.shell.pending;
  const managePending = state.manage.pending;

  if (!shellPending && !managePending) {
    return null;
  }

  return (
    <>
      {shellPending && (
        <div className="banner">
          <div className="card-header" style={{ marginBottom: 0 }}>
            <strong>待审批 Shell 命令</strong>
            {state.shell.behind > 0 && (
              <span className="muted">队列中还有 {state.shell.behind} 条</span>
            )}
          </div>
          <div className="mono" style={{ background: 'var(--bg)', padding: '8px 10px', borderRadius: 8 }}>
            {shellPending.command}
          </div>
          <div className="muted">
            工作目录：<span className="mono">{shellPending.cwd}</span>
            {shellPending.reason ? ` · 原因：${shellPending.reason}` : ''}
          </div>
          <div className="btn-row">
            <button className="btn primary" onClick={() => onShellDecide(shellPending.id, 'once')}>
              允许本次
            </button>
            <button className="btn" onClick={() => onShellDecide(shellPending.id, 'remember')}>
              允许并记住规则
            </button>
            <button className="btn danger" onClick={() => onShellDecide(shellPending.id, 'deny')}>
              拒绝
            </button>
          </div>
        </div>
      )}

      {managePending && (
        <div className="banner">
          <div className="card-header" style={{ marginBottom: 0 }}>
            <strong>待审批工作区管理请求</strong>
            {state.manage.behind > 0 && (
              <span className="muted">队列中还有 {state.manage.behind} 条</span>
            )}
          </div>
          <div className="muted">
            操作：<span className="mono">{managePending.action}</span>
            {managePending.name ? ` · 工作区：${managePending.name}` : ''}
            {managePending.path ? ` · 路径：${managePending.path}` : ''}
          </div>
          <div className="btn-row">
            <button className="btn primary" onClick={() => onManageDecide(managePending.id, 'allow')}>
              允许
            </button>
            <button className="btn danger" onClick={() => onManageDecide(managePending.id, 'deny')}>
              拒绝
            </button>
          </div>
        </div>
      )}
    </>
  );
}
