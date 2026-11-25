<script>
  import { onMount, onDestroy } from 'svelte';
  import { formatDuration, formatTimecode } from '../lib/utils.js';

  export let duration = 1;
  export let currentTime = 0;
  export let cuts = [];
  export let waveform = null;
  export let paddingSec = 0.25;
  export let onSeek = (timeSec) => {};
  export let onAddCut = (cutData) => {};
  export let onAudition = (startSec, endSec) => {};

  // Zoom & Viewport state
  let zoomLevel = 1; // 1x to 20x
  let viewStart = 0; // In seconds
  let zoomSliderEl;
  let detailTrackEl;
  let minimapTrackEl;
  let detailWaveformCanvas;
  let minimapWaveformCanvas;

  // Selection Range for Custom Cut
  let selectionStart = null; // in seconds
  let selectionEnd = null;   // in seconds
  let isSelectingRange = false;
  let rangeDragAnchor = null;
  let activeHandle = null; // 'in' or 'out' or null

  // Playhead scrubbing state
  let isScrubbing = false;
  let hoverTime = null;
  let hoverX = 0;

  // Custom Cut form metadata
  let customReason = '';
  let isAdding = false;

  $: safeDuration = Math.max(0.1, duration || 1);
  $: viewDuration = safeDuration / zoomLevel;

  // Keep viewStart clamped within valid bounds when duration or zoom changes
  $: if (viewStart + viewDuration > safeDuration) {
    viewStart = Math.max(0, safeDuration - viewDuration);
  }

  // Auto-follow playhead if it goes outside current zoomed viewport while playing
  $: if (zoomLevel > 1 && (currentTime < viewStart || currentTime > viewStart + viewDuration)) {
    viewStart = Math.max(0, Math.min(safeDuration - viewDuration, currentTime - viewDuration / 2));
  }

  $: viewEnd = Math.min(safeDuration, viewStart + viewDuration);

  // Minimap percentages
  $: minimapPlayheadPct = Math.min(100, Math.max(0, (currentTime / safeDuration) * 100));
  $: minimapViewportLeftPct = (viewStart / safeDuration) * 100;
  $: minimapViewportWidthPct = Math.min(100 - minimapViewportLeftPct, (viewDuration / safeDuration) * 100);

  // Zoomed detail track playhead position
  $: detailPlayheadLeftPct = ((currentTime - viewStart) / viewDuration) * 100;

  // Selection percentages in zoomed detail track
  $: hasSelection = selectionStart !== null && selectionEnd !== null && selectionEnd > selectionStart;
  $: selStartClamped = hasSelection ? Math.max(selectionStart, selectionEnd) === selectionEnd ? selectionStart : selectionEnd : 0;
  $: selEndClamped = hasSelection ? Math.max(selectionStart, selectionEnd) : 0;
  $: selDuration = hasSelection ? selEndClamped - selStartClamped : 0;
  $: selLeftPct = hasSelection ? ((selStartClamped - viewStart) / viewDuration) * 100 : 0;
  $: selWidthPct = hasSelection ? ((selEndClamped - selStartClamped) / viewDuration) * 100 : 0;

  // Minimap selection percentages
  $: minimapSelLeftPct = hasSelection ? (selStartClamped / safeDuration) * 100 : 0;
  $: minimapSelWidthPct = hasSelection ? ((selEndClamped - selStartClamped) / safeDuration) * 100 : 0;

  // Dynamic time tick generator for zoomed track
  $: ticks = generateTicks(viewStart, viewEnd, zoomLevel);

  // Re-draw audio waveforms reactively when waveform data or viewport changes
  $: if (detailWaveformCanvas && waveform && waveform.peaks && waveform.peaks.length > 0) {
    drawWaveformCanvas(detailWaveformCanvas, waveform, viewStart, viewEnd, 'rgba(56, 189, 248, 0.42)');
  }
  $: if (minimapWaveformCanvas && waveform && waveform.peaks && waveform.peaks.length > 0) {
    drawWaveformCanvas(minimapWaveformCanvas, waveform, 0, safeDuration, 'rgba(148, 163, 184, 0.35)');
  }

  function drawWaveformCanvas(canvas, wf, startSec, endSec, fillStyle) {
    const rect = canvas.getBoundingClientRect();
    const cssW = Math.max(1, Math.floor(rect.width));
    const cssH = Math.max(1, Math.floor(rect.height));
    const dpr = Math.min(window.devicePixelRatio || 1, 2);

    if (canvas.width !== cssW * dpr || canvas.height !== cssH * dpr) {
      canvas.width = cssW * dpr;
      canvas.height = cssH * dpr;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, cssW, cssH);

    const peaks = wf.peaks;
    const bps = wf.bins_per_sec || 20;
    const totalBins = peaks.length;
    const spanSec = Math.max(0.01, endSec - startSec);
    const midY = cssH / 2;
    const barStep = 2; // 2px per bar for crisp look
    const barW = 1.5;

    ctx.fillStyle = fillStyle;
    for (let x = 0; x < cssW; x += barStep) {
      const t0 = startSec + (x / cssW) * spanSec;
      const t1 = startSec + ((x + barStep) / cssW) * spanSec;
      const idx0 = Math.max(0, Math.min(totalBins - 1, Math.floor(t0 * bps)));
      const idx1 = Math.max(idx0, Math.min(totalBins - 1, Math.ceil(t1 * bps)));

      let peak = 0;
      for (let i = idx0; i <= idx1; i++) {
        if (peaks[i] > peak) peak = peaks[i];
      }

      const barH = Math.max(1.5, peak * (cssH * 0.84));
      ctx.fillRect(x, midY - barH / 2, barW, barH);
    }

    ctx.restore();
  }

  function generateTicks(start, end, zoom) {
    const span = end - start;
    let step = 10;
    if (span <= 5) step = 0.5;
    else if (span <= 15) step = 1;
    else if (span <= 30) step = 2;
    else if (span <= 60) step = 5;
    else if (span <= 180) step = 15;
    else if (span <= 600) step = 30;
    else step = 60;

    const list = [];
    const firstTick = Math.ceil(start / step) * step;
    for (let t = firstTick; t <= end; t += step) {
      const pct = ((t - start) / span) * 100;
      list.push({ time: t, pct, isMajor: t % (step * 2) === 0 });
    }
    return list;
  }

  // Keyboard Shortcuts for In/Out and Frame Precision
  function handleKeyDown(e) {
    // Only capture if not focused in an input/textarea
    if (['INPUT', 'TEXTAREA', 'SELECT'].includes(document.activeElement?.tagName)) return;

    if (e.key === 'i' || e.key === 'I') {
      e.preventDefault();
      markIn();
    } else if (e.key === 'o' || e.key === 'O') {
      e.preventDefault();
      markOut();
    } else if (e.key === 'Escape') {
      clearSelection();
    } else if ((e.key === 'c' || e.key === 'C') && hasSelection) {
      e.preventDefault();
      handleAddSelectionCut();
    } else if (e.key === 'ArrowLeft' && e.shiftKey) {
      e.preventDefault();
      onSeek(Math.max(0, currentTime - 1.0));
    } else if (e.key === 'ArrowRight' && e.shiftKey) {
      e.preventDefault();
      onSeek(Math.min(safeDuration, currentTime + 1.0));
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      onSeek(Math.max(0, currentTime - (1 / 30)));
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      onSeek(Math.min(safeDuration, currentTime + (1 / 30)));
    }
  }

  onMount(() => {
    window.addEventListener('keydown', handleKeyDown);
  });

  onDestroy(() => {
    window.removeEventListener('keydown', handleKeyDown);
  });

  // --- Zoom Controls ---
  function setZoom(newZoom) {
    const clamped = Math.max(1, Math.min(20, Math.round(newZoom * 10) / 10));
    const oldRatio = (currentTime - viewStart) / viewDuration;
    zoomLevel = clamped;
    // Keep current time anchored at same relative position if possible
    viewStart = Math.max(0, Math.min(safeDuration - (safeDuration / zoomLevel), currentTime - oldRatio * (safeDuration / zoomLevel)));
  }

  function handleWheelZoom(e) {
    if (e.ctrlKey || e.metaKey || e.altKey) {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 1.25 : 0.8;
      setZoom(zoomLevel * factor);
    } else if (zoomLevel > 1 && e.shiftKey) {
      // Horizontal pan
      e.preventDefault();
      const panSec = (e.deltaY / 300) * viewDuration;
      viewStart = Math.max(0, Math.min(safeDuration - viewDuration, viewStart + panSec));
    }
  }

  // --- Minimap Viewport Dragging ---
  let isDraggingMinimap = false;
  function handleMinimapDown(e) {
    if (!minimapTrackEl) return;
    isDraggingMinimap = true;
    updateMinimapFromEvent(e);
    window.addEventListener('pointermove', handleMinimapMove);
    window.addEventListener('pointerup', handleMinimapUp);
  }

  function handleMinimapMove(e) {
    if (isDraggingMinimap) updateMinimapFromEvent(e);
  }

  function handleMinimapUp() {
    isDraggingMinimap = false;
    window.removeEventListener('pointermove', handleMinimapMove);
    window.removeEventListener('pointerup', handleMinimapUp);
  }

  function updateMinimapFromEvent(e) {
    const rect = minimapTrackEl.getBoundingClientRect();
    const x = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
    const centerTime = (x / rect.width) * safeDuration;
    viewStart = Math.max(0, Math.min(safeDuration - viewDuration, centerTime - viewDuration / 2));
    onSeek(centerTime);
  }

  // --- Zoomed Scrubber Track Pointer Events ---
  function handleDetailPointerDown(e) {
    // If user clicked directly on handle, don't restart selection
    if (e.target.classList.contains('handle-in')) {
      activeHandle = 'in';
      startHandleDrag();
      return;
    }
    if (e.target.classList.contains('handle-out')) {
      activeHandle = 'out';
      startHandleDrag();
      return;
    }

    const clickedTime = getTimeFromDetailEvent(e);

    // If Shift key is held, or if starting selection drag
    if (e.shiftKey) {
      isSelectingRange = true;
      rangeDragAnchor = clickedTime;
      selectionStart = clickedTime;
      selectionEnd = clickedTime;
      window.addEventListener('pointermove', handleRangeDragMove);
      window.addEventListener('pointerup', handleRangeDragUp);
    } else {
      // Normal scrub
      isScrubbing = true;
      onSeek(clickedTime);
      window.addEventListener('pointermove', handleScrubMove);
      window.addEventListener('pointerup', handleScrubUp);
    }
  }

  function getTimeFromDetailEvent(e) {
    if (!detailTrackEl) return 0;
    const rect = detailTrackEl.getBoundingClientRect();
    const x = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
    const ratio = x / rect.width;
    return viewStart + ratio * viewDuration;
  }

  function handleScrubMove(e) {
    if (isScrubbing) {
      const t = getTimeFromDetailEvent(e);
      onSeek(t);
    }
  }

  function handleScrubUp() {
    isScrubbing = false;
    window.removeEventListener('pointermove', handleScrubMove);
    window.removeEventListener('pointerup', handleScrubUp);
  }

  function handleRangeDragMove(e) {
    if (isSelectingRange && rangeDragAnchor !== null) {
      const t = getTimeFromDetailEvent(e);
      selectionStart = Math.min(rangeDragAnchor, t);
      selectionEnd = Math.max(rangeDragAnchor, t);
    }
  }

  function handleRangeDragUp() {
    isSelectingRange = false;
    window.removeEventListener('pointermove', handleRangeDragMove);
    window.removeEventListener('pointerup', handleRangeDragUp);
    // If range is tiny, treat as a single click seek
    if (selectionStart !== null && selectionEnd !== null && Math.abs(selectionEnd - selectionStart) < 0.1) {
      onSeek(selectionStart);
      selectionStart = null;
      selectionEnd = null;
    }
  }

  // --- Handle dragging (In / Out boundary adjustments) ---
  function startHandleDrag() {
    window.addEventListener('pointermove', handleHandleMove);
    window.addEventListener('pointerup', handleHandleUp);
  }

  function handleHandleMove(e) {
    const t = getTimeFromDetailEvent(e);
    if (activeHandle === 'in') {
      selectionStart = Math.min(t, (selectionEnd || safeDuration) - 0.05);
    } else if (activeHandle === 'out') {
      selectionEnd = Math.max(t, (selectionStart || 0) + 0.05);
    }
  }

  function handleHandleUp() {
    activeHandle = null;
    window.removeEventListener('pointermove', handleHandleMove);
    window.removeEventListener('pointerup', handleHandleUp);
  }

  // --- Range Actions ---
  function markIn() {
    selectionStart = currentTime;
    if (selectionEnd === null || selectionEnd <= selectionStart) {
      selectionEnd = Math.min(safeDuration, selectionStart + 2.0);
    }
  }

  function markOut() {
    selectionEnd = currentTime;
    if (selectionStart === null || selectionStart >= selectionEnd) {
      selectionStart = Math.max(0, selectionEnd - 2.0);
    }
  }

  function clearSelection() {
    selectionStart = null;
    selectionEnd = null;
    customReason = '';
  }

  function nudgeIn(deltaSec) {
    if (selectionStart === null) selectionStart = currentTime;
    selectionStart = Math.max(0, Math.min((selectionEnd || safeDuration) - 0.033, selectionStart + deltaSec));
    onSeek(selectionStart);
  }

  function nudgeOut(deltaSec) {
    if (selectionEnd === null) selectionEnd = Math.min(safeDuration, (selectionStart || currentTime) + 2.0);
    selectionEnd = Math.min(safeDuration, Math.max((selectionStart || 0) + 0.033, selectionEnd + deltaSec));
    onSeek(selectionEnd);
  }

  function handleAuditionSelection() {
    if (!hasSelection) return;
    if (onAudition) {
      onAudition(selStartClamped, selEndClamped);
    } else {
      onSeek(selStartClamped);
    }
  }

  async function handleAddSelectionCut() {
    if (!hasSelection) return;
    isAdding = true;
    try {
      await onAddCut({
        start_sec: Number(selStartClamped.toFixed(3)),
        end_sec: Number(selEndClamped.toFixed(3)),
        category: 'CUSTOM',
        reason: customReason.trim() || 'Manual custom cut',
        transcript_snippet: '',
        approved: true
      });
      clearSelection();
    } catch (err) {
      console.error('Failed to add custom cut:', err);
    } finally {
      isAdding = false;
    }
  }

  function handleDetailHover(e) {
    const t = getTimeFromDetailEvent(e);
    hoverTime = t;
    if (detailTrackEl) {
      const rect = detailTrackEl.getBoundingClientRect();
      hoverX = Math.max(0, Math.min(rect.width, e.clientX - rect.left));
    }
  }

  function handleDetailLeave() {
    hoverTime = null;
  }
