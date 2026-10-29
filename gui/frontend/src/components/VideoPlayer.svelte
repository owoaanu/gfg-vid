<script>
  import { onMount } from 'svelte';
  import { formatTimecode, formatDuration } from '../lib/utils.js';
  import { getVideoStreamUrl } from '../lib/api.js';

  export let episodeId = 1;
  export let mediaPath = '';
  export let cuts = [];
  export let paddingSec = 0.25;
  export let currentTime = 0;
  export let duration = 0;
  export let isPlaying = false;
  export let auditionMode = true;
  export let onTimeUpdate = (time) => {};
  export let onDurationChange = (dur) => {};

  let videoEl;
  let volume = 1;
  let isMuted = false;
  let playbackRate = 1;
  let lastSkippedCutId = null;
  let skipToastText = '';
  let skipToastTimer = null;

  let streamUrl = '';

  $: {
    if (mediaPath) {
      getVideoStreamUrl(episodeId, mediaPath)
        .then((url) => {
          if (url && streamUrl !== url) {
            streamUrl = url;
            setTimeout(() => {
              if (videoEl) {
                if (videoEl.src !== url) {
                  videoEl.src = url;
                }
                videoEl.load();
              }
            }, 10);
          }
        })
        .catch((err) => {
          console.error('[VideoPlayer] Failed resolving stream URL:', err);
        });
    } else {
      streamUrl = '';
      if (videoEl) {
        videoEl.removeAttribute('src');
        videoEl.load();
      }
    }
  }

  export function seek(timeSec) {
    if (videoEl) {
      videoEl.currentTime = Math.max(0, Math.min(duration || 99999, timeSec));
    }
  }

  export function play() {
    if (videoEl) {
      const p = videoEl.play();
      if (p && typeof p.catch === 'function') {
        p.catch(() => {
          // Autoplay or pause interruption
        });
      }
    }
  }

  export function pause() {
    if (videoEl) videoEl.pause();
  }

  function togglePlay() {
    if (!videoEl) return;
    if (videoEl.paused) {
      play();
    } else {
      pause();
    }
  }

  function handleTimeUpdate() {
    if (!videoEl) return;
    currentTime = videoEl.currentTime;
    onTimeUpdate(currentTime);

    // Audition Mode: Automatically skip over approved cuts during playback!
    if (auditionMode && !videoEl.paused && cuts && cuts.length > 0) {
      const pad = paddingSec || 0.25;
      for (const cut of cuts) {
        if (cut.approved) {
          const cutStart = cut.start_sec + pad;
          const cutEnd = cut.end_sec - pad;
          if (currentTime >= cutStart && currentTime < cutEnd) {
            // Cut reached! Skip playhead to cut end
            videoEl.currentTime = cutEnd;
            showSkipToast(`✂️ Audition: Skipped Cut #${cut.id} (-${(cutEnd - cutStart).toFixed(1)}s)`);
            break;
          }
        }
      }
    }
  }

  function showSkipToast(msg) {
    skipToastText = msg;
    clearTimeout(skipToastTimer);
    skipToastTimer = setTimeout(() => {
      skipToastText = '';
    }, 1800);
  }

  function handleLoadedMetadata() {
    if (videoEl) {
      duration = videoEl.duration;
      onDurationChange(duration);
    }
  }

  function changeSpeed(rate) {
    playbackRate = rate;
    if (videoEl) videoEl.playbackRate = rate;
  }

  function step(seconds) {
    if (videoEl) {
      videoEl.currentTime = Math.max(0, Math.min(duration, videoEl.currentTime + seconds));
    }
  }

  function toggleMute() {
    isMuted = !isMuted;
    if (videoEl) videoEl.muted = isMuted;
  }

  function toggleFullscreen() {
    if (!videoEl) return;
    if (document.fullscreenElement) {
      document.exitFullscreen();
    } else {
      videoEl.requestFullscreen().catch(() => {});
    }
  }
</script>

