<script>
  import { renderMp4, getAppSettings } from '../lib/api.js';
  import { runBackgroundTask } from '../lib/tasks.js';

  export let isOpen = false;
  export let episodeId = 1;
  export let onClose = () => {};
  export let onRenderSuccess = (data) => {};

  let quality = 'draft';
  let isRendering = false;
  let errorMsg = '';
  let renderResult = null;

  let dialogEl;

  $: if (dialogEl) {
    if (isOpen && !dialogEl.open) {
      dialogEl.showModal();
      renderResult = null;
      errorMsg = '';
      loadQualityDefault();
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function loadQualityDefault() {
    try {
      const cfg = await getAppSettings();
      if (cfg && cfg.default_render_quality) {
        quality = cfg.default_render_quality;
      }
    } catch (err) {
      console.warn('Failed to load default render quality:', err);
    }
  }

  async function handleRender(runInBackground = false) {
    isRendering = true;
    errorMsg = '';

    if (runInBackground) {
      onClose();
    }

    runBackgroundTask({
      title: `Render MP4 (Ep #${episodeId})`,
      type: 'render',
      action: async (updateProgress) => {
        updateProgress(`Splicing segments & encoding (${quality})...`);
        return await renderMp4(episodeId, quality);
      },
      onSuccess: (data) => {
        renderResult = data;
        isRendering = false;
        onRenderSuccess(data);
      },
      onError: (err) => {
        errorMsg = err.message || String(err);
        isRendering = false;
      }
    });
  }

  function handleBackdropClick(e) {
    if (e.target === dialogEl) {
      onClose();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<dialog 
  bind:this={dialogEl} 
  on:close={onClose} 
  on:click={handleBackdropClick}
  class="studio-modal"
>
  <div class="modal-card">
    <div class="modal-header">
      <div class="header-title-group">
        <span class="header-icon">🎥</span>
        <div>
          <h2>Headless FFmpeg MP4 Render</h2>
          <p class="modal-subtitle">Directly splice kept clips and burn in lower-thirds with zero external NLE</p>
        </div>
      </div>
      <button class="btn-close" on:click={onClose} aria-label="Close modal">✕</button>
    </div>

    {#if errorMsg}
      <div class="error-banner">
        ⚠️ {errorMsg}
      </div>
    {/if}

    {#if renderResult}
      <div class="modal-body">
        <div class="success-banner">
          <span class="success-icon">✓</span>
          <div>
            <h3>Video Rendered Successfully!</h3>
            <p>Ready to review or share with stakeholders.</p>
          </div>
        </div>

        <div class="result-details font-mono">
          <div class="detail-row">
            <span class="label">Rendered MP4:</span>
            <span class="val">{renderResult.output_file}</span>
          </div>
          <div class="detail-row">
            <span class="label">Duration:</span>
            <span class="val">{renderResult.duration}</span>
          </div>
          <div class="detail-row">
            <span class="label">Audio Crossfade:</span>
            <span class="val">10ms (Zero Click Pop Protection)</span>
          </div>
        </div>
      </div>

      <div class="modal-footer">
        <button class="btn btn-primary" on:click={onClose}>Done</button>
      </div>
    {:else}
      <div class="modal-body">
        <div class="render-info-box">
          <p>
            FFmpeg will extract all kept speech segments, apply <strong>10ms micro-crossfades</strong> to prevent cut pops, and superimpose the transparent branding lower thirds.
          </p>
        </div>

        <div class="form-group">
          <label for="renderQuality">Encoding Quality</label>
          <select id="renderQuality" bind:value={quality}>
            <option value="draft">Fast Draft (Ultrafast preset - Instant review)</option>
            <option value="high">High Quality (Medium preset, CRF 20 - Broadcast master)</option>
          </select>
        </div>
      </div>

      <div class="modal-footer">
        <button class="btn btn-secondary" on:click={onClose} disabled={isRendering}>
          {isRendering ? 'Run in Background & Close' : 'Cancel'}
        </button>
        {#if isRendering}
          <button class="btn btn-accent" disabled>
            <span class="spinner"></span> Rendering in Progress...
          </button>
        {:else}
          <button class="btn btn-secondary" on:click={() => handleRender(true)}>
            ⚡ Render in Background
          </button>
          <button class="btn btn-accent" on:click={() => handleRender(false)}>
            🎥 Start MP4 Render
          </button>
        {/if}
      </div>
    {/if}
  </div>
</dialog>

<style>
  .studio-modal {
    margin: auto;
    border: none;
    background: transparent;
    padding: 0;
    max-width: 580px;
    width: 90vw;
    outline: none;
  }

  .studio-modal::backdrop {
    background: rgba(0, 0, 0, 0.75);
    backdrop-filter: blur(8px);
  }

  .modal-card {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-lg);
    overflow: hidden;
    color: var(--text-primary);
  }

  .modal-header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    padding: 1.25rem 1.5rem;
    border-bottom: 1px solid var(--border-subtle);
    background: rgba(17, 24, 39, 0.95);
  }

  .header-title-group {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }

  .header-icon {
    font-size: 1.6rem;
  }

  h2 {
    font-size: 1.15rem;
    font-weight: 700;
  }

  .modal-subtitle {
    font-size: 0.78rem;
    color: var(--text-secondary);
  }

  .btn-close {
    font-size: 1.2rem;
    color: var(--text-muted);
  }

  .error-banner {
    background: rgba(244, 63, 94, 0.15);
    border-bottom: 1px solid rgba(244, 63, 94, 0.3);
    color: #FDA4AF;
    font-size: 0.85rem;
    padding: 0.6rem 1.5rem;
  }

  .modal-body {
    padding: 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
  }

  .render-info-box {
    background: rgba(6, 182, 212, 0.08);
    border: 1px solid rgba(6, 182, 212, 0.25);
    border-radius: var(--radius-md);
    padding: 0.85rem 1rem;
    font-size: 0.82rem;
    color: #A5F3FC;
    line-height: 1.5;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  label {
    font-size: 0.75rem;
    font-weight: 700;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  select {
    appearance: none;
    -webkit-appearance: none;
    -moz-appearance: none;
    background-color: #0E1320;
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 24 24' fill='none' stroke='%2394A3B8' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'%3E%3C/polyline%3E%3C/svg%3E");
    background-repeat: no-repeat;
    background-position: right 0.85rem center;
    background-size: 1rem;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.65rem 2.5rem 0.65rem 0.85rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.9rem;
    outline: none;
    cursor: pointer;
    color-scheme: dark;
  }

  select:focus {
    border-color: var(--accent-primary);
    box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.25);
  }

  select option {
    background-color: #0E1320;
    color: #F8FAFC;
  }

  .success-banner {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    background: rgba(16, 185, 129, 0.15);
    border: 1px solid rgba(16, 185, 129, 0.3);
    padding: 1rem;
    border-radius: var(--radius-md);
  }

  .success-icon {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--accent-emerald);
    color: white;
    display: flex;
    align-items: center;
    justify-content: center;
    font-weight: 700;
  }

  .result-details {
    background: rgba(0, 0, 0, 0.4);
    border-radius: var(--radius-md);
    padding: 0.85rem;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    font-size: 0.82rem;
  }

  .detail-row {
    display: flex;
    gap: 0.5rem;
  }

  .label {
    color: var(--accent-cyan);
    font-weight: 700;
  }

  .val {
    color: var(--text-primary);
    word-break: break-all;
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 0.75rem;
    padding: 1rem 1.5rem;
    background: rgba(17, 24, 39, 0.95);
    border-top: 1px solid var(--border-subtle);
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.6rem 1.2rem;
    border-radius: var(--radius-md);
    font-size: 0.85rem;
    font-weight: 600;
  }

  .btn-secondary {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .btn-accent {
    background: linear-gradient(135deg, #06B6D4, #0891B2);
    color: white;
  }
  .btn-accent:hover:not(:disabled) {
    filter: brightness(1.1);
  }
  .btn-accent:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .btn-primary {
    background: linear-gradient(135deg, var(--accent-primary), var(--accent-primary-hover));
    color: white;
  }

  .spinner {
    width: 14px;
    height: 14px;
    border: 2px solid white;
    border-top-color: transparent;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
