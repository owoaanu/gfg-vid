<script>
  import { formatDuration } from '../lib/utils.js';

  export let metrics = {
    total_duration_sec: 0,
    effective_cut_sec: 0,
    final_duration_sec: 0,
    total_cuts: 0,
    approved_cuts: 0,
    technical_cuts: 0,
    semantic_cuts: 0,
    custom_cuts: 0
  };
</script>

<div class="metrics-strip">
  <div class="metric-item">
    <span class="metric-dot dot-raw"></span>
    <span class="metric-label">RAW</span>
    <span class="metric-val font-mono">{formatDuration(metrics.total_duration_sec)}</span>
  </div>

  <div class="metric-divider"></div>

  <div class="metric-item">
    <span class="metric-dot dot-cut"></span>
    <span class="metric-label">TRIMMED</span>
    <span class="metric-val font-mono text-rose">-{formatDuration(metrics.effective_cut_sec)}</span>
  </div>

  <div class="metric-divider"></div>

  <div class="metric-item">
    <span class="metric-dot dot-final"></span>
    <span class="metric-label">OUTPUT</span>
    <span class="metric-val font-mono text-emerald">{formatDuration(metrics.final_duration_sec)}</span>
  </div>

  <div class="metric-divider"></div>

  <div class="metric-item cuts-item">
    <span class="metric-label">CUTS</span>
    <div class="cuts-summary font-mono">
      <span class="approved-val">{metrics.approved_cuts}</span>
      <span class="slash">/</span>
      <span class="total-val">{metrics.total_cuts}</span>
    </div>

    <div class="inline-badges">
      <span class="badge badge-tech" title="Technical cuts">{metrics.technical_cuts || 0} Tech</span>
      <span class="badge badge-sem" title="Semantic cuts">{metrics.semantic_cuts || 0} Sem</span>
      <span class="badge badge-custom" title="Custom user cuts">{metrics.custom_cuts || 0} Custom</span>
    </div>
  </div>
</div>

<style>
  .metrics-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 0.75rem 1.5rem;
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
    padding: 0.65rem 1.25rem;
    margin-bottom: 1.25rem;
    backdrop-filter: blur(12px);
  }

  .metric-item {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .metric-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }

  .dot-raw {
    background: var(--text-muted);
  }

  .dot-cut {
    background: var(--accent-rose);
  }

  .dot-final {
    background: var(--accent-emerald);
  }

  .metric-label {
    font-size: 0.68rem;
    font-weight: 700;
    letter-spacing: 0.08em;
    color: var(--text-muted);
  }

  .metric-val {
    font-size: 0.95rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .text-rose {
    color: #FB7185;
  }

  .text-emerald {
    color: #34D399;
  }

  .metric-divider {
    width: 1px;
    height: 16px;
    background: var(--border-subtle);
  }

  .cuts-item {
    gap: 0.65rem;
  }

  .cuts-summary {
    display: flex;
    align-items: baseline;
    gap: 0.2rem;
    font-size: 0.95rem;
    font-weight: 700;
  }

  .approved-val {
    color: var(--accent-primary);
  }

  .slash {
    color: var(--text-muted);
    font-size: 0.8rem;
  }

  .total-val {
    color: var(--text-secondary);
  }

  .inline-badges {
    display: flex;
    gap: 0.35rem;
  }

  .badge {
    font-size: 0.65rem;
    font-weight: 600;
    padding: 0.1rem 0.45rem;
    border-radius: var(--radius-full);
  }

  .badge-tech {
    background: rgba(245, 158, 11, 0.12);
    color: #FBBF24;
    border: 1px solid rgba(245, 158, 11, 0.25);
  }

  .badge-sem {
    background: rgba(14, 165, 233, 0.12);
    color: #38BDF8;
    border: 1px solid rgba(14, 165, 233, 0.25);
  }

  .badge-custom {
    background: rgba(168, 85, 247, 0.12);
    color: #E879F9;
    border: 1px solid rgba(217, 70, 239, 0.3);
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
