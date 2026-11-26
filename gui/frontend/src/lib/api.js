// Native Tauri IPC Client for GFG Video Pipeline Studio
// Zero dependency on legacy FastAPI routes - 100% native Rust integration

export function getTauriInvoke() {
  if (typeof window === 'undefined') return null;
  if (window.__TAURI__?.core?.invoke) return window.__TAURI__.core.invoke;
  if (window.__TAURI__?.invoke) return window.__TAURI__.invoke;
  if (window.__TAURI_INTERNALS__?.invoke) return window.__TAURI_INTERNALS__.invoke;
  return null;
}

export function isTauri() {
  return Boolean(getTauriInvoke());
}

/**
 * Log message directly to the terminal where `cargo run` is running
 */
export async function logToTerminal(level, message, context = null) {
  const invoke = getTauriInvoke();
  if (invoke) {
    try {
      await invoke('log_client', {
        level: String(level || 'info'),
        message: typeof message === 'object' ? JSON.stringify(message, null, 2) : String(message),
        context: context ? String(context) : null,
      });
      return;
    } catch (e) {
      // Fallback to console if IPC fails
      console.error('[TerminalLog IPC Failure]', e);
    }
  }
  console.log(`[${level.toUpperCase()}] ${context ? `[${context}] ` : ''}${message}`);
}

/**
 * Execute native Tauri IPC command with automated terminal error logging
 */
export async function invokeTauri(cmd, args = {}) {
  const invoke = getTauriInvoke();
  if (!invoke) {
    const errorMsg = `Tauri IPC not detected! Cannot invoke command: ${cmd}`;
    console.error(errorMsg);
    throw new Error(errorMsg);
  }

  try {
    return await invoke(cmd, args);
  } catch (err) {
    const errMsg = typeof err === 'string' ? err : (err?.message || JSON.stringify(err));
    await logToTerminal('ERROR', `Command '${cmd}' failed: ${errMsg}`, 'TAURI_IPC');
    throw new Error(errMsg);
  }
}

// ---------------------------------------------------------------------------
// Native API Methods
// ---------------------------------------------------------------------------

export async function listEpisodes() {
  await logToTerminal('INFO', 'Listing episodes from state storage', 'EPISODES');
  const list = await invokeTauri('list_episodes');
  return { episodes: list };
}

export async function getSession(episodeId) {
  const id = Number(episodeId);
  if (isNaN(id) || id < 0) {
    throw new Error(`Invalid episode ID: ${episodeId}`);
  }
  await logToTerminal('INFO', `Loading session for episode #${id}`, 'SESSION');
  return invokeTauri('get_session', { episodeId: id });
}

export async function listInputFiles() {
  return invokeTauri('list_input_files');
}

export async function pickFile(title, filterExt = []) {
  await logToTerminal('INFO', `Opening native file picker: "${title}" [${filterExt.join(', ')}]`, 'FILE_PICKER');
  const path = await invokeTauri('pick_file', {
    title,
    filterExt
  });
  if (path) {
    await logToTerminal('INFO', `User selected native path: ${path}`, 'FILE_PICKER');
  }
  return path;
}

export async function uploadFile(file) {
  await logToTerminal('INFO', `Reading and transferring file: ${file.name} (${file.size} bytes)`, 'UPLOAD');
  
  try {
    const arrayBuffer = await file.arrayBuffer();
    const data = Array.from(new Uint8Array(arrayBuffer));
    
    const result = await invokeTauri('save_uploaded_file', {
      filename: file.name,
      data
    });
    
    await logToTerminal('INFO', `File saved natively at: ${result.filepath}`, 'UPLOAD');
    return result;
  } catch (err) {
    await logToTerminal('ERROR', `Failed transferring file ${file.name}: ${err.message || err}`, 'UPLOAD');
    throw err;
  }
}

export async function ingestEpisode(payload) {
  await logToTerminal('INFO', `Starting ingestion for Episode #${payload.episode_id} ("${payload.title}")`, 'INGEST');
  return invokeTauri('ingest_episode', { payload });
}

export async function toggleCut(episodeId, cutId, approved) {
  const res = await invokeTauri('toggle_cut', {
    episodeId: Number(episodeId),
    cutId: Number(cutId),
    approved
  });
  return { approved: res.approved, metrics: res.metrics };
}

export async function bulkToggle(episodeId, category, approved) {
  const metrics = await invokeTauri('bulk_toggle', {
    episodeId: Number(episodeId),
    category: category ? category.toUpperCase() : null,
    approved
  });
  return { status: 'success', metrics };
}

export async function addCustomCut(episodeId, cutData) {
  return invokeTauri('add_custom_cut', {
    episodeId: Number(episodeId),
    startSec: Number(cutData.start_sec),
    endSec: Number(cutData.end_sec),
    reason: String(cutData.reason || 'Manual custom cut'),
    transcriptSnippet: String(cutData.transcript_snippet || ''),
    approved: cutData.approved !== undefined ? Boolean(cutData.approved) : true
  });
}

