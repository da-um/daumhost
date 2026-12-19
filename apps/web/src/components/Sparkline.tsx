interface SparklineProps {
  values: number[];
  label: string;
  detail?: string;
}

export function Sparkline({ values, label, detail }: SparklineProps) {
  const safe = values.length > 0 ? values : [0];
  const latest = safe[safe.length - 1];
  const width = 180;
  const height = 42;
  const step = safe.length > 1 ? width / (safe.length - 1) : width;

  const points = safe
    .map((v, i) => {
      const clamped = Math.max(0, Math.min(100, v));
      const x = (i * step).toFixed(1);
      const y = (height - (clamped / 100) * (height - 6) - 3).toFixed(1);
      return `${x},${y}`;
    })
    .join(' ');

  return (
    <div className="card" style={{ padding: '14px 16px', boxShadow: 'none' }}>
      <div className="card-header" style={{ marginBottom: 6 }}>
        <span className="muted" style={{ fontWeight: 600 }}>{label}</span>
        <span style={{ fontWeight: 700, fontSize: 16 }}>{Math.round(latest)}%</span>
      </div>
      <svg width="100%" height={height} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none">
        <polyline
          fill="none"
          stroke="var(--accent)"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          points={points}
        />
      </svg>
      {detail && <div className="muted" style={{ marginTop: 4 }}>{detail}</div>}
    </div>
  );
}
