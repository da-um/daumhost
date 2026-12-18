import { formatBytes, formatDuration, formatTime } from '../api';
import { Sparkline } from '../components/Sparkline';
import type { DaemonUiState } from '../types';

interface OverviewViewProps {
  state: DaemonUiState;
  onPauseToggle: () => void;
  onReconnect: () => void;
  onJumpSettings: (tab: string) => void;
}

function tunnelBadge(state: DaemonUiState) {
  const s = state.tunnel.state;
  if (state.config.paused || s === 'off') return { cls: 'warn', text: '已暂停' };
  if (s === 'up') return { cls: 'ok', text: `已连接 · 端口 ${state.tunnel.port ?? 7700}` };
  if (s === 'connecting') return { cls: 'warn', text: '连接中...' };
  if (s === 'error') return { cls: 'err', text: '连接异常' };
  return { cls: '', text: s || '未配置' };
}

export function OverviewView({
  state,
  onPauseToggle,
  onReconnect,
  onJumpSettings
}: OverviewViewProps) {
  const badge = tunnelBadge(state);

  return (
    <>
      <div className="card">
        <div className="card-header">
          <div>
            <h2 className="card-title">运行状态</h2>
            <div className="muted" style={{ marginTop: 4 }}>
              设备 ID：<span className="mono">{state.deviceId}</span> · 平台：{state.platform}
            </div>
          </div>
          <span className={`pill ${badge.cls}`}>
            <span className="dot" />
            {badge.text}
          </span>
        </div>

        {state.tunnel.error && (
          <div className="muted" style={{ color: 'var(--err)', marginBottom: 10 }}>
            隧道错误：{state.tunnel.error}
          </div>
        )}
        {state.workerError && (
          <div className="muted" style={{ color: 'var(--err)', marginBottom: 10 }}>
            工作进程错误：{state.workerError}
          </div>
        )}
        {state.missing.length > 0 && (
          <div className="muted" style={{ color: 'var(--warn)', marginBottom: 12 }}>
            待补全配置：{state.missing.join('、')}{' '}
            <button
              className="btn"
              style={{ marginLeft: 8, padding: '3px 8px', fontSize: 12 }}
              onClick={() => onJumpSettings('connection')}
            >
              前往设置
            </button>
          </div>
        )}

        <div className="btn-row">
          <button className="btn primary" onClick={onPauseToggle}>
            {state.config.paused ? '恢复接收任务' : '暂停接收任务'}
          </button>
          <button className="btn" onClick={onReconnect} disabled={state.config.paused}>
            重新连接隧道
          </button>
          <span className="muted" style={{ marginLeft: 'auto' }}>
            今日完成 {state.today.done} · 失败 {state.today.failed} · 并发上限 {state.parallel}
          </span>
        </div>
      </div>

      <div className="grid-3">
        <Sparkline
          label="CPU"
          values={state.machine.cpu}
          detail={`${state.machine.cpu_name} (${state.machine.cores} 核)`}
        />
        <Sparkline
          label="内存"
          values={state.machine.mem}
          detail={`总计 ${formatBytes(state.machine.mem_total)}`}
        />
        {state.machine.gpu && state.machine.gpu.length > 0 ? (
          <Sparkline
            label="GPU"
            values={state.machine.gpu}
            detail={state.machine.gpu_name ?? undefined}
          />
        ) : (
          <div className="card" style={{ padding: '14px 16px', boxShadow: 'none' }}>
            <div className="card-header" style={{ marginBottom: 6 }}>
              <span className="muted" style={{ fontWeight: 600 }}>活跃节点与会话</span>
              <span style={{ fontWeight: 700, fontSize: 16 }}>
                {state.devices.length} / {state.sessions.length}
              </span>
            </div>
            <div className="muted">已注册工作区：{state.workspaces.length} 个</div>
            <div className="muted" style={{ marginTop: 4 }}>
              Shell：{state.shell.mode} · 剪贴板：{state.clipboard.on ? '已开启' : '关闭'}
            </div>
          </div>
        )}
      </div>

      {(state.running.length > 0 || state.queued.length > 0) && (
        <div className="card">
          <div className="card-header">
            <h3 className="card-title">
              进行中任务 ({state.running.length}) / 排队中 ({state.queued.length})
            </h3>
          </div>
          <table className="table">
            <thead>
              <tr>
                <th>状态</th>
                <th>工作区 / 预设</th>
                <th>开始时间</th>
                <th>最新输出</th>
              </tr>
            </thead>
            <tbody>
              {state.running.map((job) => (
                <tr key={job.id}>
                  <td><span className="pill ok">运行中</span></td>
                  <td className="mono">{job.workspace}/{job.preset}</td>
                  <td className="muted">{formatTime(job.startedAt)}</td>
                  <td className="mono muted">{job.lastLine || '执行中...'}</td>
                </tr>
              ))}
              {state.queued.map((job) => (
                <tr key={job.id}>
                  <td><span className="pill warn">排队 #{job.position}</span></td>
                  <td className="mono">{job.workspace}/{job.preset}</td>
                  <td className="muted">{formatTime(job.queuedAt)}</td>
                  <td className="muted">等待并发槽位</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <div className="card">
        <div className="card-header">
          <h3 className="card-title">最近任务</h3>
          <span className="muted">保留最近 20 条记录</span>
        </div>
        {state.jobs.length === 0 ? (
          <div className="muted">暂无已完成的任务。</div>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>结果</th>
                <th>任务</th>
                <th>耗时</th>
                <th>产出文件</th>
                <th>时间</th>
              </tr>
            </thead>
            <tbody>
              {state.jobs.map((job) => (
                <tr key={job.id}>
                  <td>
                    <span className={`pill ${job.ok ? 'ok' : 'err'}`}>
                      {job.ok ? '成功' : `失败 (${job.code})`}
                    </span>
                  </td>
                  <td className="mono">{job.workspace}/{job.preset}</td>
                  <td className="muted">{formatDuration(job.ms)}</td>
                  <td className="muted">{job.files} 个</td>
                  <td className="muted">{formatTime(job.at)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </>
  );
}