export async function deleteCut(episodeId, cutId) {
  const metrics = await invokeTauri('delete_cut', {
    episodeId: Number(episodeId),
    cutId: Number(cutId)
  });
  return { status: 'success', metrics };
}

export async function updateSettings(episodeId, paddingSec, skipAssets) {
  const metrics = await invokeTauri('update_settings', {
    episodeId: Number(episodeId),
    paddingSec,
    skipAssets
  });
  return { status: 'success', metrics };
}

export async function finalizeProject(episodeId, format, bundleMode, fps) {
  await logToTerminal('INFO', `Finalizing project for episode #${episodeId} (format: ${format}, bundle: ${bundleMode})`, 'FINALIZE');
  return invokeTauri('finalize_project', {
    episodeId: Number(episodeId),
    format,
    bundleMode,
    fps: fps ? Number(fps) : null
  });
}

export async function renderMp4(episodeId, quality, options = {}) {
  await logToTerminal('INFO', `Starting native FFmpeg render for episode #${episodeId} (quality: ${quality})`, 'RENDER');
  const res = await invokeTauri('render_mp4', {
    episodeId: Number(episodeId),
    quality,
    loudnorm: options.loudnorm !== undefined ? Boolean(options.loudnorm) : null,
    punchInZoom: options.punchInZoom !== undefined ? Boolean(options.punchInZoom) : null,
    burnSubtitles: options.burnSubtitles !== undefined ? Boolean(options.burnSubtitles) : null,
  });
  return { status: 'success', ...res };
}

export async function getWaveform(episodeId) {
  return invokeTauri('get_waveform', { episodeId: Number(episodeId) });
}

export async function generateShorts(episodeId, count = 5, options = {}) {
  await logToTerminal('INFO', `Detecting ${count} GFG short-form highlights for episode #${episodeId}`, 'SHORTS');
  return invokeTauri('generate_shorts', {
    episodeId: Number(episodeId),
    count: Number(count),
    bigIdea: options.bigIdea ? String(options.bigIdea).trim() : null,
    actionFocus: options.actionFocus ? String(options.actionFocus).trim() : null,
  });
}

export async function saveShorts(episodeId, shorts) {
  return invokeTauri('save_shorts', {
    episodeId: Number(episodeId),
    shorts,
  });
}

export async function getShortCaptions(episodeId, clipId, tightPacing = true) {
  return invokeTauri('get_short_captions', {
    episodeId: Number(episodeId),
    clipId: Number(clipId),
    tightPacing: Boolean(tightPacing),
  });
}

export async function saveShortCaptions(episodeId, clipId, captions) {
  return invokeTauri('save_short_captions', {
    episodeId: Number(episodeId),
    clipId: Number(clipId),
    captions: captions && captions.length > 0 ? captions : null,
  });
}

export async function mapEditedToSource(episodeId, editedSec) {
  return invokeTauri('map_edited_to_source', {
    episodeId: Number(episodeId),
    editedSec: Number(editedSec),
  });
}

export async function extractPreviewFrame(episodeId, timestampSec = null) {
  return invokeTauri('extract_preview_frame', {
    episodeId: Number(episodeId),
    timestampSec: timestampSec !== null && timestampSec !== undefined ? Number(timestampSec) : null,
  });
}

export async function saveShortCrop(episodeId, crop) {
  return invokeTauri('save_short_crop', {
    episodeId: Number(episodeId),
    crop: crop || null,
  });
}

export async function readImageDataUrl(path) {
  return invokeTauri('read_image_data_url', { path: String(path) });
}

export async function listSystemFonts() {
  return invokeTauri('list_system_fonts');
}

export async function renderShorts(episodeId, options = {}) {
  await logToTerminal('INFO', `Batch rendering selected Shorts for episode #${episodeId} (layout: ${options.layout || 'branded_card'})`, 'SHORTS');
  return invokeTauri('render_shorts', {
    episodeId: Number(episodeId),
    layout: options.layout || 'branded_card',
    burnCaptions: options.burnCaptions !== undefined ? Boolean(options.burnCaptions) : true,
    subtitleStyle: options.subtitleStyle || 'static',
    loudnorm: options.loudnorm !== undefined ? Boolean(options.loudnorm) : true,
    tightPacing: options.tightPacing !== undefined ? Boolean(options.tightPacing) : true,
    punchInZoom: options.punchInZoom !== undefined ? Boolean(options.punchInZoom) : true,
    crop: options.crop || null,
    seriesHashtag: options.seriesHashtag || null,
    cardTitle: options.cardTitle || null,
    orgName: options.orgName || null,
    logoPath: options.logoPath || null,
    bgImagePath: options.bgImagePath || null,
    bgColor: options.bgColor || null,
    logoScalePct: options.logoScalePct !== undefined ? Number(options.logoScalePct) : null,
    captionFontSize: options.captionFontSize !== undefined ? Number(options.captionFontSize) : null,
    tagStyle: options.tagStyle || null,
    titleStyle: options.titleStyle || null,
    captionStyle: options.captionStyle || null,
  });
}

