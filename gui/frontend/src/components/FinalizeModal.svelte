<script>
  import { finalizeProject, getAppSettings } from '../lib/api.js';
  import { runBackgroundTask } from '../lib/tasks.js';

  export let isOpen = false;
  export let episodeId = 1;
  export let onClose = () => {};
  export let onFinalizeSuccess = (data) => {};

  let format = 'all';
  let punchIn = true;
  let createBundle = true;
  let bundleMode = 'full'; // 'full' or 'lightweight'

  let isSubmitting = false;
  let errorMsg = '';
  let resultData = null;

  let dialogEl;

  $: if (dialogEl) {
    if (isOpen && !dialogEl.open) {
      dialogEl.showModal();
      resultData = null;
      loadDefaults();
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function loadDefaults() {
    try {
      const cfg = await getAppSettings();
      if (cfg) {
        if (cfg.default_export_format) format = cfg.default_export_format;
        if (cfg.punch_in_zoom !== undefined) punchIn = cfg.punch_in_zoom;
      }
    } catch (err) {
      console.warn('Failed to load settings in FinalizeModal:', err);
    }
  }

  function formatBytes(bytes) {
    if (!bytes) return '';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
  }

  async function handleFinalize(runInBackground = false) {
    isSubmitting = true;
    errorMsg = '';

    if (runInBackground) {
      onClose();
    }

    runBackgroundTask({
      title: `Export Package (Ep #${episodeId})`,
      type: 'export',
      action: async (updateProgress) => {
        updateProgress('Assembling timeline files and assets...');
        return await finalizeProject(episodeId, format, bundleMode, 30.0);
      },
      onSuccess: (data) => {
        resultData = data;
        isSubmitting = false;
        onFinalizeSuccess(data);
      },
      onError: (err) => {
        errorMsg = err.message || String(err);
        isSubmitting = false;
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
        <span class="header-icon">📦</span>
        <div>
          <h2>Export Self-Contained Project Package</h2>
          <p class="modal-subtitle">Synthesize multi-track project with synchronized audio/video, relative media paths, and team bundle (.zip)</p>
        </div>
      </div>
      <button class="btn-close" on:click={onClose} aria-label="Close modal">✕</button>
    </div>

    {#if errorMsg}
      <div class="error-banner">
        ⚠️ {errorMsg}
      </div>
    {/if}

    {#if resultData}
      <div class="modal-body result-body">
        <div class="success-banner">
          <span class="success-icon">✓</span>
          <div>
            <h3>Self-Contained Package Generated!</h3>
            <p>{resultData.message}</p>
          </div>
        </div>

        <!-- Prominent Bundle Download Card -->
        {#if resultData.bundle_download_url}
          <div class="bundle-card">
            <div class="bundle-info">
              <span class="bundle-icon">📦</span>
              <div>
                <h4 class="bundle-title">Self-Contained Team Project (.zip)</h4>
                <p class="bundle-desc">
                  Includes timeline files, relative media paths, assets, and instructions for teammates.
                  {#if resultData.bundle_size_bytes}
                    <span class="bundle-size font-mono">({formatBytes(resultData.bundle_size_bytes)})</span>
                  {/if}
                </p>
              </div>
            </div>
            <a 
              href={resultData.bundle_download_url} 
              class="btn btn-bundle" 
              download
            >
              ⬇️ Download Project Package (.zip)
            </a>
          </div>
        {/if}

        <div class="output-files-list font-mono">
          {#if resultData.fcpxml_file}
            <div class="file-item">
              <span class="file-type">DaVinci / Premiere (.fcpxml):</span>
              <div class="file-action-row">
                <span class="file-path">{resultData.fcpxml_file}</span>
                {#if resultData.fcpxml_download_url}
                  <a href={resultData.fcpxml_download_url} class="file-download-link" download>Download</a>
                {/if}
              </div>
            </div>
          {/if}
          {#if resultData.kdenlive_file}
            <div class="file-item">
              <span class="file-type">Native Kdenlive (.kdenlive):</span>
              <div class="file-action-row">
                <span class="file-path">{resultData.kdenlive_file}</span>
                {#if resultData.kdenlive_download_url}
                  <a href={resultData.kdenlive_download_url} class="file-download-link" download>Download</a>
                {/if}
              </div>
            </div>
          {/if}
          {#if resultData.otio_file}
            <div class="file-item">
              <span class="file-type">OpenTimelineIO (.otio):</span>
              <div class="file-action-row">
                <span class="file-path">{resultData.otio_file}</span>
                {#if resultData.otio_download_url}
                  <a href={resultData.otio_download_url} class="file-download-link" download>Download</a>
                {/if}
              </div>
            </div>
          {/if}
          {#if resultData.youtube_file}
            <div class="file-item">
              <span class="file-type">YouTube Chapters:</span>
              <span class="file-path">{resultData.youtube_file}</span>
            </div>
          {/if}
        </div>

        {#if resultData.rendered_assets && resultData.rendered_assets.length > 0}
          <div class="assets-preview-box">
            <span class="preview-title">Generated Vector Branding Assets:</span>
            <div class="assets-tags">
              {#each resultData.rendered_assets as asset}
                <span class="asset-pill font-mono">{asset.split('/').pop()}</span>
              {/each}
            </div>
          </div>
        {/if}
      </div>

      <div class="modal-footer">
        <button class="btn btn-primary" on:click={onClose}>Done</button>
      </div>
    {:else}
      <div class="modal-body">
        <div class="form-group">
          <label for="exportFormat">Timeline Format</label>
          <select id="exportFormat" bind:value={format}>
            <option value="all">All Formats (.fcpxml + .kdenlive + .otio - Complete Interchange)</option>
            <option value="fcpxml">Apple Final Cut Pro XML (.fcpxml - DaVinci Resolve & Premiere Pro)</option>
            <option value="kdenlive">Native Kdenlive (.kdenlive MLT XML - Synchronized A1 + V1)</option>
            <option value="otio">OpenTimelineIO (.otio - Cross-NLE Interchange)</option>
            <option value="both">Kdenlive & OTIO (.kdenlive and .otio)</option>
          </select>
        </div>

        <div class="form-group check-group">
          <label class="toggle-checkbox" for="punchInCheck">
            <input id="punchInCheck" type="checkbox" bind:checked={punchIn} />
            <div>
              <span class="check-title">Alternating 110% Punch-In Zoom Cuts</span>
              <p class="check-desc">Applies Descript-style camera zooms on consecutive cuts to conceal jump cuts visually.</p>
            </div>
          </label>
        </div>

        <!-- Self-Contained Project Packaging Box -->
        <div class="packaging-box">
          <div class="package-header">
            <span class="check-title">📦 Self-Contained Portable Archive (.zip)</span>
            <p class="check-desc">
              All timeline files (.fcpxml, .kdenlive, .otio) are bundled with relative media paths, vector assets, and chapter metadata. Teammates can unzip and immediately begin editing in DaVinci Resolve, Premiere Pro, or Kdenlive without missing media errors.
            </p>
          </div>

          <div class="bundle-options">
            <label class="radio-option">
              <input type="radio" name="bundleMode" value="full" bind:group={bundleMode} />
              <div>
                <span class="radio-label">Full Portable Bundle (Includes Source Video)</span>
                <span class="radio-sub">100% self-contained. Teammates extract zip and immediately begin editing.</span>
              </div>
            </label>

            <label class="radio-option">
              <input type="radio" name="bundleMode" value="lightweight" bind:group={bundleMode} />
              <div>
                <span class="radio-label">Lightweight Bundle (Timelines & Assets Only)</span>
                <span class="radio-sub">Fastest sharing. Teammates place their existing video copy in the media/ folder.</span>
              </div>
            </label>
          </div>
        </div>
      </div>

      <div class="modal-footer">
        <button class="btn btn-secondary" on:click={onClose} disabled={isSubmitting}>
          {isSubmitting ? 'Run in Background & Close' : 'Cancel'}
        </button>
        {#if isSubmitting}
          <button class="btn btn-primary" disabled>
            <span class="spinner"></span> Packaging in Progress...
          </button>
        {:else}
          <button class="btn btn-secondary" on:click={() => handleFinalize(true)}>
            ⚡ Export in Background
          </button>
          <button class="btn btn-primary" on:click={() => handleFinalize(false)}>
            📦 Generate Package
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
    max-width: 620px;
    width: 92vw;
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

  .modal-body {
    padding: 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 1.25rem;
    max-height: 70vh;
    overflow-y: auto;
  }

  .error-banner {
    background: rgba(244, 63, 94, 0.15);
    border-bottom: 1px solid var(--accent-rose);
    color: #fecdd3;
    padding: 0.75rem 1.5rem;
    font-size: 0.85rem;
    font-weight: 500;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  label {
    font-size: 0.8rem;
    font-weight: 600;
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

  .toggle-checkbox {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    cursor: pointer;
  }

  .toggle-checkbox input[type="checkbox"] {
    margin-top: 0.25rem;
    width: 1.1rem;
    height: 1.1rem;
    accent-color: var(--accent-primary);
  }

  .check-title {
    font-size: 0.9rem;
    font-weight: 600;
    color: var(--text-primary);
    display: block;
  }

  .check-desc {
    font-size: 0.8rem;
    color: var(--text-secondary);
    margin-top: 0.15rem;
    line-height: 1.4;
  }

  /* Packaging section */
  .packaging-box {
    background: rgba(99, 102, 241, 0.08);
    border: 1px solid rgba(99, 102, 241, 0.3);
    border-radius: var(--radius-md);
    padding: 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
  }

  .bundle-options {
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    padding-left: 1.85rem;
    border-left: 2px solid rgba(99, 102, 241, 0.25);
    margin-top: 0.25rem;
  }

  .radio-option {
    display: flex;
    align-items: flex-start;
    gap: 0.65rem;
    cursor: pointer;
  }

  .radio-option input[type="radio"] {
    margin-top: 0.25rem;
    accent-color: var(--accent-primary);
  }

  .radio-label {
    font-size: 0.85rem;
    font-weight: 600;
    color: var(--text-primary);
    display: block;
  }

  .radio-sub {
    font-size: 0.75rem;
    color: var(--text-secondary);
    display: block;
  }

  /* Result body & bundle card */
  .success-banner {
    display: flex;
    align-items: center;
    gap: 1rem;
    background: rgba(16, 185, 129, 0.12);
    border: 1px solid rgba(16, 185, 129, 0.3);
    border-radius: var(--radius-md);
    padding: 1rem;
  }

  .success-icon {
    font-size: 1.75rem;
    color: var(--accent-emerald);
    font-weight: 800;
  }

  .success-banner h3 {
    font-size: 1rem;
    font-weight: 700;
    color: #a7f3d0;
  }

  .success-banner p {
    font-size: 0.8rem;
    color: var(--text-secondary);
  }

  .bundle-card {
    background: linear-gradient(135deg, rgba(16, 185, 129, 0.15) 0%, rgba(6, 182, 212, 0.1) 100%);
    border: 1px solid rgba(16, 185, 129, 0.4);
    border-radius: var(--radius-md);
    padding: 1.15rem;
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
  }

  .bundle-info {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
  }

  .bundle-icon {
    font-size: 1.6rem;
  }

  .bundle-title {
    font-size: 0.95rem;
    font-weight: 700;
    color: white;
  }

  .bundle-desc {
    font-size: 0.8rem;
    color: var(--text-secondary);
    margin-top: 0.2rem;
  }

  .bundle-size {
    color: var(--accent-emerald);
    font-weight: 700;
  }

  .btn-bundle {
    background: var(--accent-emerald);
    color: #064e3b;
    font-weight: 700;
    padding: 0.75rem 1.25rem;
    border-radius: var(--radius-md);
    text-align: center;
    text-decoration: none;
    box-shadow: 0 4px 14px rgba(16, 185, 129, 0.3);
    transition: all 0.2s ease;
  }

  .btn-bundle:hover {
    background: #34d399;
    transform: translateY(-1px);
    color: #022c22;
  }

  .output-files-list {
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
    background: rgba(0, 0, 0, 0.35);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.85rem;
  }

  .file-item {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .file-action-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .file-type {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--accent-cyan);
    text-transform: uppercase;
  }

  .file-path {
    font-size: 0.8rem;
    color: var(--text-secondary);
    word-break: break-all;
  }

  .file-download-link {
    font-size: 0.72rem;
    padding: 0.2rem 0.55rem;
    border-radius: var(--radius-sm);
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    text-decoration: none;
    white-space: nowrap;
    transition: all 0.2s ease;
  }

  .file-download-link:hover {
    background: var(--accent-primary);
    color: white;
  }

  .assets-preview-box {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .preview-title {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
  }

  .assets-tags {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .asset-pill {
    background: rgba(99, 102, 241, 0.15);
    border: 1px solid rgba(99, 102, 241, 0.3);
    color: #c7d2fe;
    font-size: 0.72rem;
    padding: 0.2rem 0.55rem;
    border-radius: var(--radius-full);
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 0.75rem;
    padding: 1.25rem 1.5rem;
    border-top: 1px solid var(--border-subtle);
    background: rgba(17, 24, 39, 0.5);
  }

  .btn {
    padding: 0.65rem 1.25rem;
    border-radius: var(--radius-md);
    font-size: 0.9rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
  }

  .btn-secondary {
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .btn-secondary:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.15);
    color: var(--text-primary);
  }

  .btn-primary {
    background: var(--accent-primary);
    color: white;
    box-shadow: var(--shadow-glow);
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-primary-hover);
    transform: translateY(-1px);
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .spinner {
    display: inline-block;
    width: 1rem;
    height: 1rem;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-radius: 50%;
    border-top-color: white;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }
</style>
