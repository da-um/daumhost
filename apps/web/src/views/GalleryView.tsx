import { formatBytes, formatDuration, formatTime } from '../api';
import type { DaemonUiState } from '../types';

interface GalleryViewProps {
  state: DaemonUiState;
  onReveal: (absPath: string, show: boolean) => void;
}

export function GalleryView({ state, onReveal }: GalleryViewProps) {
  if (state.shelf.length === 0) {
    return (
      <div className="card">
        <h2 className="card-title">产出文件</h2>
        <p className="muted" style={{ marginTop: 8 }}>
          最近 30 次任务的回传文件会自动陈列在这里，目前暂无记录。
        </p>
      </div>
    );
  }

  return (
    <>
      {state.shelf.map((group) => (
        <div className="card" key={group.name}>
          <div className="card-header">
            <div>
              <h3 className="card-title mono">{group.what}</h3>
              <div className="muted">
                {formatTime(group.at)}
                {group.ms != null ? ` · 耗时 ${formatDuration(group.ms)}` : ''} · {group.files.length} 个文件
              </div>
            </div>
          </div>
          <div className="gallery-grid">
            {group.files.map((file) => (
              <div className="gallery-item" key={file.rel}>
                {file.kind === 'image' ? (
                  <a href={file.url} target="_blank" rel="noreferrer">
                    <img className="gallery-thumb" src={file.url} alt={file.rel} loading="lazy" />
                  </a>
                ) : file.kind === 'video' ? (
                  <video className="gallery-thumb" src={file.url} controls preload="metadata" />
                ) : (
                  <a className="gallery-thumb" href={file.url} target="_blank" rel="noreferrer">
                    {file.kind === 'text' ? '文本预览' : '下载文件'}
                  </a>
                )}
                <div className="gallery-meta">
                  <div className="mono" title={file.rel} style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {file.rel}
                  </div>
                  <div className="btn-row" style={{ justifyContent: 'space-between' }}>
                    <span className="muted">{formatBytes(file.size)}</span>
                    <button
                      className="btn"
                      style={{ padding: '3px 8px', fontSize: 12 }}
                      onClick={() => onReveal(file.abs, true)}
                    >
                      打开目录
                    </button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        </div>
      ))}
    </>
  );
}
