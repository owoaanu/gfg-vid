<script>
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
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function handleRender() {
    isRendering = true;
    errorMsg = '';

    try {
      const res = await fetch(`/api/render?episode_id=${episodeId}&quality=${quality}`, {
        method: 'POST'
      });
      if (!res.ok) {
        const err = await res.json();
        throw new Error(err.detail || 'FFmpeg rendering failed');
      }

      renderResult = await res.json();
      onRenderSuccess(renderResult);
    } catch (err) {
      errorMsg = err.message;
    } finally {
      isRendering = false;
    }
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
        <button class="btn btn-secondary" on:click={onClose} disabled={isRendering}>Cancel</button>
        <button class="btn btn-accent" on:click={handleRender} disabled={isRendering}>
          {#if isRendering}
            <span class="spinner"></span> Rendering with FFmpeg...
          {:else}
            🎥 Start MP4 Render
          {/if}
        </button>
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
