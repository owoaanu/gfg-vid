<script>
  import { formatDuration } from '../lib/utils.js';

  export let cut;
  export let onToggle = (cutId, approved) => {};
  export let onJump = (cut) => {};
  export let onDelete = (cutId) => {};
</script>

<div class="cut-card {cut.approved ? 'is-approved' : 'is-rejected'} {cut.category.toLowerCase()}-card">
  <div class="card-header">
    <div class="header-tags">
      <span class="cut-number font-mono">#{cut.id}</span>
      <span class="category-pill pill-{cut.category.toLowerCase()}">
        {cut.category}
      </span>
      {#if cut.category === 'CUSTOM'}
        <button class="btn-trash" on:click={() => onDelete(cut.id)} title="Delete this custom cut">
          ✕
        </button>
      {/if}
    </div>

    <!-- Timecode range -->
    <div class="timecode-badge font-mono">
      <span>{formatDuration(cut.start_sec)}</span>
      <span class="tc-arrow">→</span>
      <span>{formatDuration(cut.end_sec)}</span>
      <span class="tc-dur">({cut.duration_sec.toFixed(1)}s)</span>
    </div>
  </div>

  <!-- Rationale -->
  <div class="card-body">
    <p class="cut-reason">{cut.reason}</p>
    
    {#if cut.transcript_snippet}
      <div class="snippet-box">
        <span class="snippet-text">"{cut.transcript_snippet}"</span>
      </div>
    {/if}
  </div>

  <!-- Footer Actions -->
  <div class="card-footer">
    <button class="btn-jump" on:click={() => onJump(cut)} title="Seek player to 2 seconds before this cut">
      <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor">
        <polygon points="5 3 19 12 5 21 5 3"></polygon>
      </svg>
      <span>Audition</span>
    </button>

    <button 
      class="btn-toggle {cut.approved ? 'btn-cut' : 'btn-keep'}"
      on:click={() => onToggle(cut.id, !cut.approved)}
      title="Click to toggle cut status"
    >
      {#if cut.approved}
        <span>Cut (Approved)</span>
      {:else}
        <span>Keep (Excluded)</span>
      {/if}
    </button>
  </div>
</div>

<style>
  .cut-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.85rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    backdrop-filter: blur(8px);
    transition: border-color 0.15s, opacity 0.15s;
  }

  .cut-card.technical-card {
    border-left: 2px solid #F59E0B;
  }

  .cut-card.semantic-card {
    border-left: 2px solid #0EA5E9;
  }

  .cut-card.custom-card {
    border-left: 2px solid #D946EF;
  }

  .cut-card.is-rejected {
    opacity: 0.45;
  }

  .card-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .header-tags {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  .cut-number {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--text-muted);
  }

  .category-pill {
    font-size: 0.65rem;
    font-weight: 700;
    letter-spacing: 0.04em;
    padding: 0.1rem 0.45rem;
    border-radius: 3px;
  }

  .pill-technical {
    background: rgba(245, 158, 11, 0.12);
    color: #FBBF24;
  }

  .pill-semantic {
    background: rgba(14, 165, 233, 0.12);
    color: #38BDF8;
  }

  .pill-custom {
    background: rgba(217, 70, 239, 0.15);
    color: #E879F9;
  }

  .btn-trash {
    background: transparent;
    border: none;
    color: var(--text-muted);
    padding: 0.1rem 0.25rem;
    font-size: 0.7rem;
    cursor: pointer;
    line-height: 1;
    transition: color 0.15s;
  }
  .btn-trash:hover {
    color: #FDA4AF;
  }

  .timecode-badge {
    font-size: 0.72rem;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    gap: 0.3rem;
  }

  .tc-arrow { color: var(--text-muted); }
  .tc-dur { color: var(--text-muted); }

  .cut-reason {
    font-size: 0.82rem;
    color: var(--text-primary);
    line-height: 1.4;
  }

  .snippet-box {
    border-left: 2px solid rgba(255, 255, 255, 0.15);
    padding-left: 0.5rem;
    margin-top: 0.35rem;
    font-size: 0.76rem;
    color: var(--text-muted);
    font-style: italic;
  }

  .card-footer {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-top: auto;
    padding-top: 0.5rem;
    border-top: 1px solid var(--border-subtle);
    gap: 0.5rem;
  }

  .btn-jump {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    font-size: 0.72rem;
    font-weight: 500;
    padding: 0.25rem 0.6rem;
    border-radius: 3px;
    background: rgba(6, 182, 212, 0.08);
    color: #67E8F9;
    border: 1px solid rgba(6, 182, 212, 0.2);
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-jump:hover {
    background: rgba(6, 182, 212, 0.18);
    color: #FFFFFF;
  }

  .btn-toggle {
    display: inline-flex;
    align-items: center;
    font-size: 0.72rem;
    font-weight: 600;
    padding: 0.25rem 0.65rem;
    border-radius: 3px;
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-cut {
    background: rgba(244, 63, 94, 0.12);
    color: #FDA4AF;
    border: 1px solid rgba(244, 63, 94, 0.25);
  }
  .btn-cut:hover {
    background: rgba(244, 63, 94, 0.25);
    color: white;
  }

  .btn-keep {
    background: rgba(16, 185, 129, 0.12);
    color: #6EE7B7;
    border: 1px solid rgba(16, 185, 129, 0.25);
  }
  .btn-keep:hover {
    background: rgba(16, 185, 129, 0.25);
    color: white;
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