export async function saveFinishingConfig(episodeId, finishing) {
  return invokeTauri('save_finishing_config', {
    episodeId: Number(episodeId),
    finishing,
  });
}

export async function detectCallouts(episodeId) {
  await logToTerminal('INFO', `Auto-detecting on-screen link/resource callouts for episode #${episodeId}`, 'FINISHING');
  return invokeTauri('detect_callouts', {
    episodeId: Number(episodeId),
  });
}

export async function generateYoutubeKit(episodeId) {
  await logToTerminal('INFO', `Generating YouTube Title, Description & Tags for episode #${episodeId}`, 'FINISHING');
  return invokeTauri('generate_youtube_kit', {
    episodeId: Number(episodeId),
  });
}

export async function renderMasterEpisode(episodeId, options = {}) {
  await logToTerminal('INFO', `Starting Complete YouTube Master render for episode #${episodeId} (${options.quality || 'youtube_1440p'})`, 'MASTER');
  return invokeTauri('render_master_episode', {
    episodeId: Number(episodeId),
    quality: options.quality || 'youtube_1440p',
    loudnorm: options.loudnorm !== undefined ? Boolean(options.loudnorm) : true,
    punchInZoom: options.punchInZoom !== undefined ? Boolean(options.punchInZoom) : false,
    burnSubtitles: options.burnSubtitles !== undefined ? Boolean(options.burnSubtitles) : false,
  });
}

export async function renderMasterPreview(episodeId, options = {}) {
  await logToTerminal('INFO', `Rendering fast ~15s Finishing Preview sample for episode #${episodeId}`, 'MASTER');
  return invokeTauri('render_master_preview', {
    episodeId: Number(episodeId),
    loudnorm: options.loudnorm !== undefined ? Boolean(options.loudnorm) : true,
    punchInZoom: options.punchInZoom !== undefined ? Boolean(options.punchInZoom) : false,
  });
}

export async function listenTauriEvent(eventName, handler) {
  if (typeof window === 'undefined') return () => {};
  const listen = window.__TAURI__?.event?.listen;
  if (!listen) return () => {};
  try {
    return await listen(eventName, (event) => handler(event.payload));
  } catch (err) {
    console.warn(`Failed to listen to Tauri event '${eventName}':`, err);
    return () => {};
  }
}

let cachedStreamPort = 0;

export async function getStreamPort() {
  if (cachedStreamPort > 0) return cachedStreamPort;
  try {
    const port = await invokeTauri('get_stream_port');
    if (port && port > 0) {
      cachedStreamPort = port;
      await logToTerminal('INFO', `Native media streaming server active on 127.0.0.1:${port}`, 'STREAM');
      return port;
    }
  } catch (err) {
    console.warn('Failed to query native stream port:', err);
  }
  return 0;
}

export function getStreamPortSync() {
  return cachedStreamPort;
}

export async function getVideoStreamUrl(episodeId, mediaPath) {
  if (!mediaPath) return '';

  const port = await getStreamPort();
  if (port > 0) {
    return `http://127.0.0.1:${port}/stream?path=${encodeURIComponent(mediaPath)}`;
  }

  // Tauri convertFileSrc fallback
  if (typeof window !== 'undefined') {
    if (window.__TAURI__?.core?.convertFileSrc) {
      try {
        return window.__TAURI__.core.convertFileSrc(mediaPath);
      } catch (e) {
        console.warn('convertFileSrc failed, falling back to asset URL:', e);
      }
    }
    if (window.__TAURI_INTERNALS__?.convertFileSrc) {
      try {
        return window.__TAURI_INTERNALS__.convertFileSrc(mediaPath);
      } catch (e) {
        console.warn('internal convertFileSrc failed:', e);
      }
    }
  }

  // Fallback to asset protocol directly
  const cleanPath = mediaPath.startsWith('/') ? mediaPath : `/${mediaPath}`;
  return `asset://localhost${cleanPath}`;
}

export async function getAppSettings() {
  await logToTerminal('INFO', 'Loading app settings', 'SETTINGS');
  return invokeTauri('get_app_settings');
}

export async function saveAppSettings(settings) {
  await logToTerminal('INFO', 'Saving app settings', 'SETTINGS');
  return invokeTauri('save_app_settings', { settings });
}

export async function pickDirectory(title = 'Select Output Directory') {
  await logToTerminal('INFO', `Opening native folder picker: "${title}"`, 'FOLDER_PICKER');
  const path = await invokeTauri('pick_directory', { title });
  if (path) {
    await logToTerminal('INFO', `User selected native folder: ${path}`, 'FOLDER_PICKER');
  }
  return path;
}

export async function checkSystemHealth() {
  return invokeTauri('check_system_health');
}
