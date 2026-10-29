<script>
  import { onMount } from 'svelte';
  import { listInputFiles, listEpisodes, pickFile, uploadFile, ingestEpisode, getAppSettings, logToTerminal } from '../lib/api.js';
  import { showBlockingLoader, hideBlockingLoader } from '../lib/tasks.js';

  export let isOpen = false;
  export let onClose = () => {};
  export let onIngestSuccess = (data) => {};

  let episodeId = 1;
  let title = '';
  let seriesName = 'Video Studio';
  let primarySpeaker = '';
  let primarySpeakerTitle = '';

  let videoFile = '';
  let vttFile = '';
  let editorialMode = 'descript_aggressive';
  let minSilenceSec = 1.5;

  let availableVideos = [];
  let availableTranscripts = [];

  let isSubmitting = false;
  let errorMsg = '';

  let dialogEl;

  $: if (dialogEl) {
    if (isOpen && !dialogEl.open) {
      dialogEl.showModal();
      fetchFiles();
      determineNextEpisodeId();
      loadDefaultSettings();
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function loadDefaultSettings() {
    try {
      const cfg = await getAppSettings();
      if (cfg) {
        if (cfg.project_name) seriesName = cfg.project_name;
        if (cfg.default_speaker_name && !primarySpeaker) primarySpeaker = cfg.default_speaker_name;
        if (cfg.default_speaker_title && !primarySpeakerTitle) primarySpeakerTitle = cfg.default_speaker_title;
        if (cfg.min_silence_sec) minSilenceSec = cfg.min_silence_sec;
      }
    } catch (err) {
      console.warn('Failed loading app settings into IngestModal:', err);
    }
  }

  async function fetchFiles() {
    try {
      const data = await listInputFiles();
      availableVideos = data.videos || [];
      availableTranscripts = data.transcripts || [];
    } catch (err) {
      console.error(err);
    }
  }

  async function determineNextEpisodeId() {
    try {
      const data = await listEpisodes();
      if (data.episodes && data.episodes.length > 0) {
        const validIds = data.episodes.map(e => e.episode_id).filter(id => id < 90);
        const maxId = validIds.length > 0 ? Math.max(...validIds) : 0;
        episodeId = maxId + 1;
      } else {
        episodeId = 1;
      }
    } catch (err) {
      console.error(err);
      episodeId = 1;
    }
  }

  function parseMetadataFromPath(filepath, isVideo = true) {
    if (!filepath) return;
    const filename = filepath.split('/').pop().split('\\').pop();
    
    // Auto-detect Episode Number
    const epMatch = filename.match(/(?:episode|ep)[_.\s-]*(\d+)/i);
    if (epMatch && epMatch[1]) {
      episodeId = parseInt(epMatch[1], 10);
    }

    // Auto-populate Title if empty
    if (!title) {
      if (isVideo) {
        title = filename.replace(/\.[^/.]+$/, '').replace(/[_\-]/g, ' ').trim();
      } else {
        title = filename.replace(/\.[^/.]+$/, '').replace(/(transcript|webvtt|vtt)/gi, '').replace(/[_\-]/g, ' ').trim();
      }
    }
  }

  async function selectNativeVideo() {
    errorMsg = '';
    try {
      const selected = await pickFile('Select Video File', ['mp4', 'mov', 'mkv', 'webm']);
      if (selected) {
        videoFile = selected;
        parseMetadataFromPath(selected, true);
      }
    } catch (err) {
      errorMsg = `Failed to open file picker: ${err.message || err}`;
    }
  }

  async function selectNativeVtt() {
    errorMsg = '';
    try {
      const selected = await pickFile('Select WebVTT Transcript File', ['vtt']);
      if (selected) {
        vttFile = selected;
        parseMetadataFromPath(selected, false);
      }
    } catch (err) {
      errorMsg = `Failed to open file picker: ${err.message || err}`;
    }
  }

  function handleVideoDrop(e) {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files[0]) {
      const file = e.dataTransfer.files[0];
      // In Tauri / desktop webview, file.path contains the local disk path
      if (file.path) {
        videoFile = file.path;
        parseMetadataFromPath(file.path, true);
      } else {
        uploadFallback(file, 'video');
      }
    }
  }

  function handleVttDrop(e) {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files[0]) {
      const file = e.dataTransfer.files[0];
      if (file.path) {
        vttFile = file.path;
        parseMetadataFromPath(file.path, false);
      } else {
        uploadFallback(file, 'vtt');
      }
    }
  }

  async function uploadFallback(file, type) {
    errorMsg = '';
    try {
      logToTerminal('INFO', `Drag-dropped file lacks path, importing natively: ${file.name}`, 'FALLBACK');
      const data = await uploadFile(file);
      if (type === 'video') {
        videoFile = data.filepath;
        parseMetadataFromPath(data.filename, true);
      } else {
        vttFile = data.filepath;
        parseMetadataFromPath(data.filename, false);
      }
    } catch (err) {
      errorMsg = `Failed to process ${type}: ${err.message || err}`;
    }
  }

  async function handleIngest() {
    if (!title) {
      errorMsg = 'Please enter an episode title';
      return;
    }
    if (!videoFile || !vttFile) {
      errorMsg = 'Please select both a video file and a WebVTT transcript file';
      return;
    }

    const epNum = (episodeId === null || episodeId === undefined || episodeId === '') ? 1 : Number(episodeId);
    if (isNaN(epNum) || epNum < 0) {
      errorMsg = 'Please enter a valid episode number (0 or higher)';
      return;
    }

    errorMsg = '';
    isSubmitting = true;

    try {
      const payload = {
        episode_id: epNum,
        title,
        series_name: seriesName,
        primary_speaker: primarySpeaker,
        primary_speaker_title: primarySpeakerTitle,
        video_file: videoFile,
        vtt_file: vttFile,
        editorial_mode: editorialMode,
        min_silence_sec: Number(minSilenceSec),
        skip_asset_generation: false,
        punch_in: true,
        force: true
      };

      // Close modal and engage disruptive action blocker
      if (dialogEl && dialogEl.open) {
        dialogEl.close();
      }
      showBlockingLoader(
        `Ingesting & Analyzing: ${title}`,
        'Running Gemini AI Editorial Analysis...',
        'Synthesizing speech transcripts, identifying semantic pauses, and computing candidate jump-cut markers. UX actions are locked to prevent state conflicts.'
      );

      const result = await ingestEpisode(payload);
      hideBlockingLoader();
      onIngestSuccess(result);
      onClose();
    } catch (err) {
      hideBlockingLoader();
      errorMsg = err.message || String(err);
      if (dialogEl && !dialogEl.open) {
        dialogEl.showModal();
      }
    } finally {
      isSubmitting = false;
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
        <span class="header-icon">🎬</span>
        <div>
          <h2>Ingest Episode & Run AI Analysis</h2>
          <p class="modal-subtitle">Direct native desktop file ingestion (no uploading or copying required)</p>
        </div>
      </div>
      <button class="btn-close" on:click={onClose} aria-label="Close modal">✕</button>
    </div>

    {#if errorMsg}
      <div class="error-banner">
        ⚠️ {errorMsg}
      </div>
    {/if}

    <div class="modal-body">
      <div class="form-grid">
        <!-- Episode ID and Title -->
        <div class="form-group">
          <label for="ingestEpId">Episode #</label>
          <input id="ingestEpId" type="number" min="0" max="9999" bind:value={episodeId} />
        </div>

        <div class="form-group flex-2">
          <label for="ingestTitle">Episode Title</label>
          <input id="ingestTitle" type="text" placeholder="e.g. Distributed Consensus in Production" bind:value={title} />
        </div>

        <!-- Native Video File Selection Card -->
        <div class="form-group full-width file-picker-card">
          <div class="card-header-bar">
            <span class="field-title">🎥 Video Source (.mp4, .mov, .mkv, .webm)</span>
            <button type="button" class="btn-native-action" on:click={selectNativeVideo}>
              📂 Browse System...
            </button>
          </div>

          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div 
            class="native-dropzone" 
            on:dragover|preventDefault 
            on:drop={handleVideoDrop}
          >
            <div class="path-input-group">
              <input 
                type="text" 
                placeholder="Click 'Browse System...' or drop video file here" 
                bind:value={videoFile} 
                on:input={() => parseMetadataFromPath(videoFile, true)}
              />
              {#if videoFile}
                <button type="button" class="btn-clear" on:click={() => videoFile = ''} title="Clear path">✕</button>
              {/if}
            </div>

            {#if availableVideos.length > 0}
              <div class="chips-container">
                <span class="chips-label">Workspace Files:</span>
                {#each availableVideos as vid}
                  <button 
                    type="button" 
                    class="chip" 
                    class:active={videoFile === vid}
                    on:click={() => { videoFile = vid; parseMetadataFromPath(vid, true); }}
                  >
                    {vid}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <!-- Native WebVTT Transcript Selection Card -->
        <div class="form-group full-width file-picker-card">
          <div class="card-header-bar">
            <span class="field-title">📄 WebVTT Transcript (.vtt)</span>
            <button type="button" class="btn-native-action" on:click={selectNativeVtt}>
              📂 Browse System...
            </button>
          </div>

          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div 
            class="native-dropzone" 
            on:dragover|preventDefault 
            on:drop={handleVttDrop}
          >
            <div class="path-input-group">
              <input 
                type="text" 
                placeholder="Click 'Browse System...' or drop .vtt transcript here" 
                bind:value={vttFile} 
                on:input={() => parseMetadataFromPath(vttFile, false)}
              />
              {#if vttFile}
                <button type="button" class="btn-clear" on:click={() => vttFile = ''} title="Clear path">✕</button>
              {/if}
            </div>

            {#if availableTranscripts.length > 0}
              <div class="chips-container">
                <span class="chips-label">Workspace Files:</span>
                {#each availableTranscripts as vtt}
                  <button 
                    type="button" 
                    class="chip" 
                    class:active={vttFile === vtt}
                    on:click={() => { vttFile = vtt; parseMetadataFromPath(vtt, false); }}
                  >
                    {vtt}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <!-- Speaker Info -->
        <div class="form-group">
          <label for="ingestSpeaker">Primary Speaker Name</label>
          <input id="ingestSpeaker" type="text" placeholder="e.g. Dr. Alex Mercer" bind:value={primarySpeaker} />
        </div>

        <div class="form-group flex-2">
          <label for="ingestSpeakerTitle">Speaker Title / Company</label>
          <input id="ingestSpeakerTitle" type="text" placeholder="e.g. Principal Systems Architect" bind:value={primarySpeakerTitle} />
        </div>

        <!-- Pipeline Settings -->
        <div class="form-group flex-2">
          <label for="ingestMode">Editorial Mode</label>
          <select id="ingestMode" bind:value={editorialMode}>
            <option value="descript_aggressive">Descript Aggressive (Tight cuts, stutters removed)</option>
            <option value="standard">Standard (Moderate editorial trims)</option>
          </select>
        </div>

        <div class="form-group flex-2">
          <label for="ingestSilence">Silence Cut Threshold ({minSilenceSec}s)</label>
          <input id="ingestSilence" type="range" min="1.0" max="3.0" step="0.25" bind:value={minSilenceSec} />
        </div>
      </div>
    </div>

    <div class="modal-footer">
      <button class="btn btn-secondary" on:click={onClose} disabled={isSubmitting}>Cancel</button>
      <button class="btn btn-primary" on:click={handleIngest} disabled={isSubmitting}>
        {#if isSubmitting}
          <span class="spinner"></span> Running Gemini Editorial Analysis...
        {:else}
          ⚡ Start AI Ingestion & Analysis
        {/if}
      </button>
    </div>
  </div>
</dialog>

<style>
  .studio-modal {
    margin: auto;
    border: none;
    background: transparent;
    padding: 0;
    max-width: 660px;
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
    background: transparent;
    color: var(--text-muted);
    font-size: 1.1rem;
    padding: 0.25rem;
    cursor: pointer;
    border: none;
    border-radius: var(--radius-sm);
  }

  .btn-close:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .error-banner {
    background: rgba(239, 68, 68, 0.15);
    border-left: 4px solid var(--color-danger);
    padding: 0.75rem 1.25rem;
    color: #fca5a5;
    font-size: 0.85rem;
  }

  .modal-body {
    padding: 1.5rem;
    max-height: 75vh;
    overflow-y: auto;
  }

  .form-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    flex: 1;
    min-width: 140px;
  }

  .flex-2 {
    flex: 2;
    min-width: 200px;
  }

  .full-width {
    flex: 100%;
  }

  label {
    font-size: 0.8rem;
    font-weight: 600;
    color: var(--text-secondary);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  input[type="text"],
  input[type="number"] {
    background: #0E1320;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.65rem 0.85rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.9rem;
    outline: none;
    transition: all 0.2s ease;
    color-scheme: dark;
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
    transition: all 0.2s ease;
  }

  select option {
    background-color: #0E1320;
    color: #F8FAFC;
  }

  input[type="text"]:focus,
  input[type="number"]:focus,
  select:focus {
    border-color: var(--accent-primary);
    box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.2);
  }

  /* Native Desktop File Picker Card */
  .file-picker-card {
    background: rgba(0, 0, 0, 0.25);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.85rem;
  }

  .card-header-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 0.6rem;
  }

  .field-title {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .btn-native-action {
    background: rgba(99, 102, 241, 0.15);
    color: var(--accent-primary);
    border: 1px solid rgba(99, 102, 241, 0.35);
    border-radius: var(--radius-md);
    padding: 0.35rem 0.75rem;
    font-size: 0.8rem;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.2s ease;
  }

  .btn-native-action:hover {
    background: var(--accent-primary);
    color: white;
  }

  .native-dropzone {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .path-input-group {
    display: flex;
    position: relative;
    align-items: center;
  }

  .path-input-group input {
    width: 100%;
    padding-right: 2.2rem;
    font-family: monospace;
    font-size: 0.82rem;
  }

  .btn-clear {
    position: absolute;
    right: 0.5rem;
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 0.9rem;
    padding: 0.2rem 0.4rem;
  }

  .btn-clear:hover {
    color: var(--text-primary);
  }

  /* Workspace Chips */
  .chips-container {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    padding-top: 0.2rem;
  }

  .chips-label {
    font-size: 0.72rem;
    color: var(--text-muted);
    font-weight: 500;
  }

  .chip {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: var(--text-secondary);
    padding: 0.2rem 0.55rem;
    border-radius: var(--radius-sm);
    font-size: 0.75rem;
    font-family: monospace;
    cursor: pointer;
    transition: all 0.15s ease;
  }

  .chip:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-primary);
    border-color: rgba(255, 255, 255, 0.2);
  }

  .chip.active {
    background: rgba(99, 102, 241, 0.2);
    border-color: var(--accent-primary);
    color: var(--accent-primary);
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 0.75rem;
    padding: 1rem 1.5rem;
    border-top: 1px solid var(--border-subtle);
    background: rgba(17, 24, 39, 0.95);
  }

  .btn {
    padding: 0.6rem 1.2rem;
    font-size: 0.88rem;
    font-weight: 600;
    border-radius: var(--radius-md);
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    border: none;
    transition: all 0.2s ease;
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .btn-secondary {
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    border: 1px solid var(--border-subtle);
  }

  .btn-secondary:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .btn-primary {
    background: var(--accent-primary);
    color: white;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .spinner {
    display: inline-block;
    width: 0.85rem;
    height: 0.85rem;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-radius: 50%;
    border-top-color: white;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }
</style>
