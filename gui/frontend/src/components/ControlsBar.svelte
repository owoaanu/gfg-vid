<script>
  import { formatMs } from '../lib/utils.js';

  export let filter = 'ALL';
  export let paddingSec = 0.25;
  export let skipAssetGeneration = false;
  export let totalCuts = 0;
  export let technicalCuts = 0;
  export let semanticCuts = 0;
  export let customCuts = 0;
  export let onFilterChange = (newFilter) => {};
  export let onPaddingChange = (newPaddingSec) => {};
  export let onToggleAssets = (skipAssets) => {};
  export let onBulkAction = (category, approved) => {};
</script>

<div class="controls-bar">
  <!-- Left: Filter Tabs -->
  <div class="filter-tabs">
    <button 
      class="tab-btn {filter === 'ALL' ? 'active' : ''}"
      on:click={() => onFilterChange('ALL')}
    >
      All <span class="tab-badge">{totalCuts}</span>
    </button>
    <button 
      class="tab-btn {filter === 'TECHNICAL' ? 'active' : ''}"
      on:click={() => onFilterChange('TECHNICAL')}
    >
      Technical <span class="tab-badge">{technicalCuts}</span>
    </button>
    <button 
      class="tab-btn {filter === 'SEMANTIC' ? 'active' : ''}"
      on:click={() => onFilterChange('SEMANTIC')}
    >
      Semantic <span class="tab-badge">{semanticCuts}</span>
    </button>
    <button 
      class="tab-btn custom-tab {filter === 'CUSTOM' ? 'active active-custom' : ''}"
      on:click={() => onFilterChange('CUSTOM')}
    >
      Custom <span class="tab-badge">{customCuts}</span>
    </button>
  </div>

  <!-- Middle: Inline Speech Buffer Slider -->
  <div class="slider-control">
    <span class="control-title">Buffer</span>
    <input 
      type="range" 
      min="0.0" 
      max="0.5" 
      step="0.025" 
      value={paddingSec} 
      on:input={(e) => onPaddingChange(parseFloat(e.target.value))}
      class="range-slider"
      title="Adds lead/trail buffer around speech cuts"
    />
    <span class="slider-val font-mono">{formatMs(paddingSec)}</span>
  </div>

  <!-- Right: Asset Toggle & Bulk Actions -->
  <div class="bulk-actions-group">
    <label class="toggle-checkbox" title="Toggle vector lower-third title card generation">
      <input 
        type="checkbox" 
        checked={!skipAssetGeneration} 
        on:change={(e) => onToggleAssets(!e.target.checked)}
      />
      <span class="check-label">Lower Thirds</span>
    </label>

    <div class="bulk-buttons">
      <button class="btn-bulk" on:click={() => onBulkAction(null, true)} title="Approve all proposed cuts">
        Approve All
      </button>
      <button class="btn-bulk" on:click={() => onBulkAction('TECHNICAL', true)} title="Approve only technical cuts">
        Tech Only
      </button>
      <button class="btn-bulk btn-bulk-reject" on:click={() => onBulkAction(null, false)} title="Reject all cuts (keep all video)">
        Reject All
      </button>
    </div>
  </div>
</div>

<style>
  .controls-bar {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.5rem 0.85rem;
    margin-bottom: 1.25rem;
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem;
    backdrop-filter: blur(8px);
  }

  .filter-tabs {
    display: flex;
    background: rgba(0, 0, 0, 0.35);
    border-radius: var(--radius-sm);
    padding: 2px;
    border: 1px solid var(--border-subtle);
  }

  .tab-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.25rem 0.65rem;
    font-size: 0.74rem;
    font-weight: 600;
    color: var(--text-secondary);
    border-radius: 3px;
    transition: all 0.15s;
    background: transparent;
    border: none;
    cursor: pointer;
  }

  .tab-btn:hover {
    color: var(--text-primary);
  }

  .tab-btn.active {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .tab-btn.active.active-custom {
    background: rgba(217, 70, 239, 0.2);
    color: #F5D0FE;
  }

  .tab-badge {
    background: rgba(255, 255, 255, 0.08);
    font-size: 0.65rem;
    padding: 0.05rem 0.35rem;
    border-radius: var(--radius-full);
    color: var(--text-muted);
  }

  .tab-btn.active .tab-badge {
    background: rgba(255, 255, 255, 0.2);
    color: white;
  }

  .slider-control {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .control-title {
    color: var(--text-muted);
    font-size: 0.72rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .range-slider {
    width: 90px;
    accent-color: var(--accent-primary);
    cursor: pointer;
    height: 3px;
    background: rgba(255, 255, 255, 0.1);
    border-radius: var(--radius-full);
  }

  .slider-val {
    color: var(--accent-cyan);
    font-size: 0.72rem;
    font-weight: 600;
    min-width: 42px;
  }

  .bulk-actions-group {
    display: flex;
    align-items: center;
    gap: 0.85rem;
    flex-wrap: wrap;
  }

  .toggle-checkbox {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.74rem;
    font-weight: 500;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
  }

  .toggle-checkbox input {
    accent-color: var(--accent-cyan);
    cursor: pointer;
  }

  .bulk-buttons {
    display: flex;
    gap: 0.3rem;
  }

  .btn-bulk {
    font-size: 0.7rem;
    font-weight: 600;
    padding: 0.25rem 0.55rem;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    cursor: pointer;
    transition: all 0.15s;
  }

  .btn-bulk:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .btn-bulk-reject:hover {
    background: rgba(244, 63, 94, 0.15);
    color: #FDA4AF;
    border-color: rgba(244, 63, 94, 0.3);
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
