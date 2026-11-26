<script>
  import { onMount, tick } from 'svelte';
  import {
    generateShorts,
    saveShorts,
    getShortCaptions,
    saveShortCaptions,
    renderShorts,
    mapEditedToSource,
    extractPreviewFrame,
    saveShortCrop,
    readImageDataUrl,
    listSystemFonts,
    getAppSettings,
    pickFile,
    listenTauriEvent,
  } from '../lib/api.js';
  import { runBackgroundTask } from '../lib/tasks.js';
  import { formatDuration } from '../lib/utils.js';

  export let episodeId = 1;
  export let episodeTitle = '';
  export let episodeSummary = '';
  export let currentTime = 0;
  export let shorts = [];
  export let savedCrop = null;
  export let finalDurationSec = 0;
  export let onShortsChange = (updated) => {};
  export let onCropChange = (crop) => {};
  export let onPreviewShort = (sourceStartSec) => {};

  let targetCount = 5;
  let layout = 'branded_card';
  let burnCaptions = true;
  let subtitleStyle = 'static'; // 'static' | 'highlight'
  let loudnorm = true;
  let tightPacing = true;
  let punchInZoom = true;

  // GFG webinar-flow Editorial Focus (collapsible config)
  let showEditorialFocus = false;
  let bigIdea = '';
  let actionFocus = 'Balanced (Spiritual & Practical)';

  // Collapsible config segments for minimalist workspace
  let showDesigner = false;
  let showExportOpts = false;

  // Per-card collapsible drawers & caption proofreading state
  let expandedArc = {};
  let expandedCaptions = {};
  let captionsMap = {};      // clipId -> [{ start_sec, end_sec, text }]
  let loadingCaptions = {};  // clipId -> bool
  let savingCaptions = {};   // clipId -> bool
  let savedNotice = {};      // clipId -> string
  let copiedClipId = null;

  // Branded Card Designer state
  let orgName = 'God-First Generation';
  let seriesHashtag = '#MRG1010';
  let cardTitle = '';
  let logoPath = '';
  let logoDataUrl = '';
  let bgImagePath = '';
  let bgImageDataUrl = '';
  let bgColor = '#12601F';
  let logoScalePct = 100;
  let captionFontSize = 50;
  let availableFonts = ['DejaVu Sans', 'Liberation Sans', 'Segoe UI', 'Arial', 'Georgia'];
  let tagStyle = { font_family: 'DejaVu Sans', font_size: 64, font_style: 'bold_italic' };
  let titleStyle = { font_family: 'DejaVu Sans', font_size: 50, font_style: 'bold_italic' };
  let captionFontFamily = 'DejaVu Sans';
  let captionFontStyle = 'bold';

  function cssWeightStyle(st) {
    const s = (st || 'bold').toLowerCase();
    if (s === 'normal' || s === 'regular') return 'font-weight: 400; font-style: normal;';
    if (s === 'italic') return 'font-weight: 400; font-style: italic;';
    if (s === 'bold_italic') return 'font-weight: 700; font-style: italic;';
    return 'font-weight: 700; font-style: normal;';
  }

  // Convener Frame Cropper state (normalized 0..1)
  let crop = { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
  let frameDataUrl = '';
  let isLoadingFrame = false;
  let cropContainerEl;
  let previewCanvasEl;
  let loadedFrameImg = null;
  let isDraggingCrop = false;
  let dragStart = null;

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
  $: displayTag = seriesHashtag.trim()
    ? `${seriesHashtag.trim().toUpperCase()} - EPISODE ${episodeId}`
    : `EPISODE ${episodeId}`;
  $: displayCardTitle = (cardTitle || episodeTitle || 'EPISODE TITLE').trim().toUpperCase();
  $: sampleCaption =
    shorts.find((s) => s.selected && s.hook)?.hook ||
    "So don't ignore the present for something that is futuristic, a promise that is futuristic.";

  onMount(async () => {
    cardTitle = episodeTitle || '';
    if (savedCrop) {
      crop = { ...savedCrop };
    }
    await loadBrandingDefaults();
    try {
      const fonts = await listSystemFonts();
      if (Array.isArray(fonts) && fonts.length > 0) availableFonts = fonts;
    } catch (e) {
      console.warn('Failed to load system fonts:', e);
    }
    await grabFrame(null);
  });

  // Sync card title & saved crop if episode changes
  let lastEpId = episodeId;
  $: if (episodeId !== lastEpId) {
    lastEpId = episodeId;
    cardTitle = episodeTitle || '';
    crop = savedCrop ? { ...savedCrop } : { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    captionsMap = {};
    expandedCaptions = {};
    expandedArc = {};
    grabFrame(null);
  }

  async function toggleDesigner() {
    showDesigner = !showDesigner;
    if (showDesigner) {
      await tick();
      drawCroppedVideoPreview();
    }
  }

  async function loadBrandingDefaults() {
    try {
      const cfg = await getAppSettings();
      if (!cfg) return;
      if (cfg.project_name) orgName = cfg.project_name;
      if (cfg.series_hashtag) seriesHashtag = cfg.series_hashtag;
      if (cfg.short_bg_color) bgColor = cfg.short_bg_color;
      if (cfg.short_subtitle_style) subtitleStyle = cfg.short_subtitle_style;
      if (cfg.short_logo_scale_pct) logoScalePct = Number(cfg.short_logo_scale_pct);
      if (cfg.short_caption_font_size) captionFontSize = Number(cfg.short_caption_font_size);
      if (cfg.loudnorm !== undefined) loudnorm = Boolean(cfg.loudnorm);
      if (cfg.punch_in_zoom !== undefined) punchInZoom = Boolean(cfg.punch_in_zoom);
      if (cfg.org_logo_path) {
        logoPath = cfg.org_logo_path;
        await refreshLogoPreview(logoPath);
      }
      if (cfg.short_bg_image_path) {
        bgImagePath = cfg.short_bg_image_path;
        await refreshBgPreview(bgImagePath);
      }
    } catch (e) {
      console.warn('Failed to load branding defaults:', e);
    }
  }

  async function refreshLogoPreview(path) {
    if (!path || !path.trim()) {
      logoDataUrl = '';
      return;
    }
    try {
      logoDataUrl = await readImageDataUrl(path);
    } catch {
      logoDataUrl = '';
    }
  }

  async function refreshBgPreview(path) {
    if (!path || !path.trim()) {
      bgImageDataUrl = '';
      return;
    }
    try {
      bgImageDataUrl = await readImageDataUrl(path);
    } catch {
      bgImageDataUrl = '';
    }
  }

  async function handleBrowseLogo() {
    try {
      const p = await pickFile('Select Organization Logo (PNG or SVG)', ['png', 'svg', 'jpg', 'jpeg', 'webp']);
      if (p) {
        logoPath = p;
        await refreshLogoPreview(p);
      }
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function handleBrowseBgImage() {
    try {
      const p = await pickFile('Select Custom 9:16 Background Image', ['png', 'jpg', 'jpeg', 'webp', 'svg']);
      if (p) {
        bgImagePath = p;
        await refreshBgPreview(p);
      }
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function grabFrame(ts = null) {
    isLoadingFrame = true;
    try {
      frameDataUrl = await extractPreviewFrame(episodeId, ts);
      const img = new Image();
      img.onload = () => {
        loadedFrameImg = img;
        drawCroppedVideoPreview();
      };
      img.src = frameDataUrl;
    } catch (err) {
      console.warn('Preview frame extraction failed:', err);
    } finally {
      isLoadingFrame = false;
    }
  }

  $: if (previewCanvasEl && loadedFrameImg && crop) {
    drawCroppedVideoPreview();
  }

  function drawCroppedVideoPreview() {
    if (!previewCanvasEl || !loadedFrameImg) return;
    const cw = previewCanvasEl.width;
    const ch = previewCanvasEl.height;
    const ctx = previewCanvasEl.getContext('2d');
    if (!ctx) return;

    const iw = loadedFrameImg.naturalWidth || 960;
    const ih = loadedFrameImg.naturalHeight || 540;
    const sx = Math.max(0, crop.x * iw);
    const sy = Math.max(0, crop.y * ih);
    const sw = Math.max(10, crop.w * iw);
    const sh = Math.max(10, crop.h * ih);

    // Match FFmpeg's `scale=924:560:force_original_aspect_ratio=increase,crop=924:560` (object-fit: cover)
    const srcAspect = sw / sh;
    const dstAspect = cw / ch;
    let drawSx = sx, drawSy = sy, drawSw = sw, drawSh = sh;
    if (srcAspect > dstAspect) {
      drawSw = sh * dstAspect;
      drawSx = sx + (sw - drawSw) / 2;
    } else {
      drawSh = sw / dstAspect;
      drawSy = sy + (sh - drawSh) / 2;
    }

    ctx.clearRect(0, 0, cw, ch);
    ctx.drawImage(loadedFrameImg, drawSx, drawSy, drawSw, drawSh, 0, 0, cw, ch);
  }

  // Interactive Drag-to-Crop Handlers
  function getNormCoords(e) {
    const rect = cropContainerEl.getBoundingClientRect();
    const x = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const y = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
    return { x, y };
  }

  function handleCropPointerDown(e) {
    if (!cropContainerEl) return;
    e.preventDefault();
    isDraggingCrop = true;
    dragStart = getNormCoords(e);
    window.addEventListener('pointermove', handleCropPointerMove);
    window.addEventListener('pointerup', handleCropPointerUp);
  }

  function handleCropPointerMove(e) {
    if (!isDraggingCrop || !dragStart) return;
    const curr = getNormCoords(e);
    const x = Math.min(dragStart.x, curr.x);
    const y = Math.min(dragStart.y, curr.y);
    const w = Math.max(0.08, Math.abs(curr.x - dragStart.x));
    const h = Math.max(0.08, Math.abs(curr.y - dragStart.y));
    crop = {
      x: Number(x.toFixed(4)),
      y: Number(y.toFixed(4)),
      w: Number(Math.min(1 - x, w).toFixed(4)),
      h: Number(Math.min(1 - y, h).toFixed(4)),
    };
  }

  async function handleCropPointerUp() {
    isDraggingCrop = false;
    dragStart = null;
    window.removeEventListener('pointermove', handleCropPointerMove);
    window.removeEventListener('pointerup', handleCropPointerUp);
    await persistCrop(crop);
  }

  async function applyCropPreset(preset) {
    if (preset === 'full') crop = { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
    else if (preset === 'meet_right_pip') crop = { x: 0.77, y: 0.34, w: 0.22, h: 0.32 };
    else if (preset === 'meet_top_right') crop = { x: 0.75, y: 0.04, w: 0.24, h: 0.32 };
    else if (preset === 'center_4_3') crop = { x: 0.125, y: 0.0, w: 0.75, h: 1.0 };
    await persistCrop(crop);
  }

  async function persistCrop(nextCrop) {
    try {
      const saved = await saveShortCrop(episodeId, nextCrop);
      onCropChange(saved);
    } catch (e) {
      console.warn('Failed to persist crop rect:', e);
    }
  }

  async function handleAutoDetect() {
    isDetecting = true;
    errorMsg = '';
    try {
      const detected = await generateShorts(episodeId, targetCount, {
        bigIdea: bigIdea.trim() || episodeSummary.trim() || null,
        actionFocus,
      });
      captionsMap = {};
      expandedCaptions = {};
      expandedArc = {};
      onShortsChange(detected);
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isDetecting = false;
    }
  }

  async function toggleCaptionsDrawer(clip) {
    const isOpen = Boolean(expandedCaptions[clip.id]);
    expandedCaptions = { ...expandedCaptions, [clip.id]: !isOpen };
    if (!isOpen && !captionsMap[clip.id]) {
      await loadClipCaptions(clip.id);
    }
  }

  async function loadClipCaptions(clipId) {
    loadingCaptions = { ...loadingCaptions, [clipId]: true };
    errorMsg = '';
    try {
      const lines = await getShortCaptions(episodeId, clipId, tightPacing);
      captionsMap = {
        ...captionsMap,
        [clipId]: (lines || []).map((c) => ({ ...c })),
      };
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      loadingCaptions = { ...loadingCaptions, [clipId]: false };
    }
  }

  async function handleSaveClipCaptions(clipId) {
    const lines = captionsMap[clipId] || [];
    savingCaptions = { ...savingCaptions, [clipId]: true };
    errorMsg = '';
    try {
      const updatedClip = await saveShortCaptions(episodeId, clipId, lines);
      const nextShorts = shorts.map((s) => (s.id === clipId ? updatedClip : s));
      onShortsChange(nextShorts);
      savedNotice = { ...savedNotice, [clipId]: '✓ Saved' };
      setTimeout(() => {
        if (savedNotice[clipId] === '✓ Saved') {
          savedNotice = { ...savedNotice, [clipId]: '' };
        }
      }, 2000);
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      savingCaptions = { ...savingCaptions, [clipId]: false };
    }
  }

  async function handleResetClipCaptions(clipId) {
    savingCaptions = { ...savingCaptions, [clipId]: true };
    errorMsg = '';
    try {
      const updatedClip = await saveShortCaptions(episodeId, clipId, null);
      const nextShorts = shorts.map((s) => (s.id === clipId ? updatedClip : s));
      onShortsChange(nextShorts);
      await loadClipCaptions(clipId);
      savedNotice = { ...savedNotice, [clipId]: '↺ Reset to Auto' };
      setTimeout(() => {
        if (savedNotice[clipId] === '↺ Reset to Auto') {
          savedNotice = { ...savedNotice, [clipId]: '' };
        }
      }, 2000);
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      savingCaptions = { ...savingCaptions, [clipId]: false };
    }
  }

  function handleRemoveCaptionLine(clipId, idx) {
    const curr = captionsMap[clipId] || [];
    captionsMap = {
      ...captionsMap,
      [clipId]: curr.filter((_, i) => i !== idx),
    };
  }

  async function handleCopyPostCaption(clip) {
    const parts = [];
    if (clip.hook) parts.push(`“${clip.hook}”`);
    if (clip.action_point) parts.push(`\n👉 ${clip.action_point}`);
    if (seriesHashtag.trim()) parts.push(`\n${seriesHashtag.trim()} #GodFirstGeneration`);
    try {
      await navigator.clipboard.writeText(parts.join('\n').trim());
      copiedClipId = clip.id;
      setTimeout(() => {
        if (copiedClipId === clip.id) copiedClipId = null;
      }, 1800);
    } catch (err) {
      errorMsg = 'Clipboard copy failed: ' + (err.message || err);
    }
  }

  async function handlePreviewSegment(seg) {
    try {
      if (seg.source_start_sec !== null && seg.source_start_sec !== undefined) {
        onPreviewShort(Number(seg.source_start_sec));
        return;
      }
      const srcTime = await mapEditedToSource(episodeId, seg.start_sec);
      onPreviewShort(srcTime);
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  function formatMmSs(sec) {
    const s = Math.max(0, Number(sec) || 0);
    const mins = Math.floor(s / 60);
    const rem = Math.floor(s % 60);
    return `${String(mins).padStart(2, '0')}:${String(rem).padStart(2, '0')}`;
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
      if (clip.source_start_sec !== null && clip.source_start_sec !== undefined) {
        onPreviewShort(Number(clip.source_start_sec));
        return;
      }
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
      title: `Export ${selectedCount} Branded Shorts (Ep #${episodeId})`,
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
            subtitleStyle,
            loudnorm,
            tightPacing,
            punchInZoom,
            crop,
            seriesHashtag,
            cardTitle: cardTitle || episodeTitle,
            orgName,
            logoPath,
            bgImagePath,
            bgColor,
            logoScalePct,
            captionFontSize,
            tagStyle: {
              font_family: tagStyle.font_family || 'DejaVu Sans',
              font_size: Number(tagStyle.font_size) || 64,
              font_style: tagStyle.font_style || 'bold_italic',
            },
            titleStyle: {
              font_family: titleStyle.font_family || 'DejaVu Sans',
              font_size: Number(titleStyle.font_size) || 50,
              font_style: titleStyle.font_style || 'bold_italic',
            },
            captionStyle: {
              font_family: captionFontFamily || 'DejaVu Sans',
              font_size: Number(captionFontSize) || 50,
              font_style: captionFontStyle || 'bold',
            },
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

  $: sampleWords = sampleCaption.split(/\s+/).slice(0, 14);
</script>

<section class="shorts-studio">
  <!-- Minimalist Top Action Bar -->
  <div class="shorts-toolbar">
    <div class="toolbar-left">
      <div class="title-col">
        <h2>Short-Form Studio <span class="badge-count">{shorts.length}</span></h2>
        <p class="sub-hint">
          GFG Youth/Young-Adult Strategy • Post-cut timeline ({formatDuration(finalDurationSec)}) • ≤90s single or stitched clips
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
          <span class="spinner"></span> Analyzing...
        {:else}
          ✨ Auto-Detect Shorts (GFG AI)
        {/if}
      </button>

      <button class="btn-ghost" on:click={() => (showAddForm = !showAddForm)}>
        {showAddForm ? '✕ Close' : '+ Custom'}
      </button>
    </div>
  </div>

  {#if errorMsg}
    <div class="error-banner">⚠️ {errorMsg}</div>
  {/if}

  <!-- Collapsible Config 1: GFG Editorial Focus (Big Idea & Action Focus) -->
  <div class="cfg-accordion" class:is-open={showEditorialFocus}>
    <button
      type="button"
      class="cfg-acc-bar"
      on:click={() => (showEditorialFocus = !showEditorialFocus)}
      aria-expanded={showEditorialFocus}
    >
      <span class="cfg-acc-left">
        <span class="cfg-chev">{showEditorialFocus ? '▾' : '▸'}</span>
        <span class="cfg-title">🎯 GFG Editorial Focus (Big Idea &amp; Action Focus)</span>
        <span class="cfg-summary font-mono">
          {bigIdea.trim() ? 'Custom Big Idea' : 'Auto from Episode'} • {actionFocus}
        </span>
      </span>
      <span class="cfg-toggle-hint">{showEditorialFocus ? 'Hide' : 'Configure'}</span>
    </button>

    {#if showEditorialFocus}
      <div class="cfg-acc-body focus-grid">
        <label class="field">
          <span>Episode Big Idea / Core Message (Optional)</span>
          <input
            type="text"
            placeholder={episodeSummary ? episodeSummary.slice(0, 120) : 'e.g., Friendship is the safest classroom for discernment before romantic commitment'}
            bind:value={bigIdea}
          />
        </label>
        <label class="field">
          <span>Audience Action Focus</span>
          <select bind:value={actionFocus}>
            <option value="Balanced (Spiritual & Practical)">Balanced (Spiritual &amp; Practical)</option>
            <option value="Internal Spiritual / Mental Shift">Internal Spiritual / Mental Shift</option>
            <option value="Tangible Social / Behavioral Action">Tangible Social / Behavioral Action</option>
          </select>
        </label>
        <p class="focus-note">
          Uses GFG's faith-based youth &amp; young-adult framework: Hook (2–5s verbatim) → Secular-vs-Biblical Contrast Arc → 1 Low-Barrier Action Point (max 90s; allows 2–3 stitched segments).
        </p>
      </div>
    {/if}
  </div>

  <!-- Collapsible Config 2: Branded Card Designer, Convener Cropper & Typography -->
  <div class="cfg-accordion" class:is-open={showDesigner}>
    <button
      type="button"
      class="cfg-acc-bar"
      on:click={toggleDesigner}
      aria-expanded={showDesigner}
    >
      <span class="cfg-acc-left">
        <span class="cfg-chev">{showDesigner ? '▾' : '▸'}</span>
        <span class="cfg-title">🎨 Card Designer, Convener Crop &amp; Typography</span>
        <span class="cfg-summary font-mono">
          Crop {Math.round(crop.w * 100)}%×{Math.round(crop.h * 100)}% • Logo {logoScalePct}% • {captionFontFamily} {captionFontSize}px
        </span>
      </span>
      <span class="cfg-toggle-hint">{showDesigner ? 'Hide' : 'Customize'}</span>
    </button>

    {#if showDesigner}
    <div class="designer-panel">
      <!-- LEFT: Convener Webcam Cropper & Branding Controls -->
      <div class="designer-controls">
        <div class="designer-section-head">
          <div>
            <h3>1. Convener Frame Cropper</h3>
            <p class="mini-hint">Drag a box over the Convener's webcam feed once — automatically reused for every Short in this episode.</p>
          </div>
          <button class="btn-mini" on:click={() => grabFrame(currentTime > 0 ? currentTime : null)} disabled={isLoadingFrame}>
            {isLoadingFrame ? 'Grabbing...' : '📷 Grab Playhead Frame'}
          </button>
        </div>

        <!-- Interactive Drag-to-Crop Canvas -->
        <div class="crop-presets">
          <span class="preset-label">Presets:</span>
          <button class="chip" on:click={() => applyCropPreset('full')}>Full Frame</button>
          <button class="chip" on:click={() => applyCropPreset('center_4_3')}>Center 4:3</button>
          <button class="chip" on:click={() => applyCropPreset('meet_right_pip')}>Meet Right PiP</button>
          <button class="chip" on:click={() => applyCropPreset('meet_top_right')}>Meet Top-Right</button>
          <span class="crop-coords font-mono">
            {Math.round(crop.w * 100)}%×{Math.round(crop.h * 100)}% @ ({Math.round(crop.x * 100)}%, {Math.round(crop.y * 100)}%)
          </span>
        </div>

        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="crop-stage"
          bind:this={cropContainerEl}
          on:pointerdown={handleCropPointerDown}
          title="Click and drag to select the Convener's webcam region"
        >
          {#if frameDataUrl}
            <img src={frameDataUrl} alt="Episode frame for cropping" draggable="false" class="crop-img" />
            <div
              class="crop-box"
              style="left: {crop.x * 100}%; top: {crop.y * 100}%; width: {crop.w * 100}%; height: {crop.h * 100}%;"
            >
              <span class="crop-badge">Convener Frame</span>
            </div>
          {:else}
            <div class="crop-placeholder">
              {isLoadingFrame ? 'Extracting video frame...' : 'Click "Grab Playhead Frame" to preview & crop'}
            </div>
          {/if}
        </div>

        <!-- Brand & Card Text Controls -->
        <div class="brand-grid">
          <label class="field">
            <span>Series Hashtag (Top)</span>
            <input type="text" placeholder="#MRG1010" bind:value={seriesHashtag} />
          </label>
          <label class="field">
            <span>Episode Title (Bottom)</span>
            <input type="text" placeholder="LEARNING WITHOUT COMMITMENT" bind:value={cardTitle} />
          </label>
          <label class="field">
            <span>Organization Name / Fallback Logo</span>
            <input type="text" placeholder="God-First Generation" bind:value={orgName} />
          </label>
          <label class="field">
            <span>Brand Color</span>
            <div class="color-row">
              <input type="color" bind:value={bgColor} class="color-swatch" />
              <input type="text" bind:value={bgColor} class="font-mono color-hex" />
            </div>
          </label>
          <div class="field">
            <span>Organization Logo (PNG / SVG)</span>
            <div class="browse-row">
              <button type="button" class="btn-mini" on:click={handleBrowseLogo}>🖼️ Choose Logo</button>
              {#if logoPath}
                <button type="button" class="btn-clear-sm" on:click={() => { logoPath = ''; logoDataUrl = ''; }}>Clear</button>
              {/if}
              <span class="path-trunc font-mono">{logoPath ? logoPath.split('/').pop().split('\\').pop() : 'Built-in wordmark'}</span>
            </div>
          </div>
          <div class="field">
            <span>Background Image (Optional)</span>
            <div class="browse-row">
              <button type="button" class="btn-mini" on:click={handleBrowseBgImage}>🖼️ Choose BG</button>
              {#if bgImagePath}
                <button type="button" class="btn-clear-sm" on:click={() => { bgImagePath = ''; bgImageDataUrl = ''; }}>Clear</button>
              {/if}
              <span class="path-trunc font-mono">{bgImagePath ? bgImagePath.split('/').pop().split('\\').pop() : 'Built-in green waves'}</span>
            </div>
          </div>

          <label class="field">
            <div class="slider-label-row">
              <span>Logo Size</span>
              <span class="font-mono slider-val">{logoScalePct}%</span>
            </div>
            <input type="range" min="60" max="150" step="2" bind:value={logoScalePct} class="scale-slider" />
          </label>

          <label class="field">
            <div class="slider-label-row">
              <span>Caption Size</span>
              <span class="font-mono slider-val">{captionFontSize}px</span>
              {#if logoScalePct !== 100 || captionFontSize !== 50 || tagStyle.font_size !== 64 || titleStyle.font_size !== 50 || captionFontFamily !== 'DejaVu Sans' || captionFontStyle !== 'bold'}
                <button
                  type="button"
                  class="btn-clear-sm"
                  on:click={() => {
                    logoScalePct = 100;
                    captionFontSize = 50;
                    captionFontFamily = 'DejaVu Sans';
                    captionFontStyle = 'bold';
                    tagStyle = { font_family: 'DejaVu Sans', font_size: 64, font_style: 'bold_italic' };
                    titleStyle = { font_family: 'DejaVu Sans', font_size: 50, font_style: 'bold_italic' };
                  }}
                  title="Reset Logo Size & all Short Card typography to exact sample defaults"
                >
                  Reset
                </button>
              {/if}
            </div>
            <input type="range" min="36" max="64" step="1" bind:value={captionFontSize} class="scale-slider" />
          </label>
        </div>

        <!-- Adjustable Typography for Short Card (Tag, Title, White-Box Captions) -->
        <div class="short-typo-box">
          <div class="short-typo-row">
            <span class="st-label">Tag Font</span>
            <select class="st-font" bind:value={tagStyle.font_family}>
              {#each availableFonts as f}<option value={f}>{f}</option>{/each}
            </select>
            <select class="st-style" bind:value={tagStyle.font_style}>
              <option value="normal">Regular</option>
              <option value="bold">Bold</option>
              <option value="italic">Italic</option>
              <option value="bold_italic">Bold Italic</option>
            </select>
            <input type="number" min="28" max="92" step="1" class="st-size" bind:value={tagStyle.font_size} title="Episode Tag font size (px)" />
            <span class="st-unit">px</span>
          </div>

          <div class="short-typo-row">
            <span class="st-label">Caption Font</span>
            <select class="st-font" bind:value={captionFontFamily}>
              {#each availableFonts as f}<option value={f}>{f}</option>{/each}
            </select>
            <select class="st-style" bind:value={captionFontStyle}>
              <option value="normal">Regular</option>
              <option value="bold">Bold</option>
              <option value="italic">Italic</option>
              <option value="bold_italic">Bold Italic</option>
            </select>
            <input type="number" min="32" max="72" step="1" class="st-size" bind:value={captionFontSize} title="Caption font size (px)" />
            <span class="st-unit">px</span>
          </div>

          <div class="short-typo-row">
            <span class="st-label">Title Font</span>
            <select class="st-font" bind:value={titleStyle.font_family}>
              {#each availableFonts as f}<option value={f}>{f}</option>{/each}
            </select>
            <select class="st-style" bind:value={titleStyle.font_style}>
              <option value="normal">Regular</option>
              <option value="bold">Bold</option>
              <option value="italic">Italic</option>
              <option value="bold_italic">Bold Italic</option>
            </select>
            <input type="number" min="24" max="76" step="1" class="st-size" bind:value={titleStyle.font_size} title="Bottom Episode Title font size (px)" />
            <span class="st-unit">px</span>
          </div>
        </div>
      </div>

      <!-- RIGHT: Live 9:16 Branded Card Preview (Exact 1:4 scale of 1080x1920) -->
      <div class="designer-preview-col">
        <div class="preview-header-row">
          <h3>2. Live 9:16 Card Preview</h3>
          <span class="mini-tag font-mono">1080×1920</span>
        </div>

        <div
          class="card-preview-916"
          style="background-color: {bgColor}; {bgImageDataUrl ? `background-image: url('${bgImageDataUrl}'); background-size: cover; background-position: center;` : ''}"
        >
          {#if !bgImageDataUrl}
            <!-- Built-in organic green wave overlay -->
            <svg class="preview-waves" viewBox="0 0 1080 1920" preserveAspectRatio="none">
              <g fill="none" stroke="rgba(0,0,0,0.22)" stroke-width="76" stroke-linecap="round">
                <path d="M -80 90 C 120 -40, 260 220, 460 110 S 780 -30, 1140 160"/>
                <path d="M -100 320 C 160 190, 310 430, 560 310 S 880 180, 1160 360"/>
                <path d="M -100 1560 C 140 1440, 300 1720, 560 1590 S 880 1460, 1160 1650"/>
                <path d="M -80 1810 C 160 1690, 360 1940, 640 1800 S 920 1680, 1160 1860"/>
              </g>
            </svg>
          {/if}

          <!-- Top Org Logo (Base 135x28 centered at y=61.75px = 247/4, scaled cleanly by logoScalePct) -->
          <div
            class="pv-logo-zone"
            style="transform: translate(-50%, -50%) scale({logoScalePct / 100});"
          >
            {#if logoDataUrl}
              <img src={logoDataUrl} alt="Org Logo" class="pv-logo-img" />
            {:else}
              <div class="pv-logo-fallback">
                <span class="pv-emblem">🌳</span>
                <span class="pv-org-text">{orgName}</span>
              </div>
            {/if}
          </div>

          <!-- Top Episode Tag -->
          <div
            class="pv-ep-tag"
            style="font-family: '{tagStyle.font_family}', sans-serif; font-size: {((displayTag.length > 26 ? tagStyle.font_size * 0.85 : tagStyle.font_size) / 4).toFixed(1)}px; {cssWeightStyle(tagStyle.font_style)}"
          >{displayTag}</div>

          <!-- Center Seamless White Card -->
          <div class="pv-white-card">
            <div class="pv-video-slot">
              <canvas bind:this={previewCanvasEl} width="231" height="130" class="pv-video-canvas"></canvas>
            </div>
            <div class="pv-subtitle-slot">
              {#if burnCaptions}
                <p
                  class="pv-sub-text"
                  style="font-family: '{captionFontFamily}', sans-serif; font-size: {(captionFontSize / 4).toFixed(1)}px; {cssWeightStyle(captionFontStyle)}"
                >
                  {#if subtitleStyle === 'highlight'}
                    {#each sampleWords as w, wi}
                      <span style={wi === 3 ? `color: ${bgColor};` : ''}>{w} </span>
                    {/each}
                  {:else}
                    {sampleCaption}
                  {/if}
                </p>
              {:else}
                <span class="pv-sub-off">(Captions Off)</span>
              {/if}
            </div>
          </div>

          <!-- Bottom Episode Title -->
          <div
            class="pv-ep-title"
            style="font-family: '{titleStyle.font_family}', sans-serif; font-size: {((displayCardTitle.length > 26 ? titleStyle.font_size * 0.9 : titleStyle.font_size) / 4).toFixed(1)}px; {cssWeightStyle(titleStyle.font_style)}"
          >{displayCardTitle}</div>
        </div>
      </div>
    </div>
    {/if}
  </div>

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

  <!-- Minimalist Export Bar with Collapsible Render Options -->
  {#if shorts.length > 0}
    <div class="export-bar-wrap">
      <div class="export-bar">
        <div class="export-bar-left">
          <select bind:value={layout} disabled={isRendering} title="Short Video Layout">
            <option value="branded_card">Branded Card (GFG 9:16)</option>
            <option value="vertical_blur">9:16 Blurred Fit</option>
            <option value="vertical_crop">9:16 Portrait Crop</option>
            <option value="square">1:1 Square</option>
            <option value="landscape">16:9 Landscape</option>
          </select>

          <button
            type="button"
            class="btn-mini"
            on:click={() => (showExportOpts = !showExportOpts)}
            aria-expanded={showExportOpts}
          >
            {showExportOpts ? '▾ Hide Render Options' : '▸ Render Options'}
          </button>

          {#if !showExportOpts}
            <span class="export-summary font-mono">
              {burnCaptions ? (subtitleStyle === 'highlight' ? 'Highlight Subs' : 'Static Subs') : 'No Subs'}
              {tightPacing ? ' • Tight Pacing' : ''}
              {punchInZoom ? ' • 108% Punch-In' : ''}
              {loudnorm ? ' • -14 LUFS' : ''}
            </span>
          {/if}
        </div>

        <button class="btn-export-shorts" on:click={handleBatchRender} disabled={isRendering || selectedCount === 0}>
          {#if isRendering}
            <span class="spinner"></span> Exporting...
          {:else}
            🚀 Export Selected ({selectedCount})
          {/if}
        </button>
      </div>

      {#if showExportOpts}
        <div class="export-options-drawer">
          <label class="opt-group">
            <span>Subtitle Style</span>
            <select bind:value={subtitleStyle} disabled={isRendering || !burnCaptions}>
              <option value="static">Clean Static Black Lines</option>
              <option value="highlight">Active-Word Highlight (Brand Green)</option>
            </select>
          </label>

          <label class="check-pill">
            <input type="checkbox" bind:checked={burnCaptions} disabled={isRendering} />
            <span>Burn-In Captions</span>
          </label>

          <label class="check-pill" title="Inherits all approved main-video cuts + tight 0.08s padding and strips pauses >= 0.6s inside Shorts">
            <input type="checkbox" bind:checked={tightPacing} disabled={isRendering} />
            <span>⚡ Tight Pacing (≥0.6s)</span>
          </label>

          <label class="check-pill" title="Alternates subtle 100% ↔ 108% zoom across internal jump-cuts so silence/semantic cuts look seamless">
            <input type="checkbox" bind:checked={punchInZoom} disabled={isRendering} />
            <span>🔍 Punch-In (108%)</span>
          </label>

          <label class="check-pill">
            <input type="checkbox" bind:checked={loudnorm} disabled={isRendering} />
            <span>-14 LUFS</span>
          </label>
        </div>
      {/if}
    </div>
  {/if}

  {#if lastExportResult}
    <div class="export-success-box font-mono">
      <div class="success-head">✓ Exported {lastExportResult.rendered?.length || 0} Short clips to <strong>{lastExportResult.output_dir}</strong></div>
      <div class="exported-list">
        {#each lastExportResult.rendered || [] as item}
          <div class="exported-row">🎬 {item.title} ({item.duration_sec.toFixed(1)}s{item.cuts_removed ? ` • ${item.cuts_removed} cuts cleaned` : ''}) → {item.output_path}</div>
        {/each}
      </div>
    </div>
  {/if}

  <!-- Shorts Cards Grid -->
  {#if shorts.length === 0}
    <div class="empty-shorts">
      <div class="empty-icon">📱</div>
      <h3>No Short-Form Clips Yet</h3>
      <p>Click <strong>✨ Auto-Detect Shorts (GFG AI)</strong> to pull the best ≤90s clips (Hook → Contrast Arc → Action Point) from your cleaned episode.</p>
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
            <span class="score-pill font-mono">{clip.score}/100</span>
            <span class="dur-pill font-mono">{formatDuration(clip.duration_sec || (clip.end_sec - clip.start_sec))}</span>
            {#if clip.segments && clip.segments.length > 1}
              <span class="stitch-pill font-mono" title="Multi-segment stitched Short">🧵 {clip.segments.length}-Part</span>
            {/if}
            {#if clip.custom_captions && clip.custom_captions.length > 0}
              <span class="proofread-pill font-mono" title="Subtitles proofread & customized">✓ Proofread</span>
            {/if}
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

          <!-- Multi-segment stitch timeline pills (if stitched) -->
          {#if clip.segments && clip.segments.length > 1}
            <div class="segments-strip">
              {#each clip.segments as seg, si}
                <button
                  type="button"
                  class="seg-chip font-mono"
                  on:click={() => handlePreviewSegment(seg)}
                  title="Jump to segment {si + 1} in video player"
                >
                  ▶ P{si + 1}: {formatMmSs(seg.start_sec)}–{formatMmSs(seg.end_sec)}
                </button>
              {/each}
            </div>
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
            <button class="btn-preview" on:click={() => handlePreview(clip)} title="Expand top player and preview this Short">
              ▶ Preview
            </button>
          </div>

          <!-- Per-Card Collapsible Drawers: Arc & Action + Proofread Captions -->
          <div class="card-drawers-bar">
            {#if clip.narrative_arc || clip.action_point || clip.editing_tips}
              <button
                type="button"
                class="drawer-btn"
                class:active={Boolean(expandedArc[clip.id])}
                on:click={() => (expandedArc = { ...expandedArc, [clip.id]: !expandedArc[clip.id] })}
              >
                {expandedArc[clip.id] ? '▾' : '▸'} 💡 Arc &amp; Action
              </button>
            {/if}

            <button
              type="button"
              class="drawer-btn"
              class:active={Boolean(expandedCaptions[clip.id])}
              on:click={() => toggleCaptionsDrawer(clip)}
            >
              {expandedCaptions[clip.id] ? '▾' : '▸'} 📝 Proofread Captions
              {#if captionsMap[clip.id]}
                <span class="mini-cnt font-mono">({captionsMap[clip.id].length})</span>
              {/if}
            </button>
          </div>

          {#if expandedArc[clip.id]}
            <div class="arc-drawer">
              {#if clip.narrative_arc}
                <div class="arc-item">
                  <span class="arc-label">Narrative Arc</span>
                  <p>{clip.narrative_arc}</p>
                </div>
              {/if}
              {#if clip.action_point}
                <div class="arc-item">
                  <span class="arc-label">Audience Action Point</span>
                  <p class="action-highlight">{clip.action_point}</p>
                </div>
              {/if}
              {#if clip.editing_tips}
                <div class="arc-item">
                  <span class="arc-label">Editing Notes</span>
                  <p>{clip.editing_tips}</p>
                </div>
              {/if}
              <button type="button" class="btn-mini" on:click={() => handleCopyPostCaption(clip)}>
                {copiedClipId === clip.id ? '✓ Copied Post Caption' : '📋 Copy Hook + Action Caption'}
              </button>
            </div>
          {/if}

          {#if expandedCaptions[clip.id]}
            <div class="captions-drawer">
              {#if loadingCaptions[clip.id]}
                <div class="cap-loading">Loading exact burned-in caption lines...</div>
              {:else if !captionsMap[clip.id] || captionsMap[clip.id].length === 0}
                <div class="cap-loading">No transcript cues found in this clip window.</div>
              {:else}
                <div class="cap-header-row">
                  <span class="cap-hint">Edit any misheard words below — burned captions &amp; .srt will use your exact text.</span>
                  {#if savedNotice[clip.id]}
                    <span class="cap-saved-tag">{savedNotice[clip.id]}</span>
                  {/if}
                </div>
                <div class="cap-lines-list">
                  {#each captionsMap[clip.id] as cue, idx}
                    <div class="cap-line-row">
                      <span class="cap-ts font-mono">{formatMmSs(cue.start_sec)}</span>
                      <input
                        type="text"
                        class="cap-input"
                        bind:value={cue.text}
                        aria-label="Caption line {idx + 1}"
                      />
                      <button
                        type="button"
                        class="cap-rm-btn"
                        on:click={() => handleRemoveCaptionLine(clip.id, idx)}
                        title="Remove caption line"
                      >✕</button>
                    </div>
                  {/each}
                </div>
                <div class="cap-actions">
                  <button
                    type="button"
                    class="btn-cap-save"
                    on:click={() => handleSaveClipCaptions(clip.id)}
                    disabled={savingCaptions[clip.id]}
                  >
                    {savingCaptions[clip.id] ? 'Saving...' : '💾 Save Captions'}
                  </button>
                  <button
                    type="button"
                    class="btn-mini"
                    on:click={() => handleResetClipCaptions(clip.id)}
                    disabled={savingCaptions[clip.id]}
                    title="Discard edits and regenerate from episode transcript"
                  >
                    ↺ Reset to Auto
                  </button>
                </div>
              {/if}
            </div>
          {/if}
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

  /* Collapsible Config Accordions */
  .cfg-accordion {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .cfg-acc-bar {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    padding: 0.6rem 1rem;
    background: transparent;
    border: none;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
  }

  .cfg-acc-bar:hover {
    background: rgba(255, 255, 255, 0.03);
  }

  .cfg-acc-left {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.55rem;
  }

  .cfg-chev {
    font-size: 0.85rem;
    color: var(--text-muted);
    width: 12px;
    display: inline-block;
  }

  .cfg-title {
    font-size: 0.82rem;
    font-weight: 700;
  }

  .cfg-summary {
    font-size: 0.7rem;
    color: var(--text-muted);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.07);
    padding: 0.1rem 0.48rem;
    border-radius: 999px;
  }

  .cfg-toggle-hint {
    font-size: 0.72rem;
    color: var(--text-muted);
  }

  .cfg-acc-body {
    padding: 0.85rem 1rem 1rem;
    border-top: 1px solid var(--border-subtle);
  }

  .focus-grid {
    display: grid;
    grid-template-columns: 1.5fr 1fr;
    gap: 0.75rem;
  }

  @media (max-width: 780px) {
    .focus-grid {
      grid-template-columns: 1fr;
    }
  }

  .focus-note {
    grid-column: 1 / -1;
    margin: 0;
    font-size: 0.73rem;
    color: var(--text-muted);
    line-height: 1.4;
  }

  /* Branded Card Designer */
  .designer-panel {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 290px;
    gap: 1.25rem;
    padding: 1rem 1.15rem;
    border-top: 1px solid var(--border-subtle);
  }

  @media (max-width: 960px) {
    .designer-panel {
      grid-template-columns: 1fr;
    }
  }

  .designer-controls {
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
  }

  .designer-section-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 0.75rem;
  }

  .designer-section-head h3,
  .preview-header-row h3 {
    margin: 0;
    font-size: 0.9rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .mini-hint {
    margin: 0.2rem 0 0 0;
    font-size: 0.74rem;
    color: var(--text-secondary);
  }

  .crop-presets {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .preset-label {
    font-size: 0.72rem;
    color: var(--text-muted);
  }

  .chip {
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    padding: 0.22rem 0.55rem;
    border-radius: var(--radius-sm);
    font-size: 0.72rem;
    cursor: pointer;
  }

  .chip:hover {
    background: rgba(99, 102, 241, 0.18);
    border-color: var(--accent-primary);
    color: var(--text-primary);
  }

  .crop-coords {
    margin-left: auto;
    font-size: 0.7rem;
    color: var(--accent-cyan);
  }

  .crop-stage {
    position: relative;
    width: 100%;
    aspect-ratio: 16 / 9;
    background: #0a0e17;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    overflow: hidden;
    cursor: crosshair;
    user-select: none;
  }

  .crop-img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    pointer-events: none;
  }

  .crop-box {
    position: absolute;
    border: 2px solid #22c55e;
    background: rgba(34, 197, 94, 0.15);
    box-shadow: 0 0 0 9999px rgba(0, 0, 0, 0.45);
    pointer-events: none;
  }

  .crop-badge {
    position: absolute;
    top: -1px;
    left: -1px;
    background: #16a34a;
    color: #fff;
    font-size: 0.62rem;
    font-weight: 700;
    padding: 0.1rem 0.35rem;
  }

  .crop-placeholder {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    font-size: 0.82rem;
  }

  .brand-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.7rem;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .color-row,
  .browse-row {
    display: flex;
    align-items: center;
    gap: 0.45rem;
  }

  .color-swatch {
    width: 34px;
    height: 32px;
    padding: 1px;
    background: transparent;
    border: 1px solid var(--border-subtle);
    border-radius: 4px;
    cursor: pointer;
  }

  .color-hex {
    flex: 1;
    min-width: 0;
  }

  .path-trunc {
    font-size: 0.7rem;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .btn-mini {
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    border-radius: var(--radius-sm);
    padding: 0.32rem 0.6rem;
    font-size: 0.74rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }

  .btn-mini:hover {
    background: rgba(255, 255, 255, 0.14);
  }

  .btn-clear-sm {
    background: transparent;
    border: none;
    color: #fda4af;
    font-size: 0.7rem;
    cursor: pointer;
  }

  /* Live 9:16 Card Preview (270x480 = 1:4 scale of 1080x1920) */
  .designer-preview-col {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.55rem;
  }

  .preview-header-row {
    width: 270px;
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .mini-tag {
    font-size: 0.68rem;
    color: var(--text-muted);
  }

  .card-preview-916 {
    position: relative;
    width: 270px;
    height: 480px;
    border-radius: 12px;
    overflow: hidden;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    border: 1px solid rgba(255, 255, 255, 0.15);
    flex-shrink: 0;
  }

  .preview-waves {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .slider-label-row {
    display: flex;
    align-items: center;
    gap: 0.45rem;
  }

  .slider-val {
    color: var(--accent-cyan);
    font-size: 0.72rem;
    margin-left: auto;
  }

  .scale-slider {
    width: 100%;
    accent-color: #22c55e;
    cursor: pointer;
    height: 18px;
  }

  .short-typo-box {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    padding: 0.55rem 0.7rem;
    border-radius: var(--radius-sm);
    background: rgba(10, 14, 23, 0.55);
    border: 1px solid var(--border-subtle);
  }

  .short-typo-row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
  }

  .st-label {
    font-size: 0.7rem;
    font-weight: 600;
    color: var(--text-muted);
    min-width: 72px;
  }

  .st-font {
    flex: 1;
    min-width: 120px;
    padding: 0.28rem 0.45rem;
    font-size: 0.74rem;
  }

  .st-style {
    width: 102px;
    padding: 0.28rem 0.4rem;
    font-size: 0.74rem;
  }

  .st-size {
    width: 54px;
    padding: 0.28rem 0.4rem;
    font-size: 0.74rem;
  }

  .st-unit {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .pv-logo-zone {
    position: absolute;
    top: 61.75px;
    left: 50%;
    width: 135px;
    height: 28px;
    display: flex;
    align-items: center;
    justify-content: center;
    transform-origin: center center;
    z-index: 2;
  }

  .pv-logo-img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }

  .pv-logo-fallback {
    display: flex;
    align-items: center;
    gap: 5px;
    color: #fff;
    font-weight: 800;
    font-size: 0.62rem;
    line-height: 1.05;
  }

  .pv-emblem {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 0.72rem;
    flex-shrink: 0;
  }

  .pv-ep-tag {
    position: absolute;
    top: 109px;
    left: 10px;
    right: 10px;
    text-align: center;
    color: #d4efd4;
    font-size: 16px;
    font-weight: 700;
    font-style: italic;
    letter-spacing: 0.55px;
    line-height: 1.1;
    z-index: 2;
  }

  .pv-white-card {
    position: absolute;
    left: 14px;
    top: 138.5px;
    width: 242px;
    height: 231.25px;
    background: #f4f4f0;
    border-radius: 1px;
    display: flex;
    flex-direction: column;
    z-index: 2;
    overflow: hidden;
  }

  .pv-video-slot {
    margin: 5.5px 5.5px 0 5.5px;
    width: 231px;
    height: 130px;
    background: #14181f;
    overflow: hidden;
    flex-shrink: 0;
  }

  .pv-video-canvas {
    width: 100%;
    height: 100%;
    display: block;
  }

  .pv-subtitle-slot {
    flex: 1;
    padding: 6px 14px;
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
  }

  .pv-sub-text {
    margin: 0;
    color: #111111;
    font-size: 12.5px;
    font-weight: 800;
    line-height: 1.24;
  }

  .pv-sub-off {
    color: #94a3b8;
    font-size: 0.65rem;
  }

  .pv-ep-title {
    position: absolute;
    top: 391px;
    left: 10px;
    right: 10px;
    text-align: center;
    color: #d4efd4;
    font-size: 12.5px;
    font-weight: 700;
    font-style: italic;
    letter-spacing: 0.45px;
    line-height: 1.2;
    z-index: 2;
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

  .export-bar-wrap {
    background: rgba(16, 185, 129, 0.06);
    border: 1px solid rgba(16, 185, 129, 0.25);
    border-radius: var(--radius-md);
    overflow: hidden;
  }

  .export-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem;
    padding: 0.65rem 0.95rem;
  }

  .export-bar-left {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.55rem;
  }

  .export-summary {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .export-options-drawer {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.85rem;
    padding: 0.7rem 0.95rem;
    border-top: 1px solid rgba(16, 185, 129, 0.2);
    background: rgba(10, 14, 23, 0.35);
  }

  .opt-group {
    display: flex;
    align-items: center;
    gap: 0.45rem;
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
    padding: 2.2rem 1.5rem;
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

  .stitch-pill {
    font-size: 0.68rem;
    padding: 0.14rem 0.45rem;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.16);
    color: #fcd34d;
  }

  .proofread-pill {
    font-size: 0.68rem;
    padding: 0.14rem 0.45rem;
    border-radius: 999px;
    background: rgba(34, 197, 94, 0.18);
    color: #86efac;
  }

  .segments-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }

  .seg-chip {
    background: rgba(245, 158, 11, 0.1);
    border: 1px solid rgba(245, 158, 11, 0.3);
    color: #fde68a;
    border-radius: 4px;
    padding: 0.16rem 0.45rem;
    font-size: 0.68rem;
    cursor: pointer;
  }

  .seg-chip:hover {
    background: rgba(245, 158, 11, 0.22);
  }

  .card-drawers-bar {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    flex-wrap: wrap;
    margin-top: 0.25rem;
    padding-top: 0.45rem;
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }

  .drawer-btn {
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    padding: 0.26rem 0.58rem;
    font-size: 0.72rem;
    font-weight: 600;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
  }

  .drawer-btn:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.08);
  }

  .drawer-btn.active {
    background: rgba(99, 102, 241, 0.16);
    border-color: rgba(99, 102, 241, 0.45);
    color: #c7d2fe;
  }

  .mini-cnt {
    font-size: 0.66rem;
    opacity: 0.8;
  }

  .arc-drawer,
  .captions-drawer {
    background: rgba(10, 14, 23, 0.65);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 0.65rem 0.75rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .arc-item {
    display: flex;
    flex-direction: column;
    gap: 0.14rem;
  }

  .arc-label {
    font-size: 0.65rem;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .arc-item p {
    margin: 0;
    font-size: 0.74rem;
    color: var(--text-secondary);
    line-height: 1.42;
  }

  .action-highlight {
    color: #86efac !important;
    font-weight: 500;
  }

  .cap-loading {
    font-size: 0.74rem;
    color: var(--text-muted);
    padding: 0.35rem 0;
  }

  .cap-header-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .cap-hint {
    font-size: 0.69rem;
    color: var(--text-muted);
  }

  .cap-saved-tag {
    font-size: 0.69rem;
    font-weight: 700;
    color: #4ade80;
  }

  .cap-lines-list {
    display: flex;
    flex-direction: column;
    gap: 0.32rem;
    max-height: 230px;
    overflow-y: auto;
    padding-right: 0.15rem;
  }

  .cap-line-row {
    display: flex;
    align-items: center;
    gap: 0.35rem;
  }

  .cap-ts {
    font-size: 0.68rem;
    color: var(--accent-cyan);
    min-width: 38px;
    flex-shrink: 0;
  }

  .cap-input {
    flex: 1;
    min-width: 0;
    padding: 0.28rem 0.5rem !important;
    font-size: 0.75rem !important;
  }

  .cap-rm-btn {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    font-size: 0.72rem;
    padding: 0.15rem 0.3rem;
  }

  .cap-rm-btn:hover {
    color: #f87171;
  }

  .cap-actions {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    margin-top: 0.15rem;
  }

  .btn-cap-save {
    background: linear-gradient(135deg, #10b981, #059669);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.32rem 0.72rem;
    font-size: 0.74rem;
    font-weight: 700;
    cursor: pointer;
  }

  .btn-cap-save:disabled {
    opacity: 0.55;
    cursor: not-allowed;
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
