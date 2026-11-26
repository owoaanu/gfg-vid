<script>
  import { onMount } from 'svelte';
  import {
    saveFinishingConfig,
    detectCallouts,
    generateYoutubeKit,
    renderMasterEpisode,
    renderMasterPreview,
    extractPreviewFrame,
    mapEditedToSource,
    readImageDataUrl,
    listSystemFonts,
    getAppSettings,
    pickFile,
    listenTauriEvent,
  } from '../lib/api.js';
  import { runBackgroundTask } from '../lib/tasks.js';
  import { formatDuration } from '../lib/utils.js';
  import blankSpeakerLtUrl from '../assets/gfg_speaker_lower_third_blank.png';
  import blankCalloutUrl from '../assets/gfg_callout_banner_blank.png';

  export let episodeId = 1;
  export let episodeTitle = '';
  export let currentTime = 0;
  export let finalDurationSec = 0;
  export let savedFinishing = null;
  export let onFinishingChange = (updated) => {};
  export let onPreviewTime = (sourceSec) => {};

  const DEFAULT_FINISHING = {
    intro_video_path: null,
    thumbnail_image_path: null,
    thumbnail_hold_sec: 3.0,
    outro_image_path: null,
    outro_hold_sec: 6.0,
    bg_music_path: null,
    bg_music_volume_db: -16.0,
    show_speaker_lower_third: true,
    speaker_name: 'Joseph Mayaki',
    speaker_role: 'CONVENER',
    speaker_lt_start_sec: 4.0,
    speaker_lt_duration_sec: 7.0,
    custom_speaker_lt_png: null,
    speaker_name_style: { font_family: 'DejaVu Sans', font_size: 38, font_style: 'bold' },
    speaker_role_style: { font_family: 'DejaVu Sans', font_size: 19, font_style: 'bold' },
    callout_text_style: { font_family: 'DejaVu Sans', font_size: 35, font_style: 'bold' },
    callouts: [],
    youtube_title: '',
    youtube_description: '',
    youtube_tags: [],
  };

  let cfg = {
    ...DEFAULT_FINISHING,
    speaker_name_style: { ...DEFAULT_FINISHING.speaker_name_style },
    speaker_role_style: { ...DEFAULT_FINISHING.speaker_role_style },
    callout_text_style: { ...DEFAULT_FINISHING.callout_text_style },
  };
  let availableFonts = ['DejaVu Sans', 'Liberation Sans', 'Segoe UI', 'Arial', 'Georgia'];
  let globalDefaults = {
    default_intro_video_path: '',
    default_outro_image_path: '',
    default_bg_music_path: '',
    default_bg_music_volume_db: -16.0,
    default_speaker_lt_png_path: '',
    default_speaker_name: 'Joseph Mayaki',
    default_speaker_title: 'CONVENER',
    org_website_domain: 'godfirstgeneration.org',
    default_render_quality: 'youtube_1440p',
    loudnorm: true,
    punch_in_zoom: true,
  };

  // Master Export Options (keep punchInZoom OFF by default so full-screen webinar slides are never cropped!)
  let quality = 'youtube_1440p';
  let loudnorm = true;
  let punchInZoom = false;
  let burnSubtitles = false;

  // Live 16:9 Broadcast Preview Monitor state
  let previewMode = 'speaker_lt'; // 'thumbnail' | 'speaker_lt' | 'callout' | 'outro' | 'video'
  let episodeFrameUrl = '';
  let isLoadingFrame = false;
  let thumbPreviewUrl = '';
  let outroPreviewUrl = '';
  let customLtPreviewUrl = '';
  let activeCalloutCustomPngUrl = '';
  let previewVideoUrl = '';
  let previewVideoDur = 0;
  let isRenderingPreview = false;

  // UI state
  let isDetectingCallouts = false;
  let isGeneratingKit = false;
  let isRenderingMaster = false;
  let isSaving = false;
  let errorMsg = '';
  let copiedField = '';
  let lastMasterResult = null;
  let tagsInput = '';

  // Minimalist collapsible accordion state so all finishing stages are visible at a glance
  let openSections = {
    preview: true,
    assembly: false,
    lowerThird: false,
    callouts: false,
    master: true,
  };

  $: allOpen = Object.values(openSections).every(Boolean);

  function toggleSection(key) {
    openSections = { ...openSections, [key]: !openSections[key] };
  }

  function setAllSections(open) {
    openSections = {
      preview: open,
      assembly: open,
      lowerThird: open,
      callouts: open,
      master: open,
    };
  }

  $: activeCalloutCount = (cfg.callouts || []).filter((c) => c.enabled).length;

  // New callout quick form
  let newCalloutText = 'godfirstgeneration.org/community';
  let newCalloutTime = 30;
  let newCalloutDur = 6;
  let activePreviewCalloutText = 'godfirstgeneration.org/community';
  let activePreviewCalloutCustomPath = '';

  let lastEpId = episodeId;

  function hydrateFromProps() {
    cfg = {
      ...DEFAULT_FINISHING,
      ...(savedFinishing || {}),
      speaker_name_style: {
        ...DEFAULT_FINISHING.speaker_name_style,
        ...(savedFinishing?.speaker_name_style || {}),
      },
      speaker_role_style: {
        ...DEFAULT_FINISHING.speaker_role_style,
        ...(savedFinishing?.speaker_role_style || {}),
      },
      callout_text_style: {
        ...DEFAULT_FINISHING.callout_text_style,
        ...(savedFinishing?.callout_text_style || {}),
      },
      callouts: Array.isArray(savedFinishing?.callouts)
        ? savedFinishing.callouts.map((c) => ({ ...c }))
        : [],
      youtube_tags: Array.isArray(savedFinishing?.youtube_tags)
        ? [...savedFinishing.youtube_tags]
        : [],
    };
    if (!cfg.speaker_name && globalDefaults.default_speaker_name) {
      cfg.speaker_name = globalDefaults.default_speaker_name;
    }
    if (!cfg.speaker_role && globalDefaults.default_speaker_title) {
      cfg.speaker_role = globalDefaults.default_speaker_title;
    }
    tagsInput = (cfg.youtube_tags || []).join(', ');
    if (cfg.callouts.length > 0) {
      activePreviewCalloutText = cfg.callouts[0].text || activePreviewCalloutText;
      activePreviewCalloutCustomPath = cfg.callouts[0].custom_png_path || '';
    } else {
      activePreviewCalloutCustomPath = '';
    }
    refreshPreviews();
  }

  onMount(async () => {
    try {
      const s = await getAppSettings();
      if (s) {
        globalDefaults = { ...globalDefaults, ...s };
        if (s.default_render_quality && ['youtube_1440p', 'youtube_1080p', 'draft'].includes(s.default_render_quality)) {
          quality = s.default_render_quality;
        }
        if (s.loudnorm !== undefined) loudnorm = Boolean(s.loudnorm);
        if (s.org_website_domain) {
          newCalloutText = `${s.org_website_domain}/community`;
          activePreviewCalloutText = `${s.org_website_domain}/community`;
        }
      }
    } catch (e) {
      console.warn('Could not load global finishing defaults:', e);
    }
    try {
      const fonts = await listSystemFonts();
      if (Array.isArray(fonts) && fonts.length > 0) availableFonts = fonts;
    } catch (e) {
      console.warn('Could not list system fonts:', e);
    }
    hydrateFromProps();
    await grabEpisodeFrame(null);
  });

  $: if (episodeId !== lastEpId) {
    lastEpId = episodeId;
    lastMasterResult = null;
    previewVideoUrl = '';
    errorMsg = '';
    hydrateFromProps();
    grabEpisodeFrame(null);
  }

  $: effectiveIntro = cfg.intro_video_path || globalDefaults.default_intro_video_path || '';
  $: effectiveOutro = cfg.outro_image_path || globalDefaults.default_outro_image_path || '';
  $: effectiveMusic = cfg.bg_music_path || globalDefaults.default_bg_music_path || '';
  $: effectiveSpeakerLtPng = cfg.custom_speaker_lt_png || globalDefaults.default_speaker_lt_png_path || '';

  function parseSvgStyle(styleStr) {
    const s = (styleStr || 'bold').toLowerCase();
    if (s === 'normal' || s === 'regular') return { weight: '400', style: 'normal' };
    if (s === 'italic') return { weight: '400', style: 'italic' };
    if (s === 'bold_italic') return { weight: '700', style: 'italic' };
    return { weight: '700', style: 'normal' };
  }

  function svgFontStack(fam) {
    const f = (fam || 'DejaVu Sans').trim();
    return `${f}, DejaVu Sans, Liberation Sans, Segoe UI, Arial, sans-serif`;
  }

  // Exact live typography mirroring `crates/gfg-core/src/assets.rs`
  $: displaySpeakerName = (cfg.speaker_name || 'Joseph Mayaki').trim();
  $: displaySpeakerRole = (cfg.speaker_role || 'CONVENER').trim().toUpperCase();
  $: speakerNameFs = Number(cfg.speaker_name_style?.font_size) || 38;
  $: speakerNameFf = svgFontStack(cfg.speaker_name_style?.font_family);
  $: speakerNameMeta = parseSvgStyle(cfg.speaker_name_style?.font_style);
  $: speakerRoleFs = Number(cfg.speaker_role_style?.font_size) || 19;
  $: speakerRoleFf = svgFontStack(cfg.speaker_role_style?.font_family);
  $: speakerRoleMeta = parseSvgStyle(cfg.speaker_role_style?.font_style);

  $: displayCalloutText = (activePreviewCalloutText || 'godfirstgeneration.org/community').trim();
  $: calloutFs = Number(cfg.callout_text_style?.font_size) || 35;
  $: calloutFf = svgFontStack(cfg.callout_text_style?.font_family);
  $: calloutMeta = parseSvgStyle(cfg.callout_text_style?.font_style);

  function baseName(p) {
    if (!p) return '';
    return p.split('/').pop().split('\\').pop();
  }

  async function grabEpisodeFrame(ts = null) {
    isLoadingFrame = true;
    try {
      episodeFrameUrl = await extractPreviewFrame(episodeId, ts);
    } catch (e) {
      console.warn('Could not extract episode preview frame:', e);
    } finally {
      isLoadingFrame = false;
    }
  }

  async function refreshPreviews() {
    thumbPreviewUrl = await loadImg(cfg.thumbnail_image_path);
    outroPreviewUrl = await loadImg(cfg.outro_image_path || globalDefaults.default_outro_image_path);
    customLtPreviewUrl = await loadImg(cfg.custom_speaker_lt_png || globalDefaults.default_speaker_lt_png_path);
    activeCalloutCustomPngUrl = await loadImg(activePreviewCalloutCustomPath);
  }

  async function loadImg(p) {
    if (!p || !p.trim()) return '';
    try {
      return await readImageDataUrl(p);
    } catch {
      return '';
    }
  }

  async function focusCalloutPreview(co) {
    activePreviewCalloutText = co.text || '';
    activePreviewCalloutCustomPath = co.custom_png_path || '';
    activeCalloutCustomPngUrl = await loadImg(activePreviewCalloutCustomPath);
    previewMode = 'callout';
    openSections = { ...openSections, preview: true };
  }

  async function persist() {
    isSaving = true;
    errorMsg = '';
    try {
      const payload = {
        ...cfg,
        thumbnail_hold_sec: Number(cfg.thumbnail_hold_sec) || 3.0,
        outro_hold_sec: Number(cfg.outro_hold_sec) || 6.0,
        bg_music_volume_db: Number(cfg.bg_music_volume_db ?? -16.0),
        speaker_lt_start_sec: Math.max(0, Number(cfg.speaker_lt_start_sec) || 0),
        speaker_lt_duration_sec: Math.max(2, Number(cfg.speaker_lt_duration_sec) || 7),
        speaker_name_style: {
          font_family: cfg.speaker_name_style?.font_family || 'DejaVu Sans',
          font_size: Math.max(18, Math.min(56, Number(cfg.speaker_name_style?.font_size) || 38)),
          font_style: cfg.speaker_name_style?.font_style || 'bold',
        },
        speaker_role_style: {
          font_family: cfg.speaker_role_style?.font_family || 'DejaVu Sans',
          font_size: Math.max(11, Math.min(28, Number(cfg.speaker_role_style?.font_size) || 19)),
          font_style: cfg.speaker_role_style?.font_style || 'bold',
        },
        callout_text_style: {
          font_family: cfg.callout_text_style?.font_family || 'DejaVu Sans',
          font_size: Math.max(16, Math.min(52, Number(cfg.callout_text_style?.font_size) || 35)),
          font_style: cfg.callout_text_style?.font_style || 'bold',
        },
        youtube_tags: tagsInput
          .split(',')
          .map((t) => t.trim())
          .filter(Boolean),
      };
      const saved = await saveFinishingConfig(episodeId, payload);
      cfg = saved;
      onFinishingChange(saved);
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isSaving = false;
    }
  }

  async function pickAsset(kind) {
    try {
      if (kind === 'intro') {
        const f = await pickFile('Select Short Intro Video (.mp4 / .mov)', ['mp4', 'mov', 'mkv', 'webm']);
        if (f) { cfg.intro_video_path = f; await persist(); }
      } else if (kind === 'thumb') {
        const f = await pickFile('Select Episode Thumbnail Image (16:9)', ['jpg', 'jpeg', 'png', 'webp']);
        if (f) { cfg.thumbnail_image_path = f; await persist(); await refreshPreviews(); previewMode = 'thumbnail'; }
      } else if (kind === 'outro') {
        const f = await pickFile('Select Static Outro Card Image (16:9)', ['jpg', 'jpeg', 'png', 'webp']);
        if (f) { cfg.outro_image_path = f; await persist(); await refreshPreviews(); previewMode = 'outro'; }
      } else if (kind === 'music') {
        const f = await pickFile('Select Intro / Outro BG Music Track', ['mp3', 'wav', 'm4a', 'aac', 'ogg', 'flac']);
        if (f) { cfg.bg_music_path = f; await persist(); }
      } else if (kind === 'speaker_lt') {
        const f = await pickFile('Select Custom Speaker Lower-Third PNG', ['png', 'svg']);
        if (f) { cfg.custom_speaker_lt_png = f; await persist(); await refreshPreviews(); previewMode = 'speaker_lt'; }
      }
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function pickCalloutPng(calloutId) {
    try {
      const f = await pickFile('Select Custom Centered Callout PNG', ['png', 'svg']);
      if (f) {
        cfg.callouts = cfg.callouts.map((c) => (c.id === calloutId ? { ...c, custom_png_path: f } : c));
        const target = cfg.callouts.find((c) => c.id === calloutId);
        await persist();
        if (target) await focusCalloutPreview(target);
      }
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function clearCalloutPng(calloutId) {
    cfg.callouts = cfg.callouts.map((c) => (c.id === calloutId ? { ...c, custom_png_path: null } : c));
    const target = cfg.callouts.find((c) => c.id === calloutId);
    await persist();
    if (target) await focusCalloutPreview(target);
  }

  async function handleDetectCallouts() {
    isDetectingCallouts = true;
    errorMsg = '';
    try {
      const detected = await detectCallouts(episodeId);
      cfg.callouts = detected;
      if (detected.length > 0) {
        await focusCalloutPreview(detected[0]);
      }
      onFinishingChange({ ...cfg });
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isDetectingCallouts = false;
    }
  }

  async function handleAddCallout() {
    const txt = newCalloutText.trim();
    if (!txt) return;
    const next = {
      id: cfg.callouts.length + 1,
      time_sec: Math.max(0, Number(newCalloutTime) || 0),
      duration_sec: Math.max(2, Number(newCalloutDur) || 6),
      text: txt,
      custom_png_path: null,
      reason: 'Added manually',
      enabled: true,
    };
    cfg.callouts = [...cfg.callouts, next].sort((a, b) => a.time_sec - b.time_sec);
    await persist();
    await focusCalloutPreview(next);
  }

  async function handleDeleteCallout(id) {
    cfg.callouts = cfg.callouts.filter((c) => c.id !== id);
    await persist();
  }

  async function handleJumpToEditedTime(editedSec) {
    try {
      const srcSec = await mapEditedToSource(episodeId, Number(editedSec) || 0);
      onPreviewTime(srcSec);
      await grabEpisodeFrame(srcSec);
    } catch (err) {
      errorMsg = err.message || String(err);
    }
  }

  async function handleGenerateKit() {
    isGeneratingKit = true;
    errorMsg = '';
    try {
      await persist();
      const kit = await generateYoutubeKit(episodeId);
      cfg.youtube_title = kit.title;
      cfg.youtube_description = kit.description;
      cfg.youtube_tags = kit.tags || [];
      tagsInput = cfg.youtube_tags.join(', ');
      onFinishingChange({ ...cfg });
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isGeneratingKit = false;
    }
  }

  async function handleRenderQuickPreview() {
    isRenderingPreview = true;
    errorMsg = '';
    try {
      await persist();
      const res = await renderMasterPreview(episodeId, { loudnorm, punchInZoom });
      previewVideoDur = res.duration_sec || 0;
      previewVideoUrl = `http://127.0.0.1:${res.stream_port}/stream?path=${encodeURIComponent(res.preview_path)}&t=${Date.now()}`;
      previewMode = 'video';
      openSections = { ...openSections, preview: true };
    } catch (err) {
      errorMsg = err.message || String(err);
    } finally {
      isRenderingPreview = false;
    }
  }

  async function copyText(label, val) {
    try {
      await navigator.clipboard.writeText(val || '');
      copiedField = label;
      setTimeout(() => { if (copiedField === label) copiedField = ''; }, 1800);
    } catch (err) {
      errorMsg = 'Clipboard copy failed: ' + (err.message || err);
    }
  }

  async function handleRenderMaster() {
    isRenderingMaster = true;
    errorMsg = '';
    lastMasterResult = null;
    await persist();

    runBackgroundTask({
      title: `YouTube Master (${quality === 'youtube_1440p' ? '1440p VP9' : quality === 'youtube_1080p' ? '1080p HD' : '720p Draft'}) — Ep #${episodeId}`,
      type: 'render',
      action: async (updateProgress) => {
        updateProgress('Preparing Intro, Thumbnail, Overlays, Outro & BG Music...', 0);
        const unlisten = await listenTauriEvent('render-progress', (p) => {
          if (p && Number(p.episode_id) === Number(episodeId)) {
            updateProgress(p.stage || 'Mastering YouTube MP4...', p.percent ?? 0);
          }
        });
        try {
          return await renderMasterEpisode(episodeId, {
            quality,
            loudnorm,
            punchInZoom,
            burnSubtitles,
          });
        } finally {
          unlisten();
        }
      },
      onSuccess: (res) => {
        lastMasterResult = res;
        isRenderingMaster = false;
      },
      onError: (err) => {
        errorMsg = err.message || String(err);
        isRenderingMaster = false;
      },
    });
  }
</script>

<section class="finishing-studio">
  <div class="fin-header">
    <div>
      <h2>Finishing &amp; Release Studio</h2>
      <p class="sub-hint">
        Intro → Thumbnail → Cleaned Teaching ({formatDuration(finalDurationSec)}) + Lower-Thirds &amp; Callouts → Outro
      </p>
    </div>
    <div class="fin-header-status">
      <button
        type="button"
        class="btn-mini"
        on:click={() => setAllSections(!allOpen)}
        title={allOpen ? 'Collapse all finishing sections' : 'Expand all finishing sections'}
      >
        {allOpen ? 'Collapse All ▴' : 'Expand All ▾'}
      </button>
      {#if isSaving}
        <span class="save-badge">Saving...</span>
      {:else}
        <span class="save-badge ok">✓ Synced</span>
      {/if}
    </div>
  </div>

  {#if errorMsg}
    <div class="error-banner">⚠️ {errorMsg}</div>
  {/if}

  <!-- LIVE 16:9 BROADCAST PREVIEW MONITOR (COLLAPSIBLE) -->
  <div class="fin-card preview-monitor-card" class:is-collapsed={!openSections.preview}>
    <div class="card-head acc-head">
      <button
        type="button"
        class="acc-toggle"
        on:click={() => toggleSection('preview')}
        aria-expanded={openSections.preview}
      >
        <span class="acc-chev">{openSections.preview ? '▾' : '▸'}</span>
        <h3>📺 Live 16:9 Broadcast Preview</h3>
        <span class="acc-summary font-mono">
          {previewVideoUrl ? `Sample ${previewVideoDur.toFixed(0)}s ready` : `Stage: ${previewMode.replace('_', ' ')}`}
        </span>
      </button>
      <div class="preview-actions-row">
        {#if openSections.preview}
          <button
            type="button"
            class="btn-mini"
            on:click={() => grabEpisodeFrame(currentTime > 0 ? currentTime : null)}
            disabled={isLoadingFrame}
            title="Capture the current video player frame as preview background"
          >
            {isLoadingFrame ? 'Grabbing...' : '📷 Grab Frame'}
          </button>
        {/if}
        <button
          type="button"
          class="btn-preview-clip"
          on:click={handleRenderQuickPreview}
          disabled={isRenderingPreview || isRenderingMaster}
          title="Renders a fast ~15s 720p test MP4 with Intro + Thumbnail + Lower-Third + Callout + Outro + BG Music Fades"
        >
          {#if isRenderingPreview}
            <span class="spinner"></span> Building ~15s Test...
          {:else}
            ⚡ ~15s Video Preview
          {/if}
        </button>
      </div>
    </div>

    {#if openSections.preview}
    <!-- Scene Switcher Tabs -->
    <div class="preview-scene-tabs">
      <button type="button" class="scene-tab" class:active={previewMode === 'thumbnail'} on:click={() => (previewMode = 'thumbnail')}>
        1. Thumbnail ({cfg.thumbnail_hold_sec}s)
      </button>
      <button type="button" class="scene-tab" class:active={previewMode === 'speaker_lt'} on:click={() => (previewMode = 'speaker_lt')}>
        2. Speaker Lower-Third
      </button>
      <button type="button" class="scene-tab" class:active={previewMode === 'callout'} on:click={() => (previewMode = 'callout')}>
        3. Callout Banner
      </button>
      <button type="button" class="scene-tab" class:active={previewMode === 'outro'} on:click={() => (previewMode = 'outro')}>
        4. Outro ({cfg.outro_hold_sec}s)
      </button>
      {#if previewVideoUrl}
        <button type="button" class="scene-tab video-ready" class:active={previewMode === 'video'} on:click={() => (previewMode = 'video')}>
          ▶️ Play Sample ({previewVideoDur.toFixed(0)}s)
        </button>
      {/if}
    </div>

    <!-- 16:9 Stage Canvas -->
    <div class="broadcast-stage-169">
      {#if previewMode === 'video' && previewVideoUrl}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video
          src={previewVideoUrl}
          controls
          autoplay
          class="stage-video-player"
        ></video>
      {:else if previewMode === 'thumbnail'}
        {#if thumbPreviewUrl}
          <img src={thumbPreviewUrl} alt="Episode Thumbnail Preview" class="stage-bg-img contain" />
        {:else}
          <div class="stage-empty">
            <span>No Episode Thumbnail selected yet — expand Step 1 below to pick one.</span>
          </div>
        {/if}
      {:else if previewMode === 'outro'}
        {#if outroPreviewUrl}
          <img src={outroPreviewUrl} alt="Static Outro Preview" class="stage-bg-img contain" />
        {:else}
          <div class="stage-empty">
            <span>No Static Outro Card selected yet — set in ⚙️ Settings or expand Step 1 below.</span>
          </div>
        {/if}
      {:else}
        <!-- Real Extracted Episode Frame + Exact 1920x1080 SVG Composite Overlay -->
        {#if episodeFrameUrl}
          <img src={episodeFrameUrl} alt="Episode video frame" class="stage-bg-img" />
        {:else}
          <div class="stage-empty"><span>Loading episode video frame...</span></div>
        {/if}

        {#if previewMode === 'speaker_lt' && cfg.show_speaker_lower_third}
          <svg class="stage-overlay-svg" viewBox="0 0 1920 1080" preserveAspectRatio="xMidYMid meet">
            {#if customLtPreviewUrl}
              <image href={customLtPreviewUrl} x="78" y="825" width="1140" height="195" preserveAspectRatio="xMinYMid meet" />
            {:else}
              <g transform="translate(84, 842) scale(1.25)">
                <image href={blankSpeakerLtUrl} x="0" y="0" width="768" height="144" />
                <text
                  x="176"
                  y="68"
                  font-family={speakerNameFf}
                  font-size={speakerNameFs}
                  font-weight={speakerNameMeta.weight}
                  font-style={speakerNameMeta.style}
                  fill="#0A0A0A"
                  letter-spacing="0.5"
                >{displaySpeakerName}</text>
                <text
                  x="176"
                  y="130"
                  font-family={speakerRoleFf}
                  font-size={speakerRoleFs}
                  font-weight={speakerRoleMeta.weight}
                  font-style={speakerRoleMeta.style}
                  fill="#FFFFFF"
                  letter-spacing="4.0"
                >{displaySpeakerRole}</text>
              </g>
            {/if}
          </svg>
        {:else if previewMode === 'speaker_lt' && !cfg.show_speaker_lower_third}
          <div class="stage-pill-badge">Speaker Lower-Third is Disabled</div>
        {:else if previewMode === 'callout'}
          <svg class="stage-overlay-svg" viewBox="0 0 1920 1080" preserveAspectRatio="xMidYMid meet">
            {#if activeCalloutCustomPngUrl}
              <image href={activeCalloutCustomPngUrl} x="240" y="845" width="1440" height="175" preserveAspectRatio="xMidYMid meet" />
            {:else}
              <g transform="translate(393.75, 866) scale(1.25)">
                <image href={blankCalloutUrl} x="0" y="0" width="906" height="120" />
                <text
                  x="453"
                  y="49"
                  text-anchor="middle"
                  font-family={calloutFf}
                  font-size={calloutFs}
                  font-weight={calloutMeta.weight}
                  font-style={calloutMeta.style}
                  fill="#0A0A0A"
                  letter-spacing="0.4"
                >{displayCalloutText}</text>
              </g>
            {/if}
          </svg>
        {/if}
      {/if}
    </div>
    {/if}
  </div>

  <!-- 1. ASSEMBLY SEQUENCE STRIP (COLLAPSIBLE) -->
  <div class="fin-card" class:is-collapsed={!openSections.assembly}>
    <div class="card-head acc-head">
      <button
        type="button"
        class="acc-toggle"
        on:click={() => toggleSection('assembly')}
        aria-expanded={openSections.assembly}
      >
        <span class="acc-chev">{openSections.assembly ? '▾' : '▸'}</span>
        <h3>1. Assembly Sequence &amp; BG Music</h3>
        <span class="acc-summary font-mono">
          {effectiveIntro ? 'Intro ✓' : 'No Intro'} • Thumb {cfg.thumbnail_image_path ? `${cfg.thumbnail_hold_sec}s` : '—'} • Outro {effectiveOutro ? `${cfg.outro_hold_sec}s` : '—'} • {effectiveMusic ? `Music ${cfg.bg_music_volume_db}dB` : 'No Music'}
        </span>
      </button>
    </div>

    {#if openSections.assembly}
    <div class="assembly-grid">
      <!-- Intro Video -->
      <div class="slot-box">
        <div class="slot-badge">STEP 1 • INTRO</div>
        <div class="slot-title">Short Intro Video</div>
        <div class="slot-file font-mono" title={effectiveIntro}>
          {effectiveIntro ? baseName(effectiveIntro) : 'None (starts with Thumbnail)'}
        </div>
        <div class="slot-actions">
          <button type="button" class="btn-mini" on:click={() => pickAsset('intro')}>🎬 Choose</button>
          {#if cfg.intro_video_path}
            <button type="button" class="btn-clear" on:click={async () => { cfg.intro_video_path = null; await persist(); }}>Use Default</button>
          {/if}
        </div>
      </div>

      <!-- Thumbnail Card -->
      <div class="slot-box">
        <div class="slot-badge">STEP 2 • BEFORE PRAYER</div>
        <div class="slot-title">Episode Thumbnail Card</div>
        {#if thumbPreviewUrl}
          <button type="button" class="slot-thumb-btn" on:click={() => { previewMode = 'thumbnail'; openSections = { ...openSections, preview: true }; }} title="Inspect Thumbnail on 16:9 monitor">
            <img src={thumbPreviewUrl} alt="Thumbnail preview" class="slot-thumb" />
          </button>
        {:else}
          <div class="slot-file font-mono">Not attached yet</div>
        {/if}
        <div class="slot-inline-row">
          <button type="button" class="btn-mini" on:click={() => pickAsset('thumb')}>🖼️ Choose</button>
          <label class="sec-input">
            <span>Hold</span>
            <input type="number" min="0.5" max="15" step="0.5" bind:value={cfg.thumbnail_hold_sec} on:change={persist} />
            <span>s</span>
          </label>
          {#if cfg.thumbnail_image_path}
            <button type="button" class="btn-clear" on:click={async () => { cfg.thumbnail_image_path = null; thumbPreviewUrl = ''; await persist(); }}>✕</button>
          {/if}
        </div>
      </div>

      <!-- Cleaned Teaching -->
      <div class="slot-box slot-main">
        <div class="slot-badge accent">STEP 3 • MAIN BODY</div>
        <div class="slot-title">Cleaned Episode</div>
        <div class="slot-duration font-mono">{formatDuration(finalDurationSec)}</div>
        <div class="slot-sub">All approved silences, fillers &amp; prayer trims applied + Lower-Thirds &amp; Callouts.</div>
      </div>

      <!-- Static Outro -->
      <div class="slot-box">
        <div class="slot-badge">STEP 4 • OUTRO</div>
        <div class="slot-title">Static Outro Card</div>
        {#if outroPreviewUrl}
          <button type="button" class="slot-thumb-btn" on:click={() => { previewMode = 'outro'; openSections = { ...openSections, preview: true }; }} title="Inspect Outro on 16:9 monitor">
            <img src={outroPreviewUrl} alt="Outro card preview" class="slot-thumb" />
          </button>
        {:else}
          <div class="slot-file font-mono">{effectiveOutro ? baseName(effectiveOutro) : 'Set in Settings or pick here'}</div>
        {/if}
        <div class="slot-inline-row">
          <button type="button" class="btn-mini" on:click={() => pickAsset('outro')}>🖼️ Choose</button>
          <label class="sec-input">
            <span>Hold</span>
            <input type="number" min="1" max="20" step="0.5" bind:value={cfg.outro_hold_sec} on:change={persist} />
            <span>s</span>
          </label>
          {#if cfg.outro_image_path}
            <button type="button" class="btn-clear" on:click={async () => { cfg.outro_image_path = null; await persist(); await refreshPreviews(); }}>Default</button>
          {/if}
        </div>
      </div>
    </div>

    <!-- Intro / Outro BG Music Row -->
    <div class="music-row">
      <div class="music-left">
        <span class="music-icon">🎵</span>
        <div>
          <strong>Intro &amp; Outro Background Music Bed</strong>
          <div class="mini-note">
            Fades in over Intro + Thumbnail, ducks smoothly into opening prayer, then returns over the Outro card.
          </div>
        </div>
      </div>
      <div class="music-controls">
        <span class="font-mono music-file" title={effectiveMusic}>
          {effectiveMusic ? baseName(effectiveMusic) : 'No music selected'}
        </span>
        <button type="button" class="btn-mini" on:click={() => pickAsset('music')}>🎵 Pick Track</button>
        {#if cfg.bg_music_path}
          <button type="button" class="btn-clear" on:click={async () => { cfg.bg_music_path = null; await persist(); }}>Default</button>
        {/if}
        <label class="vol-slider">
          <span>Level: <strong class="font-mono">{cfg.bg_music_volume_db} dB</strong></span>
          <input type="range" min="-30" max="-6" step="1" bind:value={cfg.bg_music_volume_db} on:change={persist} />
        </label>
      </div>
    </div>
    {/if}
  </div>

  <!-- 2. CONVENER SPEAKER LOWER-THIRD (COLLAPSIBLE) -->
  <div class="fin-card" class:is-collapsed={!openSections.lowerThird}>
    <div class="card-head acc-head">
      <button
        type="button"
        class="acc-toggle"
        on:click={() => toggleSection('lowerThird')}
        aria-expanded={openSections.lowerThird}
      >
        <span class="acc-chev">{openSections.lowerThird ? '▾' : '▸'}</span>
        <h3>2. Convener Speaker Lower-Third</h3>
        <span class="acc-summary font-mono">
          {cfg.show_speaker_lower_third ? `${displaySpeakerName} • ${displaySpeakerRole} @ ${cfg.speaker_lt_start_sec}s (${cfg.speaker_lt_duration_sec}s)` : 'Disabled'}
        </span>
      </button>
      <label class="toggle-inline">
        <input type="checkbox" bind:checked={cfg.show_speaker_lower_third} on:change={persist} />
        <span>Enabled</span>
      </label>
    </div>

    {#if openSections.lowerThird}
    <!-- Exact Official Blank Template Preview -->
    <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
    <div class="lt-preview-stage" on:click={() => { previewMode = 'speaker_lt'; openSections = { ...openSections, preview: true }; }} title="Click to preview on 16:9 monitor above">
      {#if customLtPreviewUrl}
        <img src={customLtPreviewUrl} alt="Custom Speaker Lower Third" class="custom-ov-img" />
      {:else}
        <svg viewBox="0 0 768 144" class="template-svg-preview">
          <image href={blankSpeakerLtUrl} x="0" y="0" width="768" height="144" />
          <text
            x="176"
            y="68"
            font-family={speakerNameFf}
            font-size={speakerNameFs}
            font-weight={speakerNameMeta.weight}
            font-style={speakerNameMeta.style}
            fill="#0A0A0A"
            letter-spacing="0.5"
          >{displaySpeakerName}</text>
          <text
            x="176"
            y="130"
            font-family={speakerRoleFf}
            font-size={speakerRoleFs}
            font-weight={speakerRoleMeta.weight}
            font-style={speakerRoleMeta.style}
            fill="#FFFFFF"
            letter-spacing="4.0"
          >{displaySpeakerRole}</text>
        </svg>
      {/if}
    </div>

    <div class="form-2col">
      <label class="field">
        <span>Speaker Name</span>
        <input
          type="text"
          placeholder="Joseph Mayaki"
          bind:value={cfg.speaker_name}
          on:focus={() => (previewMode = 'speaker_lt')}
          on:blur={persist}
        />
      </label>
      <label class="field">
        <span>Role / Title</span>
        <input
          type="text"
          placeholder="CONVENER"
          bind:value={cfg.speaker_role}
          on:focus={() => (previewMode = 'speaker_lt')}
          on:blur={persist}
        />
      </label>
      <label class="field">
        <span>Appear at (sec into teaching)</span>
        <input type="number" min="0" step="1" bind:value={cfg.speaker_lt_start_sec} on:change={persist} />
      </label>
      <label class="field">
        <span>Hold Duration (sec)</span>
        <input type="number" min="2" max="20" step="0.5" bind:value={cfg.speaker_lt_duration_sec} on:change={persist} />
      </label>
    </div>

    <!-- Adjustable Typography: Name & Role -->
    <div class="typo-box">
      <div class="typo-row">
        <span class="typo-label">Name Font</span>
        <select
          class="typo-font"
          bind:value={cfg.speaker_name_style.font_family}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
        >
          {#each availableFonts as f}<option value={f}>{f}</option>{/each}
        </select>
        <select
          class="typo-style"
          bind:value={cfg.speaker_name_style.font_style}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
        >
          <option value="normal">Regular</option>
          <option value="bold">Bold</option>
          <option value="italic">Italic</option>
          <option value="bold_italic">Bold Italic</option>
        </select>
        <input
          type="number"
          min="18"
          max="56"
          step="1"
          class="typo-size"
          bind:value={cfg.speaker_name_style.font_size}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
          title="Speaker Name font size (px)"
        />
        <span class="typo-unit">px</span>
      </div>

      <div class="typo-row">
        <span class="typo-label">Role Font</span>
        <select
          class="typo-font"
          bind:value={cfg.speaker_role_style.font_family}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
        >
          {#each availableFonts as f}<option value={f}>{f}</option>{/each}
        </select>
        <select
          class="typo-style"
          bind:value={cfg.speaker_role_style.font_style}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
        >
          <option value="normal">Regular</option>
          <option value="bold">Bold</option>
          <option value="italic">Italic</option>
          <option value="bold_italic">Bold Italic</option>
        </select>
        <input
          type="number"
          min="11"
          max="28"
          step="1"
          class="typo-size"
          bind:value={cfg.speaker_role_style.font_size}
          on:change={() => { previewMode = 'speaker_lt'; persist(); }}
          title="Role font size (px)"
        />
        <span class="typo-unit">px</span>
      </div>
    </div>

    <div class="custom-png-row">
      <button type="button" class="btn-mini" on:click={() => pickAsset('speaker_lt')}>🖼️ Custom PNG Override</button>
      {#if cfg.custom_speaker_lt_png}
        <button type="button" class="btn-clear" on:click={async () => { cfg.custom_speaker_lt_png = null; await persist(); await refreshPreviews(); }}>Use Official GFG Template</button>
      {/if}
      <span class="font-mono mini-path">
        {effectiveSpeakerLtPng ? `Override: ${baseName(effectiveSpeakerLtPng)}` : 'Official GFG blank template'}
      </span>
    </div>
    {/if}
  </div>

  <!-- 3. CENTERED INFO / LINK CALLOUT BANNERS (COLLAPSIBLE) -->
  <div class="fin-card" class:is-collapsed={!openSections.callouts}>
    <div class="card-head acc-head">
      <button
        type="button"
        class="acc-toggle"
        on:click={() => toggleSection('callouts')}
        aria-expanded={openSections.callouts}
      >
        <span class="acc-chev">{openSections.callouts ? '▾' : '▸'}</span>
        <h3>3. Centered Info / Link Callout Banners</h3>
        <span class="acc-summary font-mono">
          {activeCalloutCount} active / {cfg.callouts.length} total
        </span>
      </button>
      <button type="button" class="btn-ai-sm" on:click={async () => { openSections = { ...openSections, callouts: true }; await handleDetectCallouts(); }} disabled={isDetectingCallouts}>
        {#if isDetectingCallouts}
          <span class="spinner"></span> Scanning...
        {:else}
          ✨ Auto-Detect Mentions
        {/if}
      </button>
    </div>

    {#if openSections.callouts}
    <!-- Exact Official Blank Template Preview -->
    <!-- svelte-ignore a11y_click_events_have_key_events a11y_no_static_element_interactions -->
    <div class="lt-preview-stage centered" on:click={() => { previewMode = 'callout'; openSections = { ...openSections, preview: true }; }} title="Click to preview on 16:9 monitor above">
      {#if activeCalloutCustomPngUrl}
        <img src={activeCalloutCustomPngUrl} alt="Custom Callout Banner" class="custom-ov-img" />
      {:else}
        <svg viewBox="0 0 906 120" class="template-svg-preview callout-svg">
          <image href={blankCalloutUrl} x="0" y="0" width="906" height="120" />
          <text
            x="453"
            y="49"
            text-anchor="middle"
            font-family={calloutFf}
            font-size={calloutFs}
            font-weight={calloutMeta.weight}
            font-style={calloutMeta.style}
            fill="#0A0A0A"
            letter-spacing="0.4"
          >{displayCalloutText}</text>
        </svg>
      {/if}
    </div>

    <!-- Adjustable Typography: Callout Banner -->
    <div class="typo-box">
      <div class="typo-row">
        <span class="typo-label">Banner Font</span>
        <select
          class="typo-font"
          bind:value={cfg.callout_text_style.font_family}
          on:change={() => { previewMode = 'callout'; persist(); }}
        >
          {#each availableFonts as f}<option value={f}>{f}</option>{/each}
        </select>
        <select
          class="typo-style"
          bind:value={cfg.callout_text_style.font_style}
          on:change={() => { previewMode = 'callout'; persist(); }}
        >
          <option value="normal">Regular</option>
          <option value="bold">Bold</option>
          <option value="italic">Italic</option>
          <option value="bold_italic">Bold Italic</option>
        </select>
        <input
          type="number"
          min="16"
          max="52"
          step="1"
          class="typo-size"
          bind:value={cfg.callout_text_style.font_size}
          on:change={() => { previewMode = 'callout'; persist(); }}
          title="Callout Banner font size (px)"
        />
        <span class="typo-unit">px</span>
      </div>
    </div>

    <!-- Quick Add Callout Row -->
    <div class="add-callout-row">
      <input
        type="text"
        placeholder="e.g. godfirstgeneration.org/community"
        bind:value={newCalloutText}
        on:input={() => { activePreviewCalloutText = newCalloutText; activeCalloutCustomPngUrl = ''; previewMode = 'callout'; }}
        class="co-text-input"
      />
      <input type="number" min="0" step="1" bind:value={newCalloutTime} title="Edited timeline seconds" class="co-num" />
      <button
        type="button"
        class="btn-mini"
        title="Copy current video player timestamp"
        on:click={() => (newCalloutTime = Math.round(currentTime))}
      >
        ⏱ Playhead
      </button>
      <button type="button" class="btn-mini primary" on:click={handleAddCallout}>+ Add</button>
    </div>

    {#if cfg.callouts.length === 0}
      <div class="empty-callouts">
        Click <strong>✨ Auto-Detect Mentions</strong> to let Gemini spot website, community, devotional, or episode mentions — or add one manually above.
      </div>
    {:else}
      <div class="callout-list">
        {#each cfg.callouts as co (co.id)}
          <div class="callout-item" class:disabled={!co.enabled}>
            <input type="checkbox" bind:checked={co.enabled} on:change={persist} />
            <input
              type="text"
              bind:value={co.text}
              on:focus={() => focusCalloutPreview(co)}
              on:input={() => (activePreviewCalloutText = co.text)}
              on:blur={persist}
              class="co-item-text"
            />
            <input
              type="number"
              min="0"
              step="1"
              bind:value={co.time_sec}
              on:change={persist}
              class="co-num"
              title="Edited time (sec)"
            />
            <input
              type="number"
              min="2"
              max="15"
              step="0.5"
              bind:value={co.duration_sec}
              on:change={persist}
              class="co-num-sm"
              title="Duration (sec)"
            />
            <button type="button" class="btn-icon" on:click={async () => { await focusCalloutPreview(co); await handleJumpToEditedTime(co.time_sec); }} title="Preview moment in video player">▶</button>
            <button
              type="button"
              class="btn-icon"
              class:override-active={Boolean(co.custom_png_path)}
              on:click={() => pickCalloutPng(co.id)}
              title={co.custom_png_path ? `Custom PNG: ${baseName(co.custom_png_path)}` : 'Optional custom PNG override'}
            >🖼️</button>
            {#if co.custom_png_path}
              <button type="button" class="btn-icon" on:click={() => clearCalloutPng(co.id)} title="Revert to official GFG blank template">↺</button>
            {/if}
            <button type="button" class="btn-icon danger" on:click={() => handleDeleteCallout(co.id)} title="Remove callout">🗑</button>
          </div>
        {/each}
      </div>
    {/if}
    {/if}
  </div>

  <!-- 4. MASTER EXPORT & YOUTUBE PUBLISHING KIT (COLLAPSIBLE) -->
  <div class="fin-card master-card" class:is-collapsed={!openSections.master}>
    <div class="card-head acc-head">
      <button
        type="button"
        class="acc-toggle"
        on:click={() => toggleSection('master')}
        aria-expanded={openSections.master}
      >
        <span class="acc-chev">{openSections.master ? '▾' : '▸'}</span>
        <h3>4. Master Export &amp; YouTube Publishing Kit</h3>
        <span class="acc-summary font-mono">
          {quality === 'youtube_1440p' ? '1440p VP9' : quality === 'youtube_1080p' ? '1080p HD' : '720p Draft'} • {cfg.youtube_title ? 'SEO Kit ✓' : 'SEO Pending'}
        </span>
      </button>
      <button type="button" class="btn-ai-sm" on:click={async () => { openSections = { ...openSections, master: true }; await handleGenerateKit(); }} disabled={isGeneratingKit}>
        {#if isGeneratingKit}
          <span class="spinner"></span> Writing SEO Kit...
        {:else}
          ✨ Generate YouTube Kit
        {/if}
      </button>
    </div>

    {#if openSections.master}
    <!-- Master Render Bar -->
    <div class="master-render-bar">
      <div class="master-opts">
        <label class="opt-group">
          <span>YouTube Resolution &amp; Codec</span>
          <select bind:value={quality} disabled={isRenderingMaster}>
            <option value="youtube_1440p">1440p YouTube VP9-Boost (2560×1440, CRF 17 — Sharpest)</option>
            <option value="youtube_1080p">1080p YouTube Master (1920×1080, CRF 17)</option>
            <option value="draft">720p Fast Draft Preview (CRF 23)</option>
          </select>
        </label>

        <label class="check-pill">
          <input type="checkbox" bind:checked={loudnorm} disabled={isRenderingMaster} />
          <span>-14 LUFS Audio</span>
        </label>

        <label class="check-pill" title="Keep OFF for slide decks/webinars so slide text near edges is never cropped. Only enable for centered talking-head videos.">
          <input type="checkbox" bind:checked={punchInZoom} disabled={isRenderingMaster} />
          <span>112% Punch-In Cuts <em style="opacity:0.65; font-style:normal">(talking-head only)</em></span>
        </label>

        <label class="check-pill">
          <input type="checkbox" bind:checked={burnSubtitles} disabled={isRenderingMaster} />
          <span>Burn-In Subtitles</span>
        </label>
      </div>

      <button type="button" class="btn-render-master" on:click={handleRenderMaster} disabled={isRenderingMaster}>
        {#if isRenderingMaster}
          <span class="spinner"></span> Mastering in Background...
        {:else}
          🚀 Render Complete YouTube Master
        {/if}
      </button>
    </div>

    {#if lastMasterResult}
      <div class="master-success font-mono">
        <div class="ms-head">
          ✓ Complete YouTube Master Rendered ({formatDuration(lastMasterResult.duration_sec)} • {lastMasterResult.overlays_applied} graphics overlays • +{lastMasterResult.content_offset_sec.toFixed(1)}s intro/thumbnail offset)
        </div>
        <div class="ms-row">🎬 Video: <strong>{lastMasterResult.output_path}</strong></div>
        {#if lastMasterResult.subtitle_srt_path}
          <div class="ms-row">💬 Shifted Captions (.srt): {lastMasterResult.subtitle_srt_path}</div>
        {/if}
        {#if lastMasterResult.chapters_path}
          <div class="ms-row">📑 Shifted Chapters: {lastMasterResult.chapters_path}</div>
        {/if}
        {#if lastMasterResult.publishing_kit_path}
          <div class="ms-row">📋 YouTube Publishing Kit: {lastMasterResult.publishing_kit_path}</div>
        {/if}
      </div>
    {/if}

    <!-- Ready-to-Paste YouTube SEO Fields -->
    <div class="yt-kit-grid">
      <div class="field full-span">
        <div class="field-top">
          <span>YouTube Video Title</span>
          <button type="button" class="btn-copy" on:click={() => copyText('title', cfg.youtube_title)}>
            {copiedField === 'title' ? '✓ Copied' : '📋 Copy Title'}
          </button>
        </div>
        <input
          type="text"
          placeholder={episodeTitle || 'Click "Generate YouTube Kit" above'}
          bind:value={cfg.youtube_title}
          on:blur={persist}
        />
      </div>

      <div class="field full-span">
        <div class="field-top">
          <span>YouTube Description (includes exact offset-shifted Chapters)</span>
          <button type="button" class="btn-copy" on:click={() => copyText('desc', cfg.youtube_description)}>
            {copiedField === 'desc' ? '✓ Copied' : '📋 Copy Description'}
          </button>
        </div>
        <textarea
          rows="7"
          placeholder="Summary, key takeaways, shifted YouTube chapters (accounting for Intro + Thumbnail), and GFG links..."
          bind:value={cfg.youtube_description}
          on:blur={persist}
        ></textarea>
      </div>

      <div class="field full-span">
        <div class="field-top">
          <span>YouTube Tags (comma-separated)</span>
          <button type="button" class="btn-copy" on:click={() => copyText('tags', tagsInput)}>
            {copiedField === 'tags' ? '✓ Copied' : '📋 Copy Tags'}
          </button>
        </div>
        <input
          type="text"
          placeholder="christian relationships, god first generation, mrg1010, godly dating, youth ministry..."
          bind:value={tagsInput}
          on:blur={persist}
        />
      </div>
    </div>
    {/if}
  </div>
</section>

<style>
  .finishing-studio {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .fin-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.75rem;
    padding: 0.75rem 1rem;
    background: var(--bg-panel);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
  }

  .fin-header-status {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
  }

  .fin-header h2 {
    margin: 0;
    font-size: 0.98rem;
    font-weight: 700;
  }

  .sub-hint {
    margin: 0.2rem 0 0 0;
    font-size: 0.76rem;
    color: var(--text-secondary);
  }

  .save-badge {
    font-size: 0.72rem;
    padding: 0.2rem 0.6rem;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
  }

  .save-badge.ok {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  .error-banner {
    background: rgba(244, 63, 94, 0.14);
    border: 1px solid rgba(244, 63, 94, 0.35);
    color: #fda4af;
    border-radius: var(--radius-md);
    padding: 0.7rem 1rem;
    font-size: 0.82rem;
  }

  .fin-card {
    background: var(--bg-panel);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.85rem 1.05rem;
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
  }

  .fin-card.is-collapsed {
    padding: 0.58rem 1.05rem;
    gap: 0;
  }

  .card-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.6rem;
  }

  .acc-head {
    width: 100%;
  }

  .acc-toggle {
    flex: 1;
    min-width: 240px;
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.55rem;
    background: transparent;
    border: none;
    padding: 0.1rem 0;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
  }

  .acc-toggle:hover h3 {
    color: #86efac;
  }

  .acc-chev {
    font-size: 0.85rem;
    color: var(--text-muted);
    width: 12px;
    display: inline-block;
  }

  .acc-summary {
    font-size: 0.71rem;
    color: var(--text-muted);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.07);
    padding: 0.12rem 0.5rem;
    border-radius: 999px;
  }

  .card-head h3 {
    margin: 0;
    font-size: 0.88rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .preview-actions-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .btn-preview-clip {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    background: linear-gradient(135deg, #0284c7, #2563eb);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.42rem 0.85rem;
    font-size: 0.78rem;
    font-weight: 700;
    cursor: pointer;
  }

  .btn-preview-clip:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .preview-scene-tabs {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
  }

  .scene-tab {
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    padding: 0.34rem 0.72rem;
    font-size: 0.75rem;
    font-weight: 600;
    cursor: pointer;
  }

  .scene-tab.active {
    background: rgba(34, 197, 94, 0.18);
    border-color: #22c55e;
    color: #86efac;
  }

  .scene-tab.video-ready {
    border-color: rgba(56, 189, 248, 0.5);
    color: #7dd3fc;
  }

  .scene-tab.video-ready.active {
    background: rgba(2, 132, 199, 0.25);
    border-color: #38bdf8;
    color: #e0f2fe;
  }

  .broadcast-stage-169 {
    position: relative;
    width: 100%;
    max-width: 820px;
    margin: 0 auto;
    aspect-ratio: 16 / 9;
    background: #070b14;
    border-radius: var(--radius-sm);
    overflow: hidden;
    border: 1px solid rgba(255, 255, 255, 0.14);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }

  .stage-bg-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .stage-bg-img.contain {
    object-fit: contain;
    background: #000;
  }

  .stage-overlay-svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    z-index: 2;
  }

  .stage-video-player {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    background: #000;
  }

  .stage-empty {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 1.5rem;
    color: var(--text-muted);
    font-size: 0.84rem;
  }

  .stage-pill-badge {
    position: absolute;
    bottom: 18px;
    left: 18px;
    background: rgba(15, 23, 42, 0.85);
    border: 1px solid rgba(255, 255, 255, 0.2);
    color: #cbd5e1;
    padding: 0.35rem 0.7rem;
    border-radius: 6px;
    font-size: 0.75rem;
    z-index: 3;
  }

  .mini-note {
    font-size: 0.74rem;
    color: var(--text-muted);
  }

  .assembly-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 0.75rem;
  }

  @media (max-width: 980px) {
    .assembly-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .slot-box {
    background: rgba(10, 14, 23, 0.65);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 0.75rem;
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
  }

  .slot-main {
    border-color: rgba(34, 197, 94, 0.45);
    background: rgba(20, 83, 45, 0.14);
  }

  .slot-badge {
    font-size: 0.62rem;
    font-weight: 700;
    letter-spacing: 0.06em;
    color: var(--text-muted);
  }

  .slot-badge.accent {
    color: #4ade80;
  }

  .slot-title {
    font-size: 0.84rem;
    font-weight: 700;
    color: var(--text-primary);
  }

  .slot-duration {
    font-size: 1.15rem;
    font-weight: 700;
    color: #4ade80;
  }

  .slot-sub {
    font-size: 0.72rem;
    color: var(--text-secondary);
    line-height: 1.35;
  }

  .slot-file {
    font-size: 0.72rem;
    color: var(--accent-cyan);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .slot-thumb-btn {
    padding: 0;
    border: none;
    background: transparent;
    cursor: pointer;
    width: 100%;
    display: block;
  }

  .slot-thumb {
    width: 100%;
    aspect-ratio: 16 / 9;
    object-fit: cover;
    border-radius: 4px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    display: block;
  }

  .slot-actions,
  .slot-inline-row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
    margin-top: auto;
  }

  .sec-input {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .sec-input input {
    width: 48px;
    padding: 0.2rem 0.35rem;
    font-size: 0.74rem;
  }

  .music-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.8rem;
    padding: 0.75rem 0.9rem;
    border-radius: var(--radius-sm);
    background: rgba(99, 102, 241, 0.07);
    border: 1px solid rgba(99, 102, 241, 0.22);
  }

  .music-left {
    display: flex;
    align-items: center;
    gap: 0.65rem;
    font-size: 0.82rem;
  }

  .music-icon {
    font-size: 1.25rem;
  }

  .music-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.6rem;
  }

  .music-file {
    font-size: 0.74rem;
    color: var(--accent-cyan);
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .vol-slider {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.74rem;
    color: var(--text-secondary);
  }

  .vol-slider input {
    width: 90px;
    accent-color: #22c55e;
  }

  .lt-preview-stage {
    background: linear-gradient(135deg, #0b1220, #16233b);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 0.75rem 0.9rem;
    min-height: 82px;
    display: flex;
    align-items: center;
    cursor: pointer;
  }

  .lt-preview-stage.centered {
    justify-content: center;
  }

  .template-svg-preview {
    width: 100%;
    max-width: 390px;
    height: auto;
    display: block;
  }

  .template-svg-preview.callout-svg {
    max-width: 440px;
  }

  .custom-ov-img {
    max-height: 68px;
    max-width: 100%;
    object-fit: contain;
  }

  .typo-box {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    padding: 0.55rem 0.65rem;
    border-radius: var(--radius-sm);
    background: rgba(10, 14, 23, 0.5);
    border: 1px solid var(--border-subtle);
  }

  .typo-row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
  }

  .typo-label {
    font-size: 0.7rem;
    font-weight: 600;
    color: var(--text-muted);
    min-width: 68px;
  }

  .typo-font {
    flex: 1;
    min-width: 120px;
    padding: 0.28rem 0.45rem;
    font-size: 0.74rem;
  }

  .typo-style {
    width: 102px;
    padding: 0.28rem 0.4rem;
    font-size: 0.74rem;
  }

  .typo-size {
    width: 54px;
    padding: 0.28rem 0.4rem;
    font-size: 0.74rem;
  }

  .typo-unit {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .form-2col {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.65rem;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: 0.74rem;
    color: var(--text-secondary);
  }

  .field-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .custom-png-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .mini-path {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .add-callout-row {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    flex-wrap: wrap;
  }

  .co-text-input,
  .co-item-text {
    flex: 1;
    min-width: 150px;
  }

  .co-num {
    width: 64px;
  }

  .co-num-sm {
    width: 52px;
  }

  .empty-callouts {
    font-size: 0.78rem;
    color: var(--text-muted);
    padding: 0.75rem;
    text-align: center;
    border: 1px dashed var(--border-subtle);
    border-radius: var(--radius-sm);
  }

  .callout-list {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
    max-height: 220px;
    overflow-y: auto;
  }

  .callout-item {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.35rem 0.45rem;
    background: rgba(10, 14, 23, 0.55);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
  }

  .callout-item.disabled {
    opacity: 0.5;
  }

  .master-render-bar {
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: 0.85rem;
    padding: 0.85rem 1rem;
    background: rgba(16, 185, 129, 0.08);
    border: 1px solid rgba(16, 185, 129, 0.28);
    border-radius: var(--radius-sm);
  }

  .master-opts {
    display: flex;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: 0.75rem;
  }

  .opt-group {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .check-pill,
  .toggle-inline {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.78rem;
    color: var(--text-primary);
    cursor: pointer;
  }

  .check-pill {
    padding: 0.45rem 0.7rem;
    border-radius: var(--radius-sm);
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
  }

  .btn-render-master {
    background: linear-gradient(135deg, #16a34a, #059669);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.65rem 1.25rem;
    font-size: 0.86rem;
    font-weight: 700;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
  }

  .btn-render-master:disabled,
  .btn-ai-sm:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .master-success {
    padding: 0.8rem 1rem;
    border-radius: var(--radius-sm);
    background: rgba(16, 185, 129, 0.12);
    border: 1px solid rgba(16, 185, 129, 0.35);
    font-size: 0.76rem;
    color: #a7f3d0;
    display: flex;
    flex-direction: column;
    gap: 0.28rem;
  }

  .ms-head {
    font-weight: 700;
    color: #34d399;
  }

  .yt-kit-grid {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .btn-mini {
    background: rgba(255, 255, 255, 0.08);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    border-radius: var(--radius-sm);
    padding: 0.3rem 0.6rem;
    font-size: 0.74rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }

  .btn-mini.primary {
    background: rgba(34, 197, 94, 0.22);
    border-color: rgba(34, 197, 94, 0.5);
    color: #86efac;
  }

  .btn-ai-sm {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    background: linear-gradient(135deg, #6366f1, #8b5cf6);
    color: #fff;
    border: none;
    border-radius: var(--radius-sm);
    padding: 0.4rem 0.8rem;
    font-size: 0.76rem;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-copy {
    background: rgba(56, 189, 248, 0.12);
    border: 1px solid rgba(56, 189, 248, 0.35);
    color: #7dd3fc;
    border-radius: var(--radius-sm);
    padding: 0.2rem 0.55rem;
    font-size: 0.7rem;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-clear {
    background: transparent;
    border: none;
    color: #fda4af;
    font-size: 0.7rem;
    cursor: pointer;
  }

  .btn-icon {
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    border-radius: 4px;
    padding: 0.22rem 0.42rem;
    font-size: 0.72rem;
    cursor: pointer;
  }

  .btn-icon.override-active {
    border-color: #22c55e;
    background: rgba(34, 197, 94, 0.18);
  }

  .btn-icon.danger {
    color: #fda4af;
  }

  select,
  input[type='text'],
  input[type='number'],
  textarea {
    background: #0e1320;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    padding: 0.42rem 0.65rem;
    font-size: 0.8rem;
    color-scheme: dark;
    font-family: inherit;
  }

  textarea {
    resize: vertical;
    line-height: 1.45;
  }

  .spinner {
    width: 12px;
    height: 12px;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-top-color: #fff;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }
</style>
