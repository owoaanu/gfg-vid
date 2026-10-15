<script>
  import { onMount } from 'svelte';

  export let isOpen = false;
  export let onClose = () => {};
  export let onIngestSuccess = (data) => {};

  let episodeId = 1;
  let title = '';
  let seriesName = 'Webinar Masterclass Series';
  let primarySpeaker = '';
  let primarySpeakerTitle = '';

  let videoFile = '';
  let vttFile = '';
  let editorialMode = 'descript_aggressive';
  let minSilenceSec = 1.5;

  let availableVideos = [];
  let availableTranscripts = [];

  let isSubmitting = false;
  let isUploadingVideo = false;
  let isUploadingVtt = false;
  let errorMsg = '';

  let videoUploadName = '';
  let vttUploadName = '';
  let videoUploadSize = '';
  let vttUploadSize = '';

  let videoInputMode = 'upload'; // 'upload' or 'browse'
  let vttInputMode = 'upload'; // 'upload' or 'browse'

  let dialogEl;
  let videoFileInputEl;
  let vttFileInputEl;

  $: if (dialogEl) {
    if (isOpen && !dialogEl.open) {
      dialogEl.showModal();
      fetchFiles();
      determineNextEpisodeId();
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function fetchFiles() {
    try {
      const res = await fetch('/api/files');
      if (!res.ok) return;
      const data = await res.json();
      availableVideos = data.videos || [];
      availableTranscripts = data.transcripts || [];
    } catch (err) {
      console.error(err);
    }
  }

  async function determineNextEpisodeId() {
    try {
      const res = await fetch('/api/episodes');
      if (!res.ok) return;
      const data = await res.json();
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

  function formatBytes(bytes) {
    if (!bytes) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
  }

  async function uploadFileToServer(file, type) {
    const formData = new FormData();
    formData.append('file', file);

    if (type === 'video') isUploadingVideo = true;
    else isUploadingVtt = true;
    errorMsg = '';

    try {
      const res = await fetch('/api/upload', {
        method: 'POST',
        body: formData
      });
      if (!res.ok) {
        const err = await res.json();
        throw new Error(err.detail || 'Upload failed');
      }
      const data = await res.json();
      if (type === 'video') {
        videoFile = data.filepath;
        videoUploadName = data.filename;
        videoUploadSize = formatBytes(data.size_bytes);
        if (!title) {
          title = data.filename.replace(/\.[^/.]+$/, '').replace(/[_\-]/g, ' ');
        }
        const epMatch = data.filename.match(/(?:episode|ep)[_.\s-]*(\d+)/i);
        if (epMatch && epMatch[1]) {
          episodeId = parseInt(epMatch[1], 10);
        }
      } else {
        vttFile = data.filepath;
        vttUploadName = data.filename;
        vttUploadSize = formatBytes(data.size_bytes);
        const epMatch = data.filename.match(/(?:episode|ep)[_.\s-]*(\d+)/i);
        if (epMatch && epMatch[1]) {
          episodeId = parseInt(epMatch[1], 10);
        }
        if (!title) {
          title = data.filename.replace(/\.[^/.]+$/, '').replace(/(transcript|webvtt|vtt)/gi, '').replace(/[_\-]/g, ' ').trim();
        }
      }
    } catch (err) {
      if (err.message && (err.message.includes('Failed to fetch') || err.name === 'TypeError')) {
        errorMsg = 'Cannot connect to backend server. Please verify that the pipeline studio is running (.venv/bin/python run_gui.py).';
      } else {
        errorMsg = `Failed to upload ${type}: ${err.message}`;
      }
    } finally {
      if (type === 'video') isUploadingVideo = false;
      else isUploadingVtt = false;
    }
  }

  function handleVideoDrop(e) {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files[0]) {
      uploadFileToServer(e.dataTransfer.files[0], 'video');
    }
  }

  function handleVttDrop(e) {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files[0]) {
      uploadFileToServer(e.dataTransfer.files[0], 'vtt');
    }
  }

  async function handleIngest() {
    if (!title) {
      errorMsg = 'Please enter an episode title';
      return;
    }
    if (!videoFile || !vttFile) {
      errorMsg = 'Please provide both a video file and a WebVTT transcript file';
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

      const res = await fetch('/api/ingest', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });

      if (!res.ok) {
        const err = await res.json();
        throw new Error(err.detail || 'Ingestion failed');
      }

      const result = await res.json();
      onIngestSuccess(result);
      onClose();
    } catch (err) {
      errorMsg = err.message;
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
          <h2>Ingest Video & Run AI Analysis</h2>
          <p class="modal-subtitle">Upload custom MP4 video and VTT transcript to analyze proposed cuts</p>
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

        <!-- Custom Video File Input Section -->
        <div class="form-group full-width drop-card">
          <div class="card-header-bar">
            <span class="field-title">🎥 Video Source (.mp4, .mov, .mkv)</span>
            <div class="toggle-mode-pills">
              <button 
                type="button" 
                class="pill-btn" 
                class:active={videoInputMode === 'upload'} 
                on:click={() => videoInputMode = 'upload'}
              >
                Upload File
              </button>
              <button 
                type="button" 
                class="pill-btn" 
                class:active={videoInputMode === 'browse'} 
                on:click={() => videoInputMode = 'browse'}
              >
                Existing / Path
              </button>
            </div>
          </div>

          {#if videoInputMode === 'upload'}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div 
              class="dropzone-area" 
              on:dragover|preventDefault 
              on:drop={handleVideoDrop}
              on:click={() => videoFileInputEl.click()}
            >
              <input 
                type="file" 
                accept="video/mp4,video/quicktime,video/x-matroska,video/webm" 
                bind:this={videoFileInputEl} 
                style="display: none;" 
                on:change={(e) => e.target.files[0] && uploadFileToServer(e.target.files[0], 'video')} 
              />
              {#if isUploadingVideo}
                <div class="drop-status">
                  <span class="spinner"></span>
                  <p>Uploading video file to server...</p>
                </div>
              {:else if videoUploadName}
                <div class="drop-status ready">
                  <span class="status-icon">✓</span>
                  <div class="file-meta">
                    <span class="filename font-mono">{videoUploadName}</span>
                    <span class="filesize">{videoUploadSize}</span>
                  </div>
                  <button type="button" class="btn-replace" on:click|stopPropagation={() => videoFileInputEl.click()}>Change</button>
                </div>
              {:else}
                <div class="drop-prompt">
                  <span class="upload-icon">📁</span>
                  <p class="drop-main-text">Drag & drop your raw video file here, or <span class="highlight">browse</span></p>
                  <p class="drop-sub-text">MP4, MOV, MKV supported</p>
                </div>
              {/if}
            </div>
          {:else}
            <div class="path-select-box">
              {#if availableVideos.length > 0}
                <select bind:value={videoFile}>
                  <option value="">-- Choose from available workspace files --</option>
                  {#each availableVideos as vid}
                    <option value="{vid}">{vid}</option>
                  {/each}
                </select>
              {/if}
              <input 
                type="text" 
                placeholder="Or enter direct path (e.g. input/my_webinar.mp4)" 
                bind:value={videoFile} 
              />
            </div>
          {/if}
        </div>

        <!-- Custom VTT Transcript Input Section -->
        <div class="form-group full-width drop-card">
          <div class="card-header-bar">
            <span class="field-title">📄 WebVTT Transcript (.vtt)</span>
            <div class="toggle-mode-pills">
              <button 
                type="button" 
                class="pill-btn" 
                class:active={vttInputMode === 'upload'} 
                on:click={() => vttInputMode = 'upload'}
              >
                Upload VTT
              </button>
              <button 
                type="button" 
                class="pill-btn" 
                class:active={vttInputMode === 'browse'} 
                on:click={() => vttInputMode = 'browse'}
              >
                Existing / Path
              </button>
            </div>
          </div>

          {#if vttInputMode === 'upload'}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div 
              class="dropzone-area" 
              on:dragover|preventDefault 
              on:drop={handleVttDrop}
              on:click={() => vttFileInputEl.click()}
            >
              <input 
                type="file" 
                accept=".vtt,text/vtt" 
                bind:this={vttFileInputEl} 
                style="display: none;" 
                on:change={(e) => e.target.files[0] && uploadFileToServer(e.target.files[0], 'vtt')} 
              />
              {#if isUploadingVtt}
                <div class="drop-status">
                  <span class="spinner"></span>
                  <p>Uploading transcript...</p>
                </div>
              {:else if vttUploadName}
                <div class="drop-status ready">
                  <span class="status-icon">✓</span>
                  <div class="file-meta">
                    <span class="filename font-mono">{vttUploadName}</span>
                    <span class="filesize">{vttUploadSize}</span>
                  </div>
                  <button type="button" class="btn-replace" on:click|stopPropagation={() => vttFileInputEl.click()}>Change</button>
                </div>
              {:else}
                <div class="drop-prompt">
                  <span class="upload-icon">📝</span>
                  <p class="drop-main-text">Drag & drop WebVTT transcript file here, or <span class="highlight">browse</span></p>
                  <p class="drop-sub-text">Google Meet, Zoom, or Whisper WebVTT</p>
                </div>
              {/if}
            </div>
          {:else}
            <div class="path-select-box">
              {#if availableTranscripts.length > 0}
                <select bind:value={vttFile}>
                  <option value="">-- Choose from available workspace files --</option>
                  {#each availableTranscripts as vtt}
                    <option value="{vtt}">{vtt}</option>
                  {/each}
                </select>
              {/if}
              <input 
                type="text" 
                placeholder="Or enter direct path (e.g. input/my_transcript.vtt)" 
                bind:value={vttFile} 
              />
            </div>
          {/if}
        </div>

        <!-- Speaker and Series Metadata -->
        <div class="form-group">
          <label for="ingestSpeaker">Presenter Name</label>
          <input id="ingestSpeaker" type="text" placeholder="Alex Rivera" bind:value={primarySpeaker} />
        </div>

        <div class="form-group flex-2">
          <label for="ingestSpeakerTitle">Presenter Title / Role</label>
          <input id="ingestSpeakerTitle" type="text" placeholder="Principal Systems Architect" bind:value={primarySpeakerTitle} />
        </div>

        <!-- Editorial Controls -->
        <div class="form-group">
          <label for="ingestMode">Editorial Style</label>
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
      <button class="btn btn-secondary" on:click={onClose} disabled={isSubmitting || isUploadingVideo || isUploadingVtt}>Cancel</button>
      <button class="btn btn-primary" on:click={handleIngest} disabled={isSubmitting || isUploadingVideo || isUploadingVtt}>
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
    font-size: 1.2rem;
    color: var(--text-muted);
  }

  .modal-body {
    padding: 1.5rem;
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
  input[type="number"],
  select {
    background: rgba(0, 0, 0, 0.35);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.65rem 0.85rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.9rem;
    outline: none;
    transition: all 0.2s ease;
  }

  input[type="text"]:focus,
  input[type="number"]:focus,
  select:focus {
    border-color: var(--accent-primary);
    box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.2);
  }

  /* File Dropzone Cards */
  .drop-card {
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

  .toggle-mode-pills {
    display: flex;
    background: rgba(255, 255, 255, 0.06);
    border-radius: var(--radius-full);
    padding: 2px;
  }

  .pill-btn {
    font-size: 0.72rem;
    font-weight: 600;
    padding: 0.2rem 0.65rem;
    border-radius: var(--radius-full);
    color: var(--text-secondary);
  }

  .pill-btn.active {
    background: var(--accent-primary);
    color: white;
  }

  .dropzone-area {
    border: 2px dashed rgba(255, 255, 255, 0.18);
    border-radius: var(--radius-md);
    padding: 1.1rem;
    text-align: center;
    cursor: pointer;
    background: rgba(255, 255, 255, 0.02);
    transition: all 0.2s ease;
  }

  .dropzone-area:hover {
    border-color: var(--accent-primary);
    background: rgba(99, 102, 241, 0.05);
  }

  .drop-prompt {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.25rem;
  }

  .upload-icon {
    font-size: 1.6rem;
  }

  .drop-main-text {
    font-size: 0.85rem;
    color: var(--text-primary);
    font-weight: 500;
  }

  .drop-main-text .highlight {
    color: var(--accent-cyan);
    text-decoration: underline;
  }

  .drop-sub-text {
    font-size: 0.74rem;
    color: var(--text-muted);
  }

  .drop-status {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.75rem;
    padding: 0.25rem;
  }

  .drop-status.ready {
    justify-content: space-between;
    background: rgba(16, 185, 129, 0.12);
    border: 1px solid rgba(16, 185, 129, 0.35);
    border-radius: var(--radius-sm);
    padding: 0.5rem 0.85rem;
  }

  .status-icon {
    color: var(--accent-emerald);
    font-weight: 800;
    font-size: 1.1rem;
  }

  .file-meta {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    overflow: hidden;
  }

  .filename {
    font-size: 0.85rem;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 320px;
  }

  .filesize {
    font-size: 0.72rem;
    color: var(--accent-emerald);
  }

  .btn-replace {
    font-size: 0.75rem;
    padding: 0.25rem 0.6rem;
    border-radius: var(--radius-sm);
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-secondary);
  }

  .btn-replace:hover {
    background: rgba(255, 255, 255, 0.2);
    color: white;
  }

  .path-select-box {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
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
