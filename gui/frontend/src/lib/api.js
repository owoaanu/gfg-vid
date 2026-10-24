// Unified API Client for GFG Video Pipeline Studio
// Bridges transparently between native Tauri v2 IPC and standard HTTP fetch

export function isTauri() {
  return typeof window !== 'undefined' && Boolean(window.__TAURI__?.core?.invoke);
}

export async function invokeTauri(cmd, args = {}) {
  return window.__TAURI__.core.invoke(cmd, args);
}

export async function listEpisodes() {
  if (isTauri()) {
    const list = await invokeTauri('list_episodes');
    return { episodes: list };
  }
  const res = await fetch('/api/episodes');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function getSession(episodeId) {
  if (isTauri()) {
    return invokeTauri('get_session', { episodeId: Number(episodeId) });
  }
  const res = await fetch(`/api/session?episode_id=${episodeId}`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function listInputFiles() {
  if (isTauri()) {
    return invokeTauri('list_input_files');
  }
  const res = await fetch('/api/files');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function uploadFile(file) {
  if (isTauri()) {
    const arrayBuffer = await file.arrayBuffer();
    const data = Array.from(new Uint8Array(arrayBuffer));
    return invokeTauri('save_uploaded_file', {
      filename: file.name,
      data
    });
  }

  const formData = new FormData();
  formData.append('file', file);
  const res = await fetch('/api/upload', {
    method: 'POST',
    body: formData
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.detail || `Upload failed with HTTP ${res.status}`);
  }
  return res.json();
}

export async function ingestEpisode(payload) {
  if (isTauri()) {
    return invokeTauri('ingest_episode', { payload });
  }
  const res = await fetch('/api/ingest', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload)
  });
  if (!res.ok) {
    const err = await res.json().catch(() => ({}));
    throw new Error(err.detail || `Ingestion failed with HTTP ${res.status}`);
  }
  return res.json();
}

export async function toggleCut(episodeId, cutId, approved) {
  if (isTauri()) {
    const res = await invokeTauri('toggle_cut', {
      episodeId: Number(episodeId),
      cutId: Number(cutId),
      approved
    });
    return { approved: res };
  }
  const res = await fetch(`/api/cuts/toggle?episode_id=${episodeId}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ cut_id: cutId, approved })
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function bulkToggle(episodeId, category, approved) {
  if (isTauri()) {
    await invokeTauri('bulk_toggle', {
      episodeId: Number(episodeId),
      category: category ? category.toUpperCase() : null,
      approved
    });
    return { status: 'success' };
  }
  const res = await fetch(`/api/cuts/bulk?episode_id=${episodeId}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ category, approved })
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function addCustomCut(episodeId, cutData) {
  if (isTauri()) {
    return invokeTauri('add_custom_cut', {
      episodeId: Number(episodeId),
      startSec: cutData.start_sec,
      endSec: cutData.end_sec,
      reason: cutData.reason,
      transcriptSnippet: cutData.transcript_snippet,
      approved: cutData.approved
    });
  }
  const res = await fetch(`/api/cuts/add?episode_id=${episodeId}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(cutData)
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function deleteCut(episodeId, cutId) {
  if (isTauri()) {
    await invokeTauri('delete_cut', {
      episodeId: Number(episodeId),
      cutId: Number(cutId)
    });
    return { status: 'success' };
  }
  const res = await fetch(`/api/cuts/delete?episode_id=${episodeId}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ cut_id: cutId })
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function updateSettings(episodeId, paddingSec, skipAssets) {
  if (isTauri()) {
    const metrics = await invokeTauri('update_settings', {
      episodeId: Number(episodeId),
      paddingSec,
      skipAssets
    });
    return { status: 'success', metrics };
  }
  const res = await fetch(`/api/settings?episode_id=${episodeId}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ padding_sec: paddingSec, skip_assets: skipAssets })
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function finalizeProject(episodeId, format, bundleMode, fps) {
  if (isTauri()) {
    return invokeTauri('finalize_project', {
      episodeId: Number(episodeId),
      format,
      bundleMode,
      fps: fps ? Number(fps) : null
    });
  }
  let url = `/api/finalize?episode_id=${episodeId}`;
  if (format) url += `&format=${format}`;
  if (bundleMode) url += `&bundle_mode=${bundleMode}`;
  if (fps) url += `&fps=${fps}`;
  const res = await fetch(url, { method: 'POST' });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export async function renderMp4(episodeId, quality) {
  if (isTauri()) {
    const path = await invokeTauri('render_mp4', {
      episodeId: Number(episodeId),
      quality
    });
    return { status: 'success', output_path: path };
  }
  const res = await fetch(`/api/render?episode_id=${episodeId}&quality=${quality}`, {
    method: 'POST'
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return res.json();
}

export function getVideoStreamUrl(episodeId, mediaPath) {
  if (isTauri() && mediaPath && window.__TAURI__?.core?.convertFileSrc) {
    try {
      return window.__TAURI__.core.convertFileSrc(mediaPath);
    } catch {
      return `/api/video/stream/${episodeId}`;
    }
  }
  return `/api/video/stream/${episodeId}`;
}
