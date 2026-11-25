<script>
  import ActivityHub from './ActivityHub.svelte';

  export let seriesName = 'GFG Studio';
  export let episodeTitle = 'Review Session';
  export let currentEpisodeId = null;
  export let episodesList = [];
  export let isFinalized = false;
  export let onSelectEpisode = (id) => {};
  export let onOpenIngest = () => {};
  export let onOpenFinalize = () => {};
  export let onOpenRender = () => {};
  export let onOpenSettings = () => {};
</script>

<header class="studio-header">
  <div class="header-inner">
    <div class="brand-section">
      <div class="brand-badge">
        <div class="reel-icon">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="10"></circle>
            <circle cx="12" cy="12" r="3"></circle>
            <line x1="12" y1="2" x2="12" y2="5"></line>
            <line x1="12" y1="19" x2="12" y2="22"></line>
            <line x1="2" y1="12" x2="5" y2="12"></line>
            <line x1="19" y1="12" x2="22" y2="12"></line>
          </svg>
        </div>
        <span class="brand-name">GFG Studio</span>
      </div>

      <div class="divider"></div>

      <div class="episode-info">
        {#if episodesList && episodesList.length > 0}
          <div class="episode-dropdown-wrap">
            <select 
              class="episode-select" 
              value={currentEpisodeId ?? ''} 
              on:change={(e) => {
                const val = e.target.value;
                onSelectEpisode(val === '' ? null : Number(val));
              }}
            >
              <option value="">No Session Active</option>
              {#each episodesList as ep}
                <option value={ep.episode_id}>
                  Ep #{ep.episode_id}: {ep.title}
                </option>
              {/each}
            </select>
          </div>
        {:else}
          <span class="episode-title">{episodeTitle}</span>
        {/if}
        <span class="series-tag">{seriesName}</span>
      </div>
    </div>

    <div class="actions-section">
      <!-- Non-disruptive Background Task Visual Cue Hub -->
      <ActivityHub />

      <div class="divider-sm"></div>

      {#if currentEpisodeId}
        <div class="status-pill {isFinalized ? 'status-finalized' : 'status-review'}">
          <span class="pulse-dot"></span>
          {isFinalized ? 'Finalized' : 'In Review'}
        </div>
      {/if}

      <button class="btn btn-ghost" on:click={onOpenIngest} title="Ingest new raw recording or transcript">
        <span>+</span> Upload
      </button>

      {#if currentEpisodeId}
        <button class="btn btn-ghost" on:click={onOpenRender} title="Quick render MP4 with FFmpeg">
          <span>🎥</span> Render
        </button>

        <button class="btn btn-primary" on:click={onOpenFinalize} title="Export self-contained project package (.zip)">
          <span>📦</span> Export Package
        </button>
      {/if}

      <button class="btn btn-icon" on:click={onOpenSettings} title="Studio Settings & Config" aria-label="Studio Settings">
        <span class="gear-icon">⚙️</span>
      </button>
    </div>
  </div>
</header>

<style>
  .studio-header {
    position: sticky;
    top: 0;
    z-index: 50;
    background: rgba(9, 12, 21, 0.85);
    backdrop-filter: blur(16px);
    border-bottom: 1px solid var(--border-subtle);
    padding: 0.65rem 1.75rem;
  }

  .header-inner {
    max-width: 1560px;
    margin: 0 auto;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
  }

  .brand-section {
    display: flex;
    align-items: center;
    gap: 1rem;
  }

  .brand-badge {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .reel-icon {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    background: linear-gradient(135deg, var(--accent-primary), var(--accent-cyan));
    display: flex;
    align-items: center;
    justify-content: center;
    color: white;
  }

  .brand-name {
    font-weight: 700;
    font-size: 0.92rem;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .divider {
    width: 1px;
    height: 20px;
    background: var(--border-subtle);
  }

  .episode-info {
    display: flex;
    align-items: baseline;
    gap: 0.6rem;
  }

  .episode-title {
    font-size: 0.95rem;
    font-weight: 600;
    color: var(--text-primary);
    max-width: 380px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .series-tag {
    font-size: 0.68rem;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .actions-section {
    display: flex;
    align-items: center;
    gap: 0.65rem;
  }

  .status-pill {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.25rem 0.65rem;
    border-radius: var(--radius-full);
    font-size: 0.7rem;
    font-weight: 600;
  }

  .status-finalized {
    background: rgba(16, 185, 129, 0.12);
    color: #34D399;
    border: 1px solid rgba(16, 185, 129, 0.25);
  }

  .status-review {
    background: rgba(245, 158, 11, 0.12);
    color: #FBBF24;
    border: 1px solid rgba(245, 158, 11, 0.25);
  }

  .pulse-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.4rem 0.85rem;
    font-size: 0.8rem;
    font-weight: 600;
    border-radius: var(--radius-md);
    transition: all 0.15s ease;
  }

  .btn-ghost {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .btn-ghost:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    border-color: var(--border-hover);
  }

  .btn-primary {
    background: var(--accent-primary);
    color: white;
  }

  .btn-primary:hover {
    background: var(--accent-primary-hover);
  }

  .btn-icon {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    padding: 0.4rem 0.6rem;
  }

  .btn-icon:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    border-color: var(--border-hover);
  }

  .gear-icon {
    font-size: 0.95rem;
    line-height: 1;
  }

  .divider-sm {
    width: 1px;
    height: 16px;
    background: var(--border-subtle);
    margin: 0 0.15rem;
  }

  .episode-dropdown-wrap {
    display: inline-flex;
    align-items: center;
  }

  .episode-select {
    appearance: none;
    -webkit-appearance: none;
    -moz-appearance: none;
    background-color: #0E1320;
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='14' height='14' viewBox='0 0 24 24' fill='none' stroke='%2394A3B8' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'%3E%3C/polyline%3E%3C/svg%3E");
    background-repeat: no-repeat;
    background-position: right 0.6rem center;
    background-size: 0.85rem;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 0.25rem 1.8rem 0.25rem 0.6rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.85rem;
    font-weight: 600;
    cursor: pointer;
    color-scheme: dark;
    max-width: 320px;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: all 0.2s ease;
  }

  .episode-select:focus {
    border-color: var(--accent-primary);
    outline: none;
  }

  .episode-select option {
    background-color: #0E1320;
    color: #F8FAFC;
  }
</style>
