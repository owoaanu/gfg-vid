<script>
  import { onMount } from 'svelte';
  import Header from './components/Header.svelte';
  import MetricsBar from './components/MetricsBar.svelte';
  import VideoPlayer from './components/VideoPlayer.svelte';
  import TimelineScrubber from './components/TimelineScrubber.svelte';
  import ControlsBar from './components/ControlsBar.svelte';
  import CutCard from './components/CutCard.svelte';
  import IngestModal from './components/IngestModal.svelte';
  import FinalizeModal from './components/FinalizeModal.svelte';
  import RenderModal from './components/RenderModal.svelte';

  let currentEpisodeId = 1;
  let sessionData = null;
  let episodesList = [];
  let filter = 'ALL';
  let auditionMode = true;

  let currentTime = 0;
  let duration = 0;
  let isPlaying = false;
  let videoPlayerRef;

  let isIngestOpen = false;
  let isFinalizeOpen = false;
  let isRenderOpen = false;
  let isLoading = true;

  onMount(async () => {
    await fetchEpisodesList();
    // Automatically load the latest active uploaded session
    const episodesWithState = episodesList.filter(e => e.has_state);
    if (episodesWithState.length > 0) {
      const latestEp = episodesWithState[episodesWithState.length - 1];
      await loadSession(latestEp.episode_id);
    } else {
      await loadSession(currentEpisodeId);
    }
  });

  async function fetchEpisodesList() {
    try {
      const res = await fetch('/api/episodes');
      if (!res.ok) return;
      const data = await res.json();
      episodesList = data.episodes || [];
    } catch (err) {
      console.error('Failed to load episodes:', err);
    }
  }

  async function loadSession(epId) {
    isLoading = true;
    currentEpisodeId = epId;
    try {
      const res = await fetch(`/api/session?episode_id=${epId}`);
      if (!res.ok) {
        // No session exists, prompt ingestion
        isIngestOpen = true;
        sessionData = null;
        isLoading = false;
        return;
      }
      sessionData = await res.json();
    } catch (err) {
      console.error('Failed to load session:', err);
    } finally {
      isLoading = false;
    }
  }

  async function handleToggleCut(cutId, approved) {
    if (!sessionData) return;
    try {
      const res = await fetch(`/api/cuts/toggle?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ cut_id: cutId, approved })
      });
      if (!res.ok) return;
      const data = await res.json();
      
      // Update local state
      const cut = sessionData.state.cuts.find(c => c.id === cutId);
      if (cut) cut.approved = data.approved;
      sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to toggle cut:', err);
    }
  }

  async function handleBulkAction(category, approved) {
    if (!sessionData) return;
    try {
      const res = await fetch(`/api/cuts/bulk?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ category, approved })
      });
      if (!res.ok) return;
      const data = await res.json();

      // Update all matching cuts locally
      sessionData.state.cuts.forEach(c => {
        if (!category || c.category === category) {
          c.approved = approved;
        }
      });
      sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to apply bulk cut action:', err);
    }
  }

  async function handlePaddingChange(newPaddingSec) {
    if (!sessionData) return;
    sessionData.state.padding_sec = newPaddingSec;
    try {
      const res = await fetch(`/api/settings?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ padding_sec: newPaddingSec })
      });
      if (!res.ok) return;
      const data = await res.json();
      sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to update padding:', err);
    }
  }

  async function handleToggleAssets(skipAssets) {
    if (!sessionData) return;
    sessionData.state.skip_asset_generation = skipAssets;
    try {
      const res = await fetch(`/api/settings?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ skip_asset_generation: skipAssets })
      });
      if (!res.ok) return;
      const data = await res.json();
      sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to update assets setting:', err);
    }
  }

  async function handleAddCustomCut(cutData) {
    if (!sessionData) return;
    try {
      const res = await fetch(`/api/cuts/add?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(cutData)
      });
      if (!res.ok) {
        const err = await res.json();
        alert(err.detail || 'Failed to add custom cut');
        return;
      }
      const data = await res.json();
      sessionData.state.cuts.push(data.cut);
      sessionData.state.cuts.sort((a, b) => a.start_sec - b.start_sec);
      sessionData.metrics = data.metrics;
      sessionData = { ...sessionData };
    } catch (err) {
      console.error('Failed to add custom cut:', err);
    }
  }

  async function handleDeleteCut(cutId) {
    if (!sessionData) return;
    try {
      const res = await fetch(`/api/cuts/delete?episode_id=${currentEpisodeId}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ cut_id: cutId })
      });
      if (!res.ok) return;
      const data = await res.json();
      sessionData.state.cuts = sessionData.state.cuts.filter(c => c.id !== cutId);
      sessionData.metrics = data.metrics;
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
    await loadSession(res.episode_id);
  }

  async function handleFinalizeSuccess(res) {
    await fetchEpisodesList();
    if (sessionData && sessionData.state) {
      sessionData.state.is_finalized = true;
      sessionData = { ...sessionData };
    }
  }

  $: cutsList = sessionData?.state?.cuts || [];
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
    seriesName={sessionData?.series_name || 'WEBINAR SERIES'}
    episodeTitle={sessionData?.title || `Episode ${currentEpisodeId}`}
    {currentEpisodeId}
    isFinalized={sessionData?.state?.is_finalized || false}
    onOpenIngest={() => isIngestOpen = true}
    onOpenFinalize={() => isFinalizeOpen = true}
    onOpenRender={() => isRenderOpen = true}
  />

  <main class="main-content">
    {#if isLoading}
      <div class="loading-state">
        <div class="spinner-large"></div>
        <p>Loading Review Session for Episode {currentEpisodeId}...</p>
      </div>
    {:else if !sessionData}
      <div class="empty-state-card">
        <div class="empty-icon">🎬</div>
        <h2>No Active Review Session</h2>
        <p>Upload your webinar recording (.mp4, .mov) and WebVTT transcript to begin AI analysis and editorial review.</p>
        <button class="btn btn-primary" on:click={() => isIngestOpen = true}>
          ⚡ Ingest & Analyze Video
        </button>
      </div>
    {:else}
      <!-- Telemetry Metrics Bar -->
      <MetricsBar {metrics} />

      <!-- Video Player & In-Browser Auditioning -->
      <VideoPlayer 
        bind:this={videoPlayerRef}
        episodeId={currentEpisodeId}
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
        paddingSec={sessionData?.state?.padding_sec || 0.25}
        onSeek={handleSeek}
        onAddCut={handleAddCustomCut}
        onAudition={handleAuditionSelection}
      />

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

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
