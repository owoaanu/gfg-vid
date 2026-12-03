<script>
  import { onMount, tick } from 'svelte';
  import Header from './components/Header.svelte';
  import MetricsBar from './components/MetricsBar.svelte';
  import VideoPlayer from './components/VideoPlayer.svelte';
  import TimelineScrubber from './components/TimelineScrubber.svelte';
  import ControlsBar from './components/ControlsBar.svelte';
  import CutCard from './components/CutCard.svelte';
  import IngestModal from './components/IngestModal.svelte';
  import FinalizeModal from './components/FinalizeModal.svelte';
  import RenderModal from './components/RenderModal.svelte';
  import SettingsModal from './components/SettingsModal.svelte';
  import BlockingLoader from './components/BlockingLoader.svelte';
  import ShortsPanel from './components/ShortsPanel.svelte';
  import FinishingPanel from './components/FinishingPanel.svelte';
  import { formatDuration } from './lib/utils.js';
  import {
    listEpisodes,
    getSession,
    toggleCut,
    bulkToggle,
    updateSettings,
    addCustomCut,
    deleteCut,
    getAppSettings,
    getWaveform,
    checkSystemHealth
  } from './lib/api.js';

  let currentEpisodeId = null;
  let sessionData = null;
  let waveformData = null;
  let systemHealth = null;
  let episodesList = [];
  let appSettings = null;
  let filter = 'ALL';
  let activeTab = 'cuts'; // 'cuts' | 'finishing' | 'shorts'
  let auditionMode = true;
  let isPlayerExpanded = true;
  let playerSectionEl;

  let currentTime = 0;
  let duration = 0;
  let isPlaying = false;
  let videoPlayerRef;

  let isIngestOpen = false;
  let isFinalizeOpen = false;
  let isRenderOpen = false;
  let isSettingsOpen = false;
  let isLoading = true;
  let dismissKeyBanner = false;

  $: missingKeys = Boolean(
    appSettings &&
      (!appSettings.gemini_api_key?.trim() || !appSettings.groq_api_key?.trim())
  );

  onMount(async () => {
    try {
      appSettings = await getAppSettings();
    } catch (e) {
      console.warn('Initial settings load failed:', e);
    }

    try {
      systemHealth = await checkSystemHealth();
    } catch (e) {
      console.warn('System health check failed:', e);
    }

    await fetchEpisodesList();
    // Always start in an empty state until the user explicitly selects or ingests an episode
    currentEpisodeId = null;
    sessionData = null;
    isLoading = false;
  });

  function handleSettingsSave(newSettings) {
    appSettings = newSettings;
    if (sessionData) {
      sessionData.series_name = newSettings.project_name;
      sessionData = { ...sessionData };
    }
  }

  async function fetchEpisodesList() {
    try {
      const data = await listEpisodes();
      episodesList = data.episodes || [];
    } catch (err) {
      console.error('Failed to load episodes:', err);
    }
  }

  async function fetchWaveformForEpisode(epId) {
    waveformData = null;
    if (epId === null || epId === undefined) return;
    try {
      const wf = await getWaveform(epId);
      if (Number(currentEpisodeId) === Number(epId)) {
        waveformData = wf;
      }
    } catch (err) {
      console.warn(`Waveform unavailable for Episode #${epId}:`, err);
    }
  }

  async function loadSession(epId) {
    if (epId === null || epId === undefined || epId === '') {
      currentEpisodeId = null;
      sessionData = null;
      waveformData = null;
      isLoading = false;
      return;
    }

    const validId = Number(epId);
    if (isNaN(validId) || validId < 0) {
      console.warn(`Invalid episode ID '${epId}' passed to loadSession`);
      return;
    }

    isLoading = true;
    currentEpisodeId = validId;
    try {
      sessionData = await getSession(validId);
      fetchWaveformForEpisode(validId);
    } catch (err) {
      console.warn(`No session exists for Episode #${validId}:`, err);
      isIngestOpen = true;
      sessionData = null;
      waveformData = null;
      currentEpisodeId = null;
    } finally {
      isLoading = false;
    }
  }

  async function handleToggleCut(cutId, approved) {
    if (!sessionData) return;
    try {
      const data = await toggleCut(currentEpisodeId, cutId, approved);
      const cut = sessionData.state.cuts.find(c => c.cut_id === cutId || c.id === cutId);
      if (cut) cut.approved = data.approved;
      if (data.metrics) sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to toggle cut:', err);
    }
  }

  async function handleBulkAction(category, approved) {
    if (!sessionData) return;
    try {
      const data = await bulkToggle(currentEpisodeId, category, approved);
      sessionData.state.cuts.forEach(c => {
        if (!category || c.category === category) {
          c.approved = approved;
        }
      });
      if (data?.metrics) sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to apply bulk cut action:', err);
    }
  }

  async function handlePaddingChange(newPaddingSec) {
    if (!sessionData) return;
    sessionData.state.padding_sec = newPaddingSec;
    try {
      const data = await updateSettings(currentEpisodeId, newPaddingSec, null);
      if (data.metrics) sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to update padding:', err);
    }
  }

  async function handleToggleAssets(skipAssets) {
    if (!sessionData) return;
    sessionData.state.skip_asset_generation = skipAssets;
    try {
      const data = await updateSettings(currentEpisodeId, null, skipAssets);
      if (data.metrics) sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to update assets setting:', err);
    }
  }

  async function handleAddCustomCut(cutData) {
    if (!sessionData) return;
    try {
      const res = await addCustomCut(currentEpisodeId, cutData);
      const newCut = res.cut || res;
      sessionData.state.cuts.push(newCut);
      sessionData.state.cuts.sort((a, b) => a.start_sec - b.start_sec);
      if (res.metrics) sessionData.metrics = res.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to add custom cut:', err);
      alert(`Failed to add custom cut: ${err.message || err}`);
      throw err;
    }
  }

  async function handleDeleteCut(cutId) {
    if (!sessionData) return;
    try {
      const data = await deleteCut(currentEpisodeId, cutId);
      sessionData.state.cuts = sessionData.state.cuts.filter(c => c.cut_id !== cutId && c.id !== cutId);
      if (data?.metrics) sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to delete cut:', err);
    }
  }

  function handleAuditionSelection(startSec, endSec) {
    if (videoPlayerRef) {
      videoPlayerRef.seek(startSec);
      videoPlayerRef.play();
    }
  }

  function handleSeek(timeSec) {
    if (videoPlayerRef) {
      videoPlayerRef.seek(timeSec);
    }
  }

  function handleJumpToCut(cut) {
    if (videoPlayerRef) {
      const seekTime = Math.max(0, cut.start_sec - 2.0);
      videoPlayerRef.seek(seekTime);
      videoPlayerRef.play();
    }
  }

  async function handleIngestSuccess(res) {
    await fetchEpisodesList();
    const epId = res?.state?.episode_id ?? res?.episode_id ?? currentEpisodeId;
    if (res?.state) {
      sessionData = res;
      currentEpisodeId = epId;
      fetchWaveformForEpisode(epId);
    } else if (epId) {
      await loadSession(epId);
    }
  }

  async function handleFinalizeSuccess(res) {
    await fetchEpisodesList();
    if (sessionData && sessionData.state) {
      sessionData.state.is_finalized = true;
      sessionData = { ...sessionData };
    }
  }

  function handleShortsChange(updatedShorts) {
    if (!sessionData || !sessionData.state) return;
    sessionData.state.shorts = updatedShorts;
    sessionData = { ...sessionData };
  }

  function switchTab(nextTab) {
    activeTab = nextTab;
    // Keep the workspace minimalist: collapse the large player + timeline automatically
    // when working in Finishing or Short-Form Studio (still manually expandable anytime).
    isPlayerExpanded = nextTab === 'cuts';
  }

  async function handlePreviewShort(sourceStartSec) {
    auditionMode = true;
    isPlayerExpanded = true;
    await tick();
    if (playerSectionEl) {
      playerSectionEl.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
    if (videoPlayerRef) {
      videoPlayerRef.seek(sourceStartSec);
      videoPlayerRef.play();
    }
  }

  $: cutsList = sessionData?.state?.cuts || [];
  $: shortsList = sessionData?.state?.shorts || [];
  $: filteredCuts = cutsList.filter(cut => {
    if (filter === 'ALL') return true;
    return cut.category === filter;
  });

  $: metrics = sessionData?.metrics || {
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

<div class="studio-app">
  <!-- Top Navigation Header -->
  <Header 
    seriesName={sessionData?.series_name || appSettings?.project_name || 'GFG Studio'}
    episodeTitle={sessionData?.title || (currentEpisodeId ? `Episode ${currentEpisodeId}` : 'No Session Active')}
    {currentEpisodeId}
    {episodesList}
    isFinalized={sessionData?.state?.is_finalized || false}
    onSelectEpisode={(id) => loadSession(id)}
    onOpenIngest={() => isIngestOpen = true}
    onOpenFinalize={() => isFinalizeOpen = true}
    onOpenRender={() => isRenderOpen = true}
    onOpenSettings={() => isSettingsOpen = true}
  />

  <main class="main-content">
    {#if systemHealth && (!systemHealth.ffmpeg_available || !systemHealth.ffprobe_available)}
      <div class="health-warning-banner">
        ⚠️ <strong>FFmpeg / FFprobe not found</strong> — Auto-transcription, waveform extraction, and MP4 rendering require FFmpeg. On Windows run <code>winget install Gyan.FFmpeg</code> or install the bundled release installer.
      </div>
    {/if}

    {#if missingKeys && !dismissKeyBanner}
      <div class="setup-onboarding-banner">
        <span>
          🔑 <strong>First-Time Setup:</strong>
          {#if !appSettings?.groq_api_key?.trim() && !appSettings?.gemini_api_key?.trim()}
            Add your free <strong>Groq</strong> (auto-transcription) and <strong>Gemini</strong> (editorial AI &amp; Shorts) API keys in Studio Settings.
          {:else if !appSettings?.groq_api_key?.trim()}
            Add your free <strong>Groq API key</strong> in Studio Settings to enable automatic Whisper transcription.
          {:else}
            Add your free <strong>Gemini API key</strong> in Studio Settings to enable semantic cuts, callouts, YouTube SEO &amp; Shorts detection.
          {/if}
        </span>
        <div class="setup-banner-actions">
          <button type="button" class="btn-setup-open" on:click={() => (isSettingsOpen = true)}>
            ⚙️ Open Studio Settings
          </button>
          <button type="button" class="btn-setup-dismiss" on:click={() => (dismissKeyBanner = true)} title="Dismiss for this session">
            ✕
          </button>
        </div>
      </div>
    {/if}

    {#if sessionData?.ai_warning}
      <div class="health-warning-banner">
        ⚠️ <strong>AI Analysis Notice:</strong> {sessionData.ai_warning}
      </div>
    {/if}

    {#if isLoading}
      <div class="loading-state">
        <div class="spinner-large"></div>
        <p>Loading Review Session{currentEpisodeId ? ` for Episode ${currentEpisodeId}` : ''}...</p>
      </div>
    {:else if !sessionData}
      <div class="empty-state-card">
        <div class="empty-icon">🎬</div>
        <h2>No Active Review Session</h2>
        <p>Drop in a raw video recording (.mp4, .mov, .mkv, .webm) — transcripts are generated automatically via Groq Whisper, or attach your own .vtt file.</p>
        <button class="btn btn-primary" on:click={() => isIngestOpen = true}>
          ⚡ Ingest & Analyze Video
        </button>
      </div>
    {:else}
      <!-- Telemetry Metrics Bar -->
      <MetricsBar {metrics} />

      <!-- Collapsible Video Player & Waveform Timeline Dock -->
      <section class="player-dock" class:is-collapsed={!isPlayerExpanded} bind:this={playerSectionEl}>
        <button
          type="button"
          class="player-dock-bar"
          on:click={() => (isPlayerExpanded = !isPlayerExpanded)}
          aria-expanded={isPlayerExpanded}
        >
          <span class="dock-left">
            <span class="dock-chev">{isPlayerExpanded ? '▾' : '▸'}</span>
            <span class="dock-title">Video Player &amp; Cut Timeline</span>
            <span class="dock-time font-mono">
              {formatDuration(currentTime)} / {formatDuration(duration || sessionData.state.total_duration_sec)}
            </span>
            {#if isPlaying}
              <span class="dock-live-pill">● Playing</span>
            {/if}
          </span>
          <span class="dock-right">
            {isPlayerExpanded ? 'Collapse Player' : 'Expand Player'}
          </span>
        </button>

        <div class="player-dock-body" class:collapsed={!isPlayerExpanded}>
          <!-- Video Player & In-Browser Auditioning -->
          <VideoPlayer 
            bind:this={videoPlayerRef}
            episodeId={currentEpisodeId}
            mediaPath={sessionData?.media_path || ''}
            cuts={cutsList}
            paddingSec={sessionData?.state?.padding_sec || 0.25}
            bind:currentTime
            bind:duration
            bind:isPlaying
            bind:auditionMode
            onTimeUpdate={(t) => currentTime = t}
            onDurationChange={(d) => duration = d}
          />

          <!-- Visual Scrub Timeline Bar -->
          <TimelineScrubber 
            duration={duration || sessionData.state.total_duration_sec}
            {currentTime}
            cuts={cutsList}
            waveform={waveformData}
            paddingSec={sessionData?.state?.padding_sec || 0.25}
            onSeek={handleSeek}
            onAddCut={handleAddCustomCut}
            onAudition={handleAuditionSelection}
          />
        </div>
      </section>

      <!-- Workspace Mode Switcher: Editorial Cuts vs Finishing & Release vs Short-Form Studio -->
      <div class="workspace-tabs">
        <button
          class="ws-tab"
          class:active={activeTab === 'cuts'}
          on:click={() => switchTab('cuts')}
        >
          ✂️ Editorial Cuts ({metrics.total_cuts})
        </button>
        <button
          class="ws-tab"
          class:active={activeTab === 'finishing'}
          on:click={() => switchTab('finishing')}
        >
          🎬 Finishing &amp; Release
        </button>
        <button
          class="ws-tab"
          class:active={activeTab === 'shorts'}
          on:click={() => switchTab('shorts')}
        >
          📱 Short-Form Studio ({shortsList.length})
        </button>
      </div>

      {#if activeTab === 'finishing'}
        <FinishingPanel
          episodeId={currentEpisodeId}
          episodeTitle={sessionData?.state?.title || ''}
          {currentTime}
          finalDurationSec={metrics.final_duration_sec}
          savedFinishing={sessionData?.state?.finishing || null}
          onFinishingChange={(updated) => {
            if (sessionData && sessionData.state) {
              sessionData.state.finishing = updated;
              sessionData = { ...sessionData };
            }
          }}
          onPreviewTime={handlePreviewShort}
        />
      {:else if activeTab === 'shorts'}
        <ShortsPanel
          episodeId={currentEpisodeId}
          episodeTitle={sessionData?.state?.title || ''}
          episodeSummary={sessionData?.state?.summary || ''}
          {currentTime}
          shorts={shortsList}
          savedCrop={sessionData?.state?.short_crop || null}
          finalDurationSec={metrics.final_duration_sec}
          onShortsChange={handleShortsChange}
          onCropChange={(c) => {
            if (sessionData && sessionData.state) {
              sessionData.state.short_crop = c;
              sessionData = { ...sessionData };
            }
          }}
          onPreviewShort={handlePreviewShort}
        />
      {:else}
      <!-- Controls & Filter Toolbar -->
      <ControlsBar 
        {filter}
        paddingSec={sessionData?.state?.padding_sec || 0.25}
        skipAssetGeneration={sessionData?.state?.skip_asset_generation || false}
        totalCuts={metrics.total_cuts}
        technicalCuts={metrics.technical_cuts}
        semanticCuts={metrics.semantic_cuts}
        customCuts={metrics.custom_cuts || 0}
        onFilterChange={(f) => filter = f}
        onPaddingChange={handlePaddingChange}
        onToggleAssets={handleToggleAssets}
        onBulkAction={handleBulkAction}
      />

      <!-- Proposed Cuts Grid -->
      <section class="cuts-section">
        <div class="section-header">
          <h2>Proposed Editorial Cuts ({filteredCuts.length})</h2>
          <span class="sub-text">Click "Jump & Audition" to audition the cut in the player</span>
        </div>

        {#if filteredCuts.length === 0}
          <div class="no-cuts-card">
            <p>No cuts match the current filter selection ({filter}).</p>
          </div>
        {:else}
          <div class="cuts-grid">
            {#each filteredCuts as cut (cut.id)}
              <CutCard 
                {cut}
                onToggle={handleToggleCut}
                onJump={handleJumpToCut}
                onDelete={handleDeleteCut}
              />
            {/each}
          </div>
        {/if}
      </section>

      <!-- YouTube Chapters Preview -->
      {#if sessionData?.state?.chapters && sessionData.state.chapters.length > 0}
        <section class="chapters-section">
          <div class="section-header">
            <h2>Generated YouTube Chapters ({sessionData.state.chapters.length})</h2>
          </div>
          <div class="chapters-card font-mono">
            {#each sessionData.state.chapters as ch}
              <div class="chapter-row">
                <span class="ch-time">{ch.time_str}</span>
                <span class="ch-title">{ch.title}</span>
              </div>
            {/each}
          </div>
        </section>
      {/if}
      {/if}
    {/if}
  </main>

  <!-- Modals -->
  <IngestModal 
    isOpen={isIngestOpen}
    onClose={() => isIngestOpen = false}
    onIngestSuccess={handleIngestSuccess}
  />

  <FinalizeModal 
    isOpen={isFinalizeOpen}
    episodeId={currentEpisodeId}
    onClose={() => isFinalizeOpen = false}
    onFinalizeSuccess={handleFinalizeSuccess}
  />

  <RenderModal 
    isOpen={isRenderOpen}
    episodeId={currentEpisodeId}
    onClose={() => isRenderOpen = false}
    onRenderSuccess={() => fetchEpisodesList()}
  />

  <SettingsModal 
    isOpen={isSettingsOpen}
    onClose={() => isSettingsOpen = false}
    onSave={handleSettingsSave}
  />

  <!-- Disruptive Actions Blocking Loader Overlay -->
  <BlockingLoader />
</div>

<style>
  .studio-app {
    min-height: 100vh;
    display: flex;
    flex-direction: column;
  }

  .main-content {
    max-width: 1520px;
    width: 100%;
    margin: 0 auto;
    padding: 1rem 1.5rem 3rem;
    flex: 1;
  }

  .loading-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1.25rem;
    min-height: 350px;
    color: var(--text-secondary);
  }

  .spinner-large {
    width: 36px;
    height: 36px;
    border: 2px solid rgba(255, 255, 255, 0.1);
    border-top-color: var(--accent-primary);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .empty-state-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 2.5rem 2rem;
    text-align: center;
    max-width: 540px;
    margin: 4rem auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.85rem;
  }

  .empty-icon {
    font-size: 2.5rem;
  }

  .empty-state-card h2 {
    font-size: 1.2rem;
    font-weight: 600;
  }

  .empty-state-card p {
    font-size: 0.85rem;
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .section-header {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    margin-bottom: 0.75rem;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .section-header h2 {
    font-size: 0.85rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  .sub-text {
    font-size: 0.74rem;
    color: var(--text-muted);
  }

  .cuts-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    gap: 0.75rem;
    margin-bottom: 1.75rem;
  }

  .no-cuts-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 1.5rem;
    text-align: center;
    color: var(--text-muted);
    font-size: 0.82rem;
  }

  .chapters-section {
    margin-top: 1.5rem;
  }

  .chapters-card {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.75rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .chapter-row {
    display: flex;
    gap: 0.85rem;
    font-size: 0.78rem;
    padding: 0.25rem 0;
    border-bottom: 1px solid rgba(255, 255, 255, 0.04);
  }
  .chapter-row:last-child {
    border-bottom: none;
  }

  .ch-time {
    color: var(--accent-cyan);
    font-weight: 600;
  }

  .ch-title {
    color: var(--text-primary);
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.45rem 0.95rem;
    border-radius: var(--radius-sm);
    font-size: 0.8rem;
    font-weight: 600;
    cursor: pointer;
    border: none;
  }

  .btn-primary {
    background: var(--accent-primary);
    color: white;
  }
  .btn-primary:hover {
    background: var(--accent-primary-hover);
  }

  .workspace-tabs {
    display: inline-flex;
    align-self: flex-start;
    gap: 0.35rem;
    padding: 0.25rem;
    margin-bottom: 0.9rem;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }

  .player-dock {
    margin-bottom: 0.85rem;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background: rgba(15, 23, 42, 0.35);
    overflow: hidden;
  }

  .player-dock-bar {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.5rem 0.9rem;
    background: rgba(255, 255, 255, 0.03);
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
    transition: background 0.15s ease;
  }

  .player-dock.is-collapsed .player-dock-bar {
    border-bottom: none;
  }

  .player-dock-bar:hover {
    background: rgba(255, 255, 255, 0.06);
    color: var(--text-primary);
  }

  .dock-left {
    display: inline-flex;
    align-items: center;
    gap: 0.6rem;
    flex-wrap: wrap;
  }

  .dock-chev {
    font-size: 0.85rem;
    color: var(--text-muted);
    width: 12px;
    display: inline-block;
  }

  .dock-title {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .dock-time {
    font-size: 0.72rem;
    color: var(--accent-cyan);
    padding: 0.1rem 0.45rem;
    border-radius: 999px;
    background: rgba(34, 211, 238, 0.08);
  }

  .dock-live-pill {
    font-size: 0.68rem;
    font-weight: 600;
    color: #4ade80;
    background: rgba(34, 197, 94, 0.14);
    padding: 0.1rem 0.45rem;
    border-radius: 999px;
  }

  .dock-right {
    font-size: 0.72rem;
    color: var(--text-muted);
    font-weight: 500;
  }

  .player-dock-body {
    padding: 0.65rem 0.75rem 0.45rem;
  }

  .player-dock-body.collapsed {
    display: none;
  }

  .ws-tab {
    background: transparent;
    border: none;
    color: var(--text-secondary);
    padding: 0.45rem 0.95rem;
    border-radius: var(--radius-sm);
    font-size: 0.82rem;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.15s ease;
  }

  .ws-tab:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .ws-tab.active {
    background: var(--accent-primary);
    color: #fff;
  }

  .health-warning-banner {
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.4);
    color: #fde68a;
    border-radius: var(--radius-md);
    padding: 0.7rem 1rem;
    margin-bottom: 0.75rem;
    font-size: 0.82rem;
    line-height: 1.45;
  }

  .setup-onboarding-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 0.75rem;
    background: rgba(99, 102, 241, 0.12);
    border: 1px solid rgba(99, 102, 241, 0.35);
    color: #e0e7ff;
    border-radius: var(--radius-md);
    padding: 0.65rem 1rem;
    margin-bottom: 0.75rem;
    font-size: 0.81rem;
    line-height: 1.45;
  }

  .setup-banner-actions {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
  }

  .btn-setup-open {
    background: var(--accent-primary);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.35rem 0.75rem;
    font-size: 0.76rem;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-setup-open:hover {
    background: var(--accent-primary-hover);
  }

  .btn-setup-dismiss {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 0.85rem;
    padding: 0.2rem 0.35rem;
  }

  .btn-setup-dismiss:hover {
    color: var(--text-primary);
  }

  .health-warning-banner code {
    background: rgba(0, 0, 0, 0.35);
    padding: 0.1rem 0.4rem;
    border-radius: 4px;
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
