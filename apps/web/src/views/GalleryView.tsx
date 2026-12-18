import { formatDuration, formatTime } from '../api';
import type { DaemonUiState } from '../types';

interface GalleryViewProps {
  state: DaemonUiState;
  onReveal: (absPath: string, show: boolean) => void;
}

function fileKind(name: string): 'image' | 'video' | 'text' | 'other' {
  const lower = name.toLowerCase();
  if (/\.(png|jpe?g|gif|webp|svg|bmp)$/.test(lower)) return 'image';
  if (/\.(mp4|webm|mov|mkv)$/.test(lower)) return 'video';
  if (/\.(txt|md|json|log|csv|xml|yaml|yml)$/.test(lower)) return 'text';
  return 'other';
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
            {group.files.map((file) => {
              const kind = fileKind(file.name);
              const href = file.url || '#';
              return (
                <div className="gallery-item" key={file.path}>
                  {kind === 'image' && file.url ? (
                    <a href={href} target="_blank" rel="noreferrer">
                      <img className="gallery-thumb" src={file.url} alt={file.name} loading="lazy" />
                    </a>
                  ) : kind === 'video' && file.url ? (
                    <video className="gallery-thumb" src={file.url} controls preload="metadata" />
                  ) : (
                    <a className="gallery-thumb" href={href} target="_blank" rel="noreferrer">
                      {kind === 'text' ? '文本预览' : '打开文件'}
                    </a>
                  )}
                  <div className="gallery-meta">
                    <div
                      className="mono"
                      title={file.name}
                      style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                    >
                      {file.name}
                    </div>
                    <div className="btn-row" style={{ justifyContent: 'flex-end' }}>
                      <button
                        className="btn"
                        style={{ padding: '3px 8px', fontSize: 12 }}
                        onClick={() => onReveal(file.path, true)}
                      >
                        打开目录
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </>
  );
}