<div class="player-wrapper">
  <div class="video-frame">
    <!-- Video Element -->
    <!-- svelte-ignore a11y_media_has_caption -->
    <video
      bind:this={videoEl}
      src={streamUrl || undefined}
      on:timeupdate={handleTimeUpdate}
      on:loadedmetadata={handleLoadedMetadata}
      on:play={() => isPlaying = true}
      on:pause={() => isPlaying = false}
      on:click={togglePlay}
      on:error={() => {
        if (!streamUrl) return;
        if (videoEl?.error) {
          console.error('[VideoPlayer] Media error code:', videoEl.error.code, videoEl.error.message);
        }
      }}
      preload="metadata"
      playsinline
    ></video>

    <!-- Skip Toast Overlay -->
    {#if skipToastText}
      <div class="skip-toast">
        {skipToastText}
      </div>
    {/if}

    <!-- Big Play/Pause Center Overlay on click -->
    {#if !isPlaying}
      <button class="center-play-btn" on:click={togglePlay} aria-label="Play video">
        <svg width="40" height="40" viewBox="0 0 24 24" fill="currentColor">
          <polygon points="5 3 19 12 5 21 5 3"></polygon>
        </svg>
      </button>
    {/if}
  </div>

  <!-- Player Controls Toolbar -->
  <div class="player-controls">
    <div class="controls-left">
      <!-- Play/Pause -->
      <button class="ctrl-btn play-btn" on:click={togglePlay} title={isPlaying ? 'Pause (Space)' : 'Play (Space)'}>
        {#if isPlaying}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
            <rect x="6" y="4" width="4" height="16"></rect>
            <rect x="14" y="4" width="4" height="16"></rect>
          </svg>
        {:else}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor">
            <polygon points="5 3 19 12 5 21 5 3"></polygon>
          </svg>
        {/if}
      </button>

      <!-- Step -5s -->
      <button class="ctrl-btn" on:click={() => step(-5)} title="Rewind 5s">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M11 17l-5-5 5-5M18 17l-5-5 5-5"></path>
        </svg>
        <span class="ctrl-label">-5s</span>
      </button>

      <!-- Step +5s -->
      <button class="ctrl-btn" on:click={() => step(5)} title="Forward 5s">
        <span class="ctrl-label">+5s</span>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M13 17l5-5-5-5M6 17l5-5-5-5"></path>
        </svg>
      </button>

      <!-- Volume / Mute -->
      <button class="ctrl-btn" on:click={toggleMute} title={isMuted ? 'Unmute' : 'Mute'}>
        {#if isMuted || volume === 0}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <line x1="1" y1="1" x2="23" y2="23"></line>
            <path d="M9 9v6a3 3 0 0 0 5.12 2.12M15 9.34V4a3 3 0 0 0-5.94-.6"></path>
            <path d="M17 16.95A7 7 0 0 0 19 12a7 7 0 0 0-2.12-4.95"></path>
          </svg>
        {:else}
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
            <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
            <path d="M15.54 8.46a5 5 0 0 1 0 7.07"></path>
            <path d="M19.07 4.93a10 10 0 0 1 0 14.14"></path>
          </svg>
        {/if}
      </button>

      <!-- Timecode Display -->
      <div class="timecode-display font-mono">
        <span class="tc-current">{formatTimecode(currentTime)}</span>
        <span class="tc-slash">/</span>
        <span class="tc-total">{formatTimecode(duration)}</span>
      </div>
    </div>

    <div class="controls-right">
      <!-- Audition Mode Toggle Pill -->
      <label class="audition-toggle" title="Audition Mode: Automatically jumps past approved cuts in real-time">
        <input type="checkbox" bind:checked={auditionMode} />
        <span class="audition-badge {auditionMode ? 'active' : ''}">
          <span class="badge-dot"></span>
          <span>Audition Skip</span>
        </span>
      </label>

      <!-- Speed Control Dropdown -->
      <div class="speed-selector">
        {#each [1, 1.25, 1.5, 2] as rate}
          <button 
            class="speed-btn {playbackRate === rate ? 'active' : ''}" 
            on:click={() => changeSpeed(rate)}
          >
            {rate}x
          </button>
        {/each}
      </div>

      <!-- Fullscreen -->
      <button class="ctrl-btn" on:click={toggleFullscreen} title="Fullscreen">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <path d="M8 3H5a2 2 0 0 0-2 2v3m18 0V5a2 2 0 0 0-2-2h-3m0 18h3a2 2 0 0 0 2-2v-3M3 16v3a2 2 0 0 0 2 2h3"></path>
        </svg>
      </button>
    </div>
  </div>
</div>

<style>
  .player-wrapper {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    overflow: hidden;
    margin-bottom: 1rem;
  }

  .video-frame {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    max-height: 480px;
    background: #000000;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }

  video {
    width: 100%;
    height: 100%;
    object-fit: contain;
    cursor: pointer;
  }

  .center-play-btn {
    position: absolute;
    width: 52px;
    height: 52px;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.25);
    color: white;
    display: flex;
    align-items: center;
    justify-content: center;
    padding-left: 3px;
    backdrop-filter: blur(8px);
    transition: transform 0.15s, background 0.15s;
    cursor: pointer;
  }

  .center-play-btn:hover {
    transform: scale(1.08);
    background: rgba(0, 0, 0, 0.75);
    border-color: rgba(255, 255, 255, 0.5);
  }

  .skip-toast {
    position: absolute;
    top: 1rem;
    right: 1rem;
    background: rgba(14, 19, 32, 0.9);
    border: 1px solid rgba(244, 63, 94, 0.4);
    color: #FDA4AF;
    font-size: 0.75rem;
    font-weight: 600;
    padding: 0.35rem 0.75rem;
    border-radius: var(--radius-sm);
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.5);
    animation: toastPop 0.25s ease;
    pointer-events: none;
    z-index: 20;
  }

  @keyframes toastPop {
    from { opacity: 0; transform: translateY(-6px); }
    to { opacity: 1; transform: translateY(0); }
  }

  .player-controls {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0.45rem 0.75rem;
    background: rgba(10, 14, 24, 0.95);
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
    gap: 0.6rem;
  }

  .controls-left, .controls-right {
    display: flex;
    align-items: center;
    gap: 0.45rem;
  }

  .ctrl-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.2rem;
    padding: 0.25rem 0.45rem;
    border-radius: 3px;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
    transition: color 0.15s, background 0.15s;
  }

  .ctrl-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.08);
  }

  .play-btn {
    color: var(--text-primary);
  }

  .ctrl-label {
    font-size: 0.7rem;
    font-weight: 600;
  }

  .timecode-display {
    font-size: 0.76rem;
    padding-left: 0.35rem;
    display: flex;
    align-items: center;
    gap: 0.2rem;
  }

  .tc-current {
    color: var(--accent-cyan);
    font-weight: 600;
  }
  .tc-slash {
    color: var(--text-muted);
  }
  .tc-total {
    color: var(--text-secondary);
  }

  .audition-toggle {
    cursor: pointer;
  }
  .audition-toggle input {
    display: none;
  }

  .audition-badge {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.7rem;
    font-weight: 600;
    padding: 0.2rem 0.55rem;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-muted);
    border: 1px solid var(--border-subtle);
    transition: all 0.15s;
  }

  .badge-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .audition-badge.active {
    background: rgba(16, 185, 129, 0.12);
    color: #34D399;
    border-color: rgba(16, 185, 129, 0.3);
  }

  .audition-badge.active .badge-dot {
    background: #10B981;
  }

  .speed-selector {
    display: flex;
    background: rgba(0, 0, 0, 0.35);
    border-radius: 3px;
    padding: 1px;
    border: 1px solid var(--border-subtle);
  }

  .speed-btn {
    font-size: 0.68rem;
    font-weight: 600;
    padding: 0.15rem 0.4rem;
    border-radius: 2px;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
  }

  .speed-btn.active {
    background: rgba(255, 255, 255, 0.12);
    color: white;
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
