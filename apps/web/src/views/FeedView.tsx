import { useState } from 'react';
import { formatTime } from '../api';
import type { FeedLine } from '../types';

interface FeedViewProps {
  lines: FeedLine[];
  logPath: string;
}

export function FeedView({ lines, logPath }: FeedViewProps) {
  const [filter, setFilter] = useState('');
  const q = filter.trim().toLowerCase();
  const visible = q
    ? lines.filter((l) => l.text.toLowerCase().includes(q) || l.kind.toLowerCase().includes(q))
    : lines;

  return (
    <div className="card">
      <div className="card-header">
        <div>
          <h2 className="card-title">实时日志</h2>
          <div className="muted">日志文件：<span className="mono">{logPath}</span></div>
        </div>
        <input
          className="input"
          style={{ maxWidth: 240 }}
          placeholder="筛选日志内容或来源..."
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
      </div>
      <div className="feed-box mono">
        {visible.length === 0 ? (
          <div className="muted">暂无日志记录。</div>
        ) : (
          visible.map((line) => (
            <div className="feed-line" key={line.seq}>
              <span className="muted">{formatTime(line.at)}</span>
              <span style={{ color: 'var(--accent)' }}>[{line.kind}]</span>
              <span>{line.text}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