</script>

<div class="timeline-studio-panel">
  <!-- Panel Top Bar: Title, Legend & Zoom Controls -->
  <div class="panel-header">
    <div class="header-left">
      <div class="title-badge">
        <span class="timeline-title">Timeline</span>
      </div>

      <!-- Minimal Category Legend -->
      <div class="legend-row">
        <span class="legend-item"><span class="legend-dot dot-keep"></span> Kept</span>
        <span class="legend-item"><span class="legend-dot dot-tech"></span> Tech</span>
        <span class="legend-item"><span class="legend-dot dot-sem"></span> Semantic</span>
        <span class="legend-item"><span class="legend-dot dot-custom"></span> Custom</span>
      </div>
    </div>

    <!-- Zoom & Time Controls -->
    <div class="zoom-controls-group">
      <div class="zoom-pill-box">
        <button class="btn-zoom-step" on:click={() => setZoom(zoomLevel - 1)} disabled={zoomLevel <= 1} title="Zoom Out (-)">−</button>
        <span class="zoom-value font-mono">{zoomLevel.toFixed(1)}x</span>
        <button class="btn-zoom-step" on:click={() => setZoom(zoomLevel + 1)} disabled={zoomLevel >= 20} title="Zoom In (+)">+</button>
      </div>

      <input 
        bind:this={zoomSliderEl}
        type="range" 
        min="1" 
        max="20" 
        step="0.5" 
        value={zoomLevel} 
        on:input={(e) => setZoom(parseFloat(e.target.value))}
        class="zoom-slider" 
        title="Adjust timeline magnification"
      />

      <button 
        class="btn-zoom-reset {zoomLevel === 1 ? 'is-fit' : ''}" 
        on:click={() => setZoom(1)} 
        title="Reset to 1x full view"
      >
        Fit
      </button>

      <!-- Time Readout -->
      <div class="timecode-display font-mono">
        <span class="tc-active">{formatTimecode(currentTime)}</span>
        <span class="tc-slash">/</span>
        <span class="tc-total">{formatTimecode(duration)}</span>
      </div>
    </div>
  </div>

  <!-- 1. OVERVIEW MINIMAP (Entire Video) -->
  <div class="minimap-wrapper">
    <div 
      class="minimap-track" 
      bind:this={minimapTrackEl}
      on:pointerdown={handleMinimapDown}
      role="slider"
      tabindex="0"
      aria-label="Timeline Overview Minimap"
      aria-valuemin={0}
      aria-valuemax={safeDuration}
      aria-valuenow={currentTime}
      title="Click or drag viewport to pan across entire video"
    >
      <!-- Base footage -->
      <div class="minimap-base"></div>
      <canvas bind:this={minimapWaveformCanvas} class="waveform-canvas"></canvas>

      <!-- Cut segments on minimap -->
      {#each cuts as cut (cut.id)}
        {@const pad = paddingSec || 0.25}
        {@const cStart = cut.approved ? Math.max(0, cut.start_sec + pad) : cut.start_sec}
        {@const cEnd = cut.approved ? Math.min(safeDuration, cut.end_sec - pad) : cut.end_sec}
        {@const lPct = (cStart / safeDuration) * 100}
        {@const wPct = Math.max(0.3, ((cEnd - cStart) / safeDuration) * 100)}
        <div 
          class="minimap-cut {cut.category.toLowerCase()}" 
          style="left: {lPct}%; width: {wPct}%;"
        ></div>
      {/each}

      <!-- Selection preview on minimap -->
      {#if hasSelection}
        <div 
          class="minimap-selection" 
          style="left: {minimapSelLeftPct}%; width: {minimapSelWidthPct}%;"
        ></div>
      {/if}

      <!-- Zoom Viewport Window -->
      <div 
        class="minimap-viewport-window" 
        style="left: {minimapViewportLeftPct}%; width: {minimapViewportWidthPct}%;"
      ></div>

      <!-- Playhead dot -->
      <div class="minimap-playhead" style="left: {minimapPlayheadPct}%;"></div>
    </div>
  </div>

  <!-- 2. HIGH-RES ZOOMED TIMELINE SCRUBBER -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div 
    class="detail-scrubber-container"
    on:wheel={handleWheelZoom}
  >
    <!-- Time Ruler Ticks -->
    <div class="time-ruler">
      {#each ticks as tick}
        <div class="ruler-tick {tick.isMajor ? 'major' : ''}" style="left: {tick.pct}%;">
          <div class="tick-line"></div>
          <span class="tick-label font-mono">{formatDuration(tick.time)}</span>
        </div>
      {/each}
    </div>

    <!-- Main High-Res Track -->
    <div 
      class="detail-track" 
      bind:this={detailTrackEl}
      on:pointerdown={handleDetailPointerDown}
      on:mousemove={handleDetailHover}
      on:mouseleave={handleDetailLeave}
      role="slider"
      aria-label="High-resolution video scrubber"
      aria-valuemin={viewStart}
      aria-valuemax={viewEnd}
      aria-valuenow={currentTime}
      tabindex="0"
    >
      <!-- Base kept clip gradient -->
      <div class="detail-track-base"></div>
      <canvas bind:this={detailWaveformCanvas} class="waveform-canvas"></canvas>

      <!-- Render cuts visible within current zoomed viewport -->
      {#each cuts as cut (cut.id)}
        {@const pad = paddingSec || 0.25}
        {@const cStart = cut.approved ? Math.max(0, cut.start_sec + pad) : cut.start_sec}
        {@const cEnd = cut.approved ? Math.min(safeDuration, cut.end_sec - pad) : cut.end_sec}
        
        <!-- Only render if overlaps current zoomed viewport -->
        {#if cEnd >= viewStart && cStart <= viewEnd}
          {@const lPct = ((cStart - viewStart) / viewDuration) * 100}
          {@const wPct = Math.max(0.2, ((cEnd - cStart) / viewDuration) * 100)}
          <div 
            class="detail-cut-block {cut.approved ? 'is-cut' : 'is-kept'} {cut.category.toLowerCase()}"
            style="left: {lPct}%; width: {wPct}%;"
            title="Cut #{cut.id} [{cut.category}]: {cut.reason} ({formatDuration(cut.start_sec)} - {formatDuration(cut.end_sec)})"
          >
            {#if wPct > 4}
              <span class="cut-block-label font-mono">#{cut.id}</span>
            {/if}
          </div>
        {/if}
      {/each}

      <!-- Interactive Custom Selection Range Marquee -->
      {#if hasSelection}
        <div 
          class="selection-marquee"
          style="left: {selLeftPct}%; width: {selWidthPct}%;"
        >
          <!-- Left Handle (In Point) -->
          <div 
            class="range-handle handle-in" 
            title="Drag to trim In point ({formatDuration(selStartClamped)})"
          >
            <span class="handle-pill font-mono">{formatDuration(selStartClamped)}</span>
          </div>

          <!-- Selection Body Fill -->
          <div class="selection-body-pattern">
            <span class="selection-dur-badge font-mono">{selDuration.toFixed(2)}s</span>
          </div>

          <!-- Right Handle (Out Point) -->
          <div 
            class="range-handle handle-out" 
            title="Drag to trim Out point ({formatDuration(selEndClamped)})"
          >
            <span class="handle-pill font-mono">{formatDuration(selEndClamped)}</span>
          </div>
        </div>
      {/if}

      <!-- Hover Guide Line & Timestamp -->
      {#if hoverTime !== null}
        <div class="hover-guide" style="left: {hoverX}px;">
          <span class="hover-timestamp font-mono">{formatTimecode(hoverTime)}</span>
        </div>
      {/if}

      <!-- Playhead Scrub Bar -->
      {#if currentTime >= viewStart && currentTime <= viewEnd}
        <div class="detail-playhead" style="left: {detailPlayheadLeftPct}%;">
          <div class="playhead-badge font-mono">{formatDuration(currentTime)}</div>
          <div class="playhead-line"></div>
        </div>
      {/if}
    </div>
  </div>

  <!-- 3. GRANULAR SELECTION & ACTION TOOLBAR -->
  <div class="selection-toolbar">
    <!-- In / Out Point Buttons & Precision Micro-Nudges -->
    <div class="toolbar-left">
      <div class="mark-btn-group">
        <button 
          class="btn-mark {selectionStart !== null ? 'has-val' : ''}" 
          on:click={markIn} 
          title="Mark In point at current playhead (Press 'I')"
        >
          <span class="key-shortcut">I</span> Mark In
        </button>

        <div class="nudge-btns">
          <button class="btn-nudge" on:click={() => nudgeIn(-1 / 30)} title="Step In point backward 1 frame (-1f)">-1f</button>
          <button class="btn-nudge" on:click={() => nudgeIn(1 / 30)} title="Step In point forward 1 frame (+1f)">+1f</button>
          <button class="btn-nudge" on:click={() => nudgeIn(-0.1)} title="Nudge In -0.1s">-0.1s</button>
          <button class="btn-nudge" on:click={() => nudgeIn(0.1)} title="Nudge In +0.1s">+0.1s</button>
        </div>
      </div>

      <div class="mark-btn-group">
        <button 
          class="btn-mark {selectionEnd !== null ? 'has-val' : ''}" 
          on:click={markOut} 
          title="Mark Out point at current playhead (Press 'O')"
        >
          <span class="key-shortcut">O</span> Mark Out
        </button>

        <div class="nudge-btns">
          <button class="btn-nudge" on:click={() => nudgeOut(-1 / 30)} title="Step Out point backward 1 frame (-1f)">-1f</button>
          <button class="btn-nudge" on:click={() => nudgeOut(1 / 30)} title="Step Out point forward 1 frame (+1f)">+1f</button>
          <button class="btn-nudge" on:click={() => nudgeOut(-0.1)} title="Nudge Out -0.1s">-0.1s</button>
          <button class="btn-nudge" on:click={() => nudgeOut(0.1)} title="Nudge Out +0.1s">+0.1s</button>
        </div>
      </div>

      {#if hasSelection}
        <button class="btn-clear" on:click={clearSelection} title="Clear cut range selection (Esc)">
          ✕ Clear
        </button>
      {/if}
    </div>

    <!-- Right: Selection Confirmation, Reason Input & Commit Action -->
    <div class="toolbar-right">
      {#if hasSelection}
        <div class="selection-metrics font-mono">
          <span class="sel-tag">RANGE</span>
          <span class="sel-time">{formatDuration(selStartClamped)} → {formatDuration(selEndClamped)}</span>
          <span class="sel-dur font-bold">({selDuration.toFixed(2)}s)</span>
        </div>

        <button 
          class="btn-audition-range" 
          on:click={handleAuditionSelection}
          title="Audition only the selected cut segment in the video player"
        >
          ▶ Audition
        </button>

        <input 
          type="text" 
          placeholder="Cut reason (e.g. Cough, pause, irrelevant)"
          bind:value={customReason}
          class="custom-reason-input"
          on:keydown={(e) => { if (e.key === 'Enter') handleAddSelectionCut(); }}
        />

        <button 
          class="btn-commit-custom-cut" 
          on:click={handleAddSelectionCut}
          disabled={isAdding}
          title="Add this range as an approved Custom Editorial Cut (Press 'C')"
        >
          {isAdding ? 'Adding...' : '+ Add Cut (C)'}
        </button>
      {:else}
        <div class="hint-text">
          <span>Shift + drag or <kbd>I</kbd> / <kbd>O</kbd> to select cut range</span>
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .timeline-studio-panel {
    background: var(--bg-card);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.85rem 1rem;
    margin-bottom: 1rem;
    backdrop-filter: blur(12px);
  }

  /* Header */
  .panel-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-bottom: 0.6rem;
    flex-wrap: wrap;
    gap: 0.75rem;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: 1rem;
    flex-wrap: wrap;
  }

  .title-badge {
    display: flex;
    align-items: center;
  }

  .timeline-title {
    font-size: 0.75rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-secondary);
  }

  .legend-row {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .legend-item {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }

  .legend-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }
  .dot-keep { background: #10B981; }
  .dot-tech { background: #F59E0B; }
  .dot-sem { background: #0EA5E9; }
  .dot-custom { background: #D946EF; }

  /* Zoom Controls */
  .zoom-controls-group {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .zoom-pill-box {
    display: flex;
    align-items: center;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-full);
    padding: 0.1rem 0.3rem;
    gap: 0.2rem;
  }

  .btn-zoom-step {
    background: rgba(255, 255, 255, 0.06);
    border: none;
    color: var(--text-primary);
    width: 18px;
    height: 18px;
    border-radius: 50%;
    cursor: pointer;
    font-weight: bold;
    display: flex;
    align-items: center;
    justify-content: center;
    line-height: 1;
    font-size: 0.7rem;
    transition: background 0.15s;
  }
  .btn-zoom-step:hover:not(:disabled) {
    background: var(--accent-primary);
    color: white;
  }
  .btn-zoom-step:disabled {
    opacity: 0.25;
    cursor: not-allowed;
  }

  .zoom-value {
    font-size: 0.7rem;
    font-weight: 600;
    color: var(--text-primary);
    min-width: 28px;
    text-align: center;
  }

  .zoom-slider {
    width: 70px;
    height: 3px;
    accent-color: var(--accent-primary);
    cursor: pointer;
  }

  .btn-zoom-reset {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.68rem;
    font-weight: 600;
    padding: 0.2rem 0.5rem;
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: all 0.15s;
  }
  .btn-zoom-reset:hover {
    background: rgba(255, 255, 255, 0.12);
    color: white;
  }
  .btn-zoom-reset.is-fit {
    opacity: 0.5;
  }

  .timecode-display {
    font-size: 0.76rem;
    font-weight: 600;
    background: rgba(0, 0, 0, 0.35);
    padding: 0.2rem 0.6rem;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
  }
  .tc-active { color: var(--accent-cyan); }
  .tc-slash { color: var(--text-muted); margin: 0 0.2rem; }
  .tc-total { color: var(--text-secondary); }

  /* 1. Minimap */
  .minimap-wrapper {
    margin-bottom: 0.5rem;
  }

  .minimap-track {
    position: relative;
    height: 8px;
    background: rgba(0, 0, 0, 0.4);
    border: 1px solid var(--border-subtle);
    border-radius: 2px;
    cursor: pointer;
    overflow: hidden;
  }

  .minimap-base {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 100%;
    background: rgba(16, 185, 129, 0.2);
  }

  .minimap-cut {
    position: absolute;
    top: 0;
    height: 100%;
    pointer-events: none;
  }
  .minimap-cut.technical { background: #F59E0B; }
  .minimap-cut.semantic { background: #0EA5E9; }
  .minimap-cut.custom { background: #D946EF; }

  .minimap-selection {
    position: absolute;
    top: 0;
    height: 100%;
    background: rgba(217, 70, 239, 0.5);
    pointer-events: none;
  }

  .minimap-viewport-window {
    position: absolute;
    top: 0;
    height: 100%;
    border: 1px solid rgba(255, 255, 255, 0.8);
    background: rgba(255, 255, 255, 0.12);
    border-radius: 1px;
    pointer-events: none;
  }

  .minimap-playhead {
    position: absolute;
    top: 0;
    width: 1.5px;
    height: 100%;
    background: #F43F5E;
    pointer-events: none;
  }

  /* 2. Detail Scrubber Track */
  .detail-scrubber-container {
    position: relative;
    margin-bottom: 0.65rem;
    user-select: none;
  }

  .time-ruler {
    position: relative;
    height: 16px;
    background: rgba(0, 0, 0, 0.35);
    border-top-left-radius: var(--radius-sm);
    border-top-right-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    border-bottom: none;
    overflow: hidden;
  }

  .ruler-tick {
    position: absolute;
    top: 0;
    bottom: 0;
    pointer-events: none;
  }

  .tick-line {
    width: 1px;
    height: 5px;
    background: rgba(255, 255, 255, 0.15);
  }

  .ruler-tick.major .tick-line {
    height: 8px;
    background: rgba(255, 255, 255, 0.35);
  }

  .tick-label {
    position: absolute;
    top: 2px;
    left: 3px;
    font-size: 0.6rem;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .detail-track {
    position: relative;
    height: 40px;
    background: rgba(10, 14, 24, 0.9);
    border: 1px solid var(--border-subtle);
    border-bottom-left-radius: var(--radius-sm);
    border-bottom-right-radius: var(--radius-sm);
    cursor: crosshair;
    overflow: visible;
  }

  .waveform-canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 1;
  }

  .detail-track-base {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    height: 100%;
    background: rgba(16, 185, 129, 0.12);
  }

  .detail-cut-block {
    position: absolute;
    top: 0;
    height: 100%;
    pointer-events: none;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }

  .detail-cut-block.is-cut.technical {
    background: rgba(245, 158, 11, 0.28);
    border-left: 1.5px solid #F59E0B;
    border-right: 1.5px solid #F59E0B;
  }

  .detail-cut-block.is-cut.semantic {
    background: rgba(14, 165, 233, 0.28);
    border-left: 1.5px solid #0EA5E9;
    border-right: 1.5px solid #0EA5E9;
  }

  .detail-cut-block.is-cut.custom {
    background: rgba(217, 70, 239, 0.3);
    border-left: 1.5px solid #D946EF;
    border-right: 1.5px solid #D946EF;
  }

  .detail-cut-block.is-kept {
    opacity: 0.25;
    background: rgba(255, 255, 255, 0.08);
  }

  .cut-block-label {
    font-size: 0.62rem;
    font-weight: 700;
    color: var(--text-primary);
    pointer-events: none;
    opacity: 0.85;
  }

  /* Selection Marquee Overlay */
  .selection-marquee {
    position: absolute;
    top: 0;
    bottom: 0;
    background: rgba(217, 70, 239, 0.16);
    border: 1px solid #D946EF;
    z-index: 10;
    pointer-events: auto;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .selection-body-pattern {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .selection-dur-badge {
    background: rgba(0, 0, 0, 0.75);
    color: #F5D0FE;
    font-size: 0.68rem;
    font-weight: 700;
    padding: 0.15rem 0.4rem;
    border-radius: 2px;
    border: 1px solid rgba(217, 70, 239, 0.5);
    pointer-events: none;
    white-space: nowrap;
  }

  .range-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 6px;
    background: #E879F9;
    cursor: ew-resize;
    z-index: 15;
    border-radius: 1px;
    transition: background 0.15s;
  }
  .range-handle:hover {
    background: #FFFFFF;
  }

  .handle-in {
    left: -3px;
  }
  .handle-out {
    right: -3px;
  }

  .handle-pill {
    position: absolute;
    top: -20px;
    left: 50%;
    transform: translateX(-50%);
    background: #18181B;
    color: #F5D0FE;
    font-size: 0.62rem;
    font-weight: 600;
    padding: 0.1rem 0.35rem;
    border-radius: 2px;
    border: 1px solid rgba(217, 70, 239, 0.6);
    white-space: nowrap;
    pointer-events: none;
  }

  /* Hover Guide */
  .hover-guide {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1px;
    background: rgba(255, 255, 255, 0.5);
    pointer-events: none;
    z-index: 20;
  }

  .hover-timestamp {
    position: absolute;
    bottom: 100%;
    left: 50%;
    transform: translateX(-50%);
    background: rgba(0, 0, 0, 0.85);
    color: white;
    font-size: 0.65rem;
    padding: 0.15rem 0.35rem;
    border-radius: 2px;
    white-space: nowrap;
    border: 1px solid rgba(255, 255, 255, 0.15);
  }

  /* Playhead */
  .detail-playhead {
    position: absolute;
    top: -6px;
    bottom: 0;
    width: 1.5px;
    background: #F43F5E;
    pointer-events: none;
    z-index: 25;
  }

  .playhead-badge {
    position: absolute;
    top: -12px;
    left: 50%;
    transform: translateX(-50%);
    background: #F43F5E;
    color: white;
    font-size: 0.62rem;
    font-weight: 700;
    padding: 0.05rem 0.3rem;
    border-radius: 2px;
    white-space: nowrap;
  }

  .playhead-line {
    width: 100%;
    height: 100%;
  }

  /* 3. Action Toolbar */
  .selection-toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem;
    background: rgba(0, 0, 0, 0.25);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 0.45rem 0.75rem;
  }

  .toolbar-left {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex-wrap: wrap;
  }

  .mark-btn-group {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }

  .btn-mark {
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 0.72rem;
    font-weight: 600;
    padding: 0.25rem 0.55rem;
    border-radius: 3px;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 0.3rem;
    transition: all 0.15s;
  }
  .btn-mark:hover {
    background: rgba(255, 255, 255, 0.12);
    color: white;
  }
  .btn-mark.has-val {
    border-color: #D946EF;
    color: #F5D0FE;
  }

  .key-shortcut {
    background: rgba(0, 0, 0, 0.35);
    border: 1px solid rgba(255, 255, 255, 0.15);
    font-size: 0.62rem;
    padding: 0.05rem 0.25rem;
    border-radius: 2px;
    color: var(--accent-cyan);
  }

  .nudge-btns {
    display: flex;
    gap: 1px;
  }

  .btn-nudge {
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 0.65rem;
    font-family: var(--font-mono);
    padding: 0.2rem 0.35rem;
    border-radius: 2px;
    cursor: pointer;
    transition: all 0.15s;
  }
  .btn-nudge:hover {
    background: rgba(255, 255, 255, 0.12);
    color: white;
  }

  .btn-clear {
    background: transparent;
    border: 1px solid rgba(244, 63, 94, 0.3);
    color: #FDA4AF;
    font-size: 0.7rem;
    font-weight: 600;
    padding: 0.25rem 0.5rem;
    border-radius: 3px;
    cursor: pointer;
    transition: all 0.15s;
  }
  .btn-clear:hover {
    background: rgba(244, 63, 94, 0.15);
    color: white;
  }

  .toolbar-right {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    flex-wrap: wrap;
  }

  .selection-metrics {
    font-size: 0.74rem;
    display: flex;
    align-items: center;
    gap: 0.3rem;
    color: var(--text-secondary);
  }

  .sel-tag {
    color: #E879F9;
    font-weight: 700;
    font-size: 0.68rem;
    letter-spacing: 0.05em;
  }

  .sel-time {
    color: white;
  }

  .sel-dur {
    color: #F5D0FE;
  }

  .btn-audition-range {
    background: rgba(6, 182, 212, 0.1);
    border: 1px solid rgba(6, 182, 212, 0.3);
    color: #38BDF8;
    font-size: 0.72rem;
    font-weight: 600;
    padding: 0.25rem 0.6rem;
    border-radius: 3px;
    cursor: pointer;
    transition: all 0.15s;
  }
  .btn-audition-range:hover {
    background: rgba(6, 182, 212, 0.2);
    color: white;
  }

  .custom-reason-input {
    background: rgba(0, 0, 0, 0.4);
    border: 1px solid var(--border-subtle);
    color: white;
    font-size: 0.74rem;
    padding: 0.25rem 0.55rem;
    border-radius: 3px;
    min-width: 180px;
    outline: none;
    transition: border-color 0.15s;
  }
  .custom-reason-input:focus {
    border-color: #D946EF;
  }

  .btn-commit-custom-cut {
    background: #A855F7;
    border: none;
    color: white;
    font-size: 0.75rem;
    font-weight: 600;
    padding: 0.3rem 0.75rem;
    border-radius: 3px;
    cursor: pointer;
    transition: all 0.15s;
    white-space: nowrap;
  }
  .btn-commit-custom-cut:hover:not(:disabled) {
    background: #9333EA;
  }
  .btn-commit-custom-cut:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .hint-text {
    font-size: 0.72rem;
    color: var(--text-muted);
  }

  kbd {
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.15);
    padding: 0.05rem 0.3rem;
    border-radius: 2px;
    font-family: var(--font-mono);
    color: var(--text-primary);
  }

  .font-mono {
    font-family: var(--font-mono);
  }
  .font-bold {
    font-weight: 700;
  }
</style>
