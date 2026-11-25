<script>
  import {
    generateShorts,
    saveShorts,
    renderShorts,
    mapEditedToSource,
    listenTauriEvent,
  } from '../lib/api.js';
  import { runBackgroundTask } from '../lib/tasks.js';
  import { formatDuration } from '../lib/utils.js';

  export let episodeId = 1;
  export let shorts = [];
  export let finalDurationSec = 0;
  export let onShortsChange = (updated) => {};
  export let onPreviewShort = (sourceStartSec) => {};

  let targetCount = 5;
  let layout = 'vertical_blur';
  let burnCaptions = true;
  let loudnorm = true;

  let isDetecting = false;
  let isRendering = false;
  let errorMsg = '';
  let lastExportResult = null;

  // Custom Short form
  let showAddForm = false;
  let newTitle = '';
  let newStart = 0;
  let newEnd = 45;

  $: selectedCount = shorts.filter((s) => s.selected).length;

  async function handleAutoDetect() {
    isDetecting = true;
    errorMsg = '';
    try {
      const detected = await generateShorts(episodeId, targetCount);
      onShortsChange(detected);
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isDetecting = false;
    }
  }

  async function persist(updated) {
    errorMsg = '';
    try {
      const saved = await saveShorts(episodeId, updated);
      onShortsChange(saved);
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function handleToggleSelect(clipId) {
    const updated = shorts.map((s) =>
      s.id === clipId ? { ...s, selected: !s.selected } : s
    );
    await persist(updated);
  }

  async function handleDelete(clipId) {
    const updated = shorts.filter((s) => s.id !== clipId);
    await persist(updated);
  }

  async function handleUpdateClip(clip) {
    const start = Math.max(0, Number(clip.start_sec) || 0);
    const end = Math.max(start + 1, Number(clip.end_sec) || start + 30);
    const updated = shorts.map((s) =>
      s.id === clip.id
        ? { ...s, title: clip.title, start_sec: start, end_sec: end, duration_sec: end - start }
        : s
    );
    await persist(updated);
  }

  async function handleAddCustom() {
    const s = Math.max(0, Number(newStart) || 0);
    const e = Math.max(s + 5, Number(newEnd) || s + 45);
    const nextClip = {
      id: shorts.length + 1,
      title: newTitle.trim() || `Custom Short #${shorts.length + 1}`,
      hook: '',
      reason: 'Manually defined clip on edited timeline',
      score: 100,
      start_sec: s,
      end_sec: e,
      duration_sec: e - s,
      selected: true,
    };
    await persist([...shorts, nextClip]);
    newTitle = '';
    showAddForm = false;
  }

  async function handlePreview(clip) {
    try {
      const srcTime = await mapEditedToSource(episodeId, clip.start_sec);
      onPreviewShort(srcTime);
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function handleBatchRender() {
    if (selectedCount === 0) {
      errorMsg = 'Select at least one Short clip to export.';
      return;
    }
    isRendering = true;
    errorMsg = '';
    lastExportResult = null;

    runBackgroundTask({
      title: `Export ${selectedCount} Shorts (Ep #${episodeId})`,
      type: 'render',
      action: async (updateProgress) => {
        updateProgress(`Preparing ${selectedCount} post-cut Shorts...`, 0);
        const unlisten = await listenTauriEvent('shorts-progress', (p) => {
          if (p && Number(p.episode_id) === Number(episodeId)) {
            updateProgress(p.stage || 'Rendering Shorts...', p.percent ?? 0);
          }
        });
        try {
          const res = await renderShorts(episodeId, {
            layout,
            burnCaptions,
            loudnorm,
          });
          return {
            ...res,
            output_path: res.output_dir,
          };
        } finally {
          unlisten();
        }
      },
      onSuccess: (res) => {
        lastExportResult = res;
        isRendering = false;
      },
      onError: (err) => {
        errorMsg = err.message || String(err);
        isRendering = false;
      },
    });
  }
</script>

<section class="shorts-studio">
  <!-- Top Action Bar -->
  <div class="shorts-toolbar">
    <div class="toolbar-left">
      <div class="title-col">
        <h2>Short-Form Studio <span class="badge-count">{shorts.length}</span></h2>
        <p class="sub-hint">
          Generated from your <strong>cleaned post-cut timeline</strong> ({formatDuration(finalDurationSec)}) — all approved silences and glitches are automatically excluded.
        </p>
      </div>
    </div>

    <div class="toolbar-actions">
      <select class="count-select" bind:value={targetCount} disabled={isDetecting} title="Number of Shorts to detect">
        <option value={3}>3 Shorts</option>
        <option value={5}>5 Shorts</option>
        <option value={8}>8 Shorts</option>
      </select>

      <button class="btn-ai" on:click={handleAutoDetect} disabled={isDetecting}>
        {#if isDetecting}
          <span class="spinner"></span> Analyzing Cleaned Episode...
        {:else}
          ✨ Auto-Detect Shorts (Gemini)
        {/if}
      </button>

      <button class="btn-ghost" on:click={() => (showAddForm = !showAddForm)}>
        {showAddForm ? '✕ Close' : '+ Custom Short'}
      </button>
    </div>
  </div>

  {#if errorMsg}
    <div class="error-banner">⚠️ {errorMsg}</div>
  {/if}

  {#if showAddForm}
    <div class="custom-short-form">
      <input type="text" placeholder="Clip Title (e.g. Key Advice on Red Flags)" bind:value={newTitle} class="input-title" />
      <label class="num-field">
        <span>Start (edited sec)</span>
        <input type="number" min="0" step="1" bind:value={newStart} />
      </label>
      <label class="num-field">
        <span>End (edited sec)</span>
        <input type="number" min="1" step="1" bind:value={newEnd} />
      </label>
      <button class="btn-ai" on:click={handleAddCustom}>Add Clip</button>
    </div>
  {/if}

  <!-- Export Configuration Bar -->
  {#if shorts.length > 0}
    <div class="export-bar">
      <div class="export-options">
        <label class="opt-group">
          <span>Aspect Layout</span>
          <select bind:value={layout} disabled={isRendering}>
            <option value="vertical_blur">9:16 Vertical — Blurred Fit (Best for Slides / Webinars)</option>
            <option value="vertical_crop">9:16 Vertical — Full Portrait Center Crop</option>
            <option value="square">1:1 Square (LinkedIn / Instagram Feed)</option>
            <option value="landscape">16:9 Landscape (YouTube Highlights)</option>
          </select>
        </label>

        <label class="check-pill">
          <input type="checkbox" bind:checked={burnCaptions} disabled={isRendering} />
          <span>Burn-In Captions</span>
        </label>

        <label class="check-pill">
          <input type="checkbox" bind:checked={loudnorm} disabled={isRendering} />
          <span>-14 LUFS Leveling</span>
        </label>
      </div>

      <button class="btn-export-shorts" on:click={handleBatchRender} disabled={isRendering || selectedCount === 0}>
        {#if isRendering}
          <span class="spinner"></span> Exporting in Background...
        {:else}
          🚀 Export Selected Shorts ({selectedCount})
        {/if}
      </button>
    </div>
  {/if}

  {#if lastExportResult}
    <div class="export-success-box font-mono">
      <div class="success-head">✓ Exported {lastExportResult.rendered?.length || 0} Short clips to <strong>{lastExportResult.output_dir}</strong></div>
      <div class="exported-list">
        {#each lastExportResult.rendered || [] as item}
          <div class="exported-row">🎬 {item.title} ({item.duration_sec.toFixed(1)}s) → {item.output_path}</div>
        {/each}
      </div>
    </div>
  {/if}

  <!-- Shorts Cards Grid -->
  {#if shorts.length === 0}
    <div class="empty-shorts">
      <div class="empty-icon">📱</div>
      <h3>No Short-Form Clips Yet</h3>
      <p>Finish toggling your editorial cuts above, then click <strong>✨ Auto-Detect Shorts</strong> to let Gemini pull the strongest 30–75s clips from your cleaned episode.</p>
    </div>
  {:else}
    <div class="shorts-grid">
      {#each shorts as clip (clip.id)}
        <div class="short-card" class:selected={clip.selected}>
          <div class="card-top">
            <label class="select-check">
              <input type="checkbox" checked={clip.selected} on:change={() => handleToggleSelect(clip.id)} />
              <span class="clip-num font-mono">#{clip.id}</span>
            </label>
            <span class="score-pill font-mono">Score {clip.score}/100</span>
            <span class="dur-pill font-mono">{formatDuration(clip.end_sec - clip.start_sec)}</span>
            <button class="btn-del" on:click={() => handleDelete(clip.id)} title="Delete Short">🗑</button>
          </div>

          <input
            class="clip-title-input"
            type="text"
            bind:value={clip.title}
            on:blur={() => handleUpdateClip(clip)}
          />

          {#if clip.hook}
            <p class="clip-hook">“{clip.hook}”</p>
          {/if}
          {#if clip.reason}
            <p class="clip-reason">{clip.reason}</p>
          {/if}

          <div class="bounds-row">
            <label class="bound-field font-mono">
              <span>Start</span>
              <input type="number" step="0.5" min="0" bind:value={clip.start_sec} on:change={() => handleUpdateClip(clip)} />
            </label>
            <span class="arrow">→</span>
            <label class="bound-field font-mono">
              <span>End</span>
              <input type="number" step="0.5" min="1" bind:value={clip.end_sec} on:change={() => handleUpdateClip(clip)} />
            </label>
            <button class="btn-preview" on:click={() => handlePreview(clip)}>
              ▶ Preview
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .shorts-studio {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .shorts-toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 1rem;
    padding: 1rem 1.25rem;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }

  .title-col h2 {
    font-size: 1rem;
    font-weight: 700;
    color: var(--text-primary);
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0;
  }

  .badge-count {
    background: rgba(99, 102, 241, 0.2);
    color: #a5b4fc;
    font-size: 0.72rem;
    padding: 0.1rem 0.5rem;
    border-radius: 999px;
  }

  .sub-hint {
    font-size: 0.78rem;
    color: var(--text-secondary);
    margin: 0.25rem 0 0 0;
  }

  .toolbar-actions {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
  }

  select,
  input[type='text'],
  input[type='number'] {
    background: #0e1320;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    padding: 0.45rem 0.7rem;
    font-size: 0.82rem;
    color-scheme: dark;
  }

  .btn-ai {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    background: linear-gradient(135deg, #6366f1, #8b5cf6);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.5rem 0.95rem;
    font-size: 0.82rem;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-ai:disabled,
  .btn-export-shorts:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .btn-ghost {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    padding: 0.48rem 0.85rem;
    font-size: 0.8rem;
    cursor: pointer;
  }

  .btn-ghost:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.1);
  }

  .error-banner {
    background: rgba(244, 63, 94, 0.14);
    border: 1px solid rgba(244, 63, 94, 0.35);
    color: #fda4af;
    border-radius: var(--radius-md);
    padding: 0.7rem 1rem;
    font-size: 0.82rem;
  }

  .custom-short-form {
    display: flex;
    align-items: flex-end;
    gap: 0.75rem;
    flex-wrap: wrap;
    padding: 0.9rem 1.1rem;
    background: rgba(99, 102, 241, 0.06);
    border: 1px solid rgba(99, 102, 241, 0.25);
    border-radius: var(--radius-md);
  }

  .input-title {
    flex: 1;
    min-width: 220px;
  }

  .num-field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .num-field input {
    width: 90px;
  }

  .export-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.9rem;
    padding: 0.85rem 1.15rem;
    background: rgba(16, 185, 129, 0.07);
    border: 1px solid rgba(16, 185, 129, 0.28);
    border-radius: var(--radius-md);
  }

  .export-options {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 1rem;
  }

  .opt-group {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.78rem;
    color: var(--text-secondary);
  }

  .check-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.8rem;
    color: var(--text-primary);
    cursor: pointer;
  }

  .btn-export-shorts {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    background: linear-gradient(135deg, #10b981, #059669);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.55rem 1.1rem;
    font-size: 0.84rem;
    font-weight: 700;
    cursor: pointer;
  }

  .export-success-box {
    background: rgba(16, 185, 129, 0.1);
    border: 1px solid rgba(16, 185, 129, 0.3);
    border-radius: var(--radius-md);
    padding: 0.85rem 1rem;
    font-size: 0.76rem;
    color: #a7f3d0;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .exported-row {
    color: #cbd5e1;
    word-break: break-all;
  }

  .empty-shorts {
    text-align: center;
    padding: 2.5rem 1.5rem;
    background: var(--bg-surface);
    border: 1px dashed var(--border-subtle);
    border-radius: var(--radius-md);
    color: var(--text-secondary);
  }

  .empty-icon {
    font-size: 2rem;
    margin-bottom: 0.5rem;
  }

  .empty-shorts h3 {
    margin: 0 0 0.4rem 0;
    color: var(--text-primary);
    font-size: 1rem;
  }

  .empty-shorts p {
    font-size: 0.84rem;
    max-width: 520px;
    margin: 0 auto;
    line-height: 1.5;
  }

  .shorts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 0.9rem;
  }

  .short-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.95rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.55rem;
  }

  .short-card.selected {
    border-left-color: #10b981;
    background: rgba(16, 185, 129, 0.04);
  }

  .card-top {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .select-check {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    cursor: pointer;
    font-weight: 700;
    color: var(--text-primary);
    font-size: 0.78rem;
  }

  .score-pill {
    font-size: 0.7rem;
    padding: 0.15rem 0.45rem;
    border-radius: 999px;
    background: rgba(99, 102, 241, 0.2);
    color: #c7d2fe;
  }

  .dur-pill {
    font-size: 0.7rem;
    padding: 0.15rem 0.45rem;
    border-radius: 999px;
    background: rgba(34, 211, 238, 0.14);
    color: #67e8f9;
    margin-right: auto;
  }

  .btn-del {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 0.85rem;
  }

  .btn-del:hover {
    color: #f87171;
  }

  .clip-title-input {
    font-weight: 600;
    font-size: 0.88rem;
    width: 100%;
  }

  .clip-hook {
    font-size: 0.78rem;
    color: #e2e8f0;
    font-style: italic;
    margin: 0;
    line-height: 1.4;
  }

  .clip-reason {
    font-size: 0.75rem;
    color: var(--text-secondary);
    margin: 0;
    line-height: 1.4;
  }

  .bounds-row {
    display: flex;
    align-items: flex-end;
    gap: 0.5rem;
    margin-top: 0.25rem;
  }

  .bound-field {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    font-size: 0.68rem;
    color: var(--text-muted);
  }

  .bound-field input {
    width: 78px;
    padding: 0.3rem 0.45rem;
    font-size: 0.76rem;
  }

  .arrow {
    color: var(--text-muted);
    padding-bottom: 0.35rem;
  }

  .btn-preview {
    margin-left: auto;
    background: rgba(99, 102, 241, 0.18);
    border: 1px solid rgba(99, 102, 241, 0.35);
    color: #c7d2fe;
    border-radius: var(--radius-sm);
    padding: 0.38rem 0.75rem;
    font-size: 0.76rem;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-preview:hover {
    background: rgba(99, 102, 241, 0.3);
  }

  .spinner {
    width: 13px;
    height: 13px;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-top-color: #fff;
    border-radius: 50%;
    display: inline-block;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }
</style>
