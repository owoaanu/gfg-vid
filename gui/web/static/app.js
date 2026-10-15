/**
 * Reactive Client Application for the Video Pipeline Review Studio.
 */

let state = null;
let currentFilter = 'ALL';
let currentEpisodeId = 1;

function formatDuration(totalSeconds) {
  if (totalSeconds === undefined || totalSeconds === null || isNaN(totalSeconds)) return '00:00';
  const sec = Math.max(0, Math.round(totalSeconds));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) {
    return `${h}:${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
  }
  return `${m.toString().padStart(2, '0')}:${s.toString().padStart(2, '0')}`;
}

function formatTimecode(seconds) {
  if (isNaN(seconds)) return '00:00:00';
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = (seconds % 60).toFixed(1);
  return `${h.toString().padStart(2, '0')}:${m.toString().padStart(2, '0')}:${s.padStart(4, '0')}`;
}

async function fetchSession(epId = 1) {
  try {
    currentEpisodeId = epId;
    const res = await fetch(`/api/session?episode_id=${epId}`);
    if (!res.ok) {
      // If no session exists yet, open Ingest modal directly!
      openIngestModal();
      return;
    }
    const data = await res.json();
    
    document.getElementById('seriesName').textContent = data.series_name || 'WEBINAR SERIES';
    document.getElementById('episodeHeadline').textContent = data.title || `Episode ${data.episode_id}`;

    state = data.state;
    updateMetricsUI(data.metrics);
    syncSettingsUI(data.state);
    renderCards();
  } catch (err) {
    console.error(err);
  }
}

async function populateInputFiles() {
  try {
    const res = await fetch('/api/files');
    if (!res.ok) return;
    const data = await res.json();

    const videoSelect = document.getElementById('ingestVideoSelect');
    const vttSelect = document.getElementById('ingestVttSelect');
    videoSelect.innerHTML = '';
    vttSelect.innerHTML = '';

    (data.videos || []).forEach(v => {
      const opt = document.createElement('option');
      opt.value = `input/${v}`;
      opt.textContent = v;
      videoSelect.appendChild(opt);
    });

    (data.transcripts || []).forEach(t => {
      const opt = document.createElement('option');
      opt.value = `input/${t}`;
      opt.textContent = t;
      vttSelect.appendChild(opt);
    });
  } catch (err) {
    console.error('Failed to load files:', err);
  }
}

function updateMetricsUI(metrics) {
  document.getElementById('valOriginalDuration').textContent = formatDuration(metrics.total_duration_sec);
  document.getElementById('valTimeTrimmed').textContent = `-${formatDuration(metrics.effective_cut_sec)}`;
  document.getElementById('valFinalDuration').textContent = formatDuration(metrics.final_duration_sec);
  document.getElementById('valApprovedRatio').textContent = `${metrics.approved_cuts} / ${metrics.total_cuts}`;

  document.getElementById('countAll').textContent = metrics.total_cuts;
  document.getElementById('countTech').textContent = metrics.technical_cuts;
  document.getElementById('countSem').textContent = metrics.semantic_cuts;
}

function syncSettingsUI(sessionState) {
  const skipToggle = document.getElementById('toggleSkipAssets');
  skipToggle.checked = !sessionState.skip_asset_generation;
  updateAssetLabel(skipToggle.checked);

  const slider = document.getElementById('sliderPadding');
  const msVal = Math.round((sessionState.padding_sec || 0.25) * 1000);
  slider.value = msVal;
  document.getElementById('labelPaddingValue').textContent = `${msVal} ms`;
}

function updateAssetLabel(enabled) {
  const label = document.getElementById('labelSkipAssets');
  label.innerHTML = enabled 
    ? `Lower-Third Overlays: <strong style="color: var(--accent-emerald);">ENABLED</strong>`
    : `Lower-Third Overlays: <strong style="color: var(--accent-amber);">SKIPPED</strong>`;
}

function renderCards() {
  const container = document.getElementById('cutsContainer');
  container.innerHTML = '';

  if (!state || !state.cuts || state.cuts.length === 0) {
    container.innerHTML = '<div style="color: var(--text-muted); grid-column: 1/-1; text-align: center; padding: 3rem;">No cuts proposed for this episode. Click "+ Ingest New Episode" to analyze a video.</div>';
    return;
  }

  const filtered = state.cuts.filter(c => {
    if (currentFilter === 'ALL') return true;
    return c.category === currentFilter;
  });

  if (filtered.length === 0) {
    container.innerHTML = `<div style="color: var(--text-muted); grid-column: 1/-1; text-align: center; padding: 3rem;">No ${currentFilter.toLowerCase()} cuts found.</div>`;
    return;
  }

  filtered.forEach((cut, index) => {
    const card = document.createElement('div');
    card.className = `cut-card ${cut.approved ? 'status-cut' : 'status-keep'}`;
    card.id = `cut-card-${cut.id}`;

    const isTech = cut.category === 'TECHNICAL';
    const catClass = isTech ? 'badge-technical' : 'badge-semantic';

    card.innerHTML = `
      <div class="cut-header">
        <div style="display: flex; gap: 0.5rem; align-items: center;">
          <span class="badge-category ${catClass}">${cut.category}</span>
          ${cut.approved && (index % 2 === 1) ? '<span style="font-size: 0.68rem; background: rgba(6, 182, 212, 0.15); color: var(--accent-cyan); padding: 0.15rem 0.5rem; border-radius: 4px; font-weight: 700;">🎥 PUNCH-IN</span>' : ''}
        </div>
        <span class="duration-badge">${cut.approved ? `-${cut.duration_sec.toFixed(1)}s` : 'KEPT'}</span>
      </div>

      <div class="cut-time-range">
        <span>⏱️ ${formatTimecode(cut.start_sec)}</span>
        <span style="color: var(--text-muted);">➜</span>
        <span>${formatTimecode(cut.end_sec)}</span>
      </div>

      <div class="cut-reason">${cut.reason}</div>

      ${cut.transcript_snippet ? `
        <div class="cut-snippet">"${cut.transcript_snippet}"</div>
      ` : ''}

      <div class="cut-footer">
        <span style="font-size: 0.75rem; color: var(--text-muted); font-family: var(--font-mono);">ID #${cut.id}</span>
        <button class="cut-toggle-btn ${cut.approved ? 'btn-cutting' : 'btn-keeping'}" onclick="toggleCut(${cut.id})">
          ${cut.approved ? '✂️ EXCLUDE (CUT)' : '✅ PRESERVE (KEEP)'}
        </button>
      </div>
    `;

    container.appendChild(card);
  });
}

async function toggleCut(cutId) {
  try {
    const res = await fetch(`/api/cuts/toggle?episode_id=${currentEpisodeId}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ cut_id: cutId })
    });
    if (!res.ok) throw new Error('Failed to toggle cut');
    const data = await res.json();

    const target = state.cuts.find(c => c.id === cutId);
    if (target) {
      target.approved = data.approved;
    }

    updateMetricsUI(data.metrics);
    renderCards();
  } catch (err) {
    console.error(err);
    alert('Failed to update cut status: ' + err.message);
  }
}

async function bulkCuts(approved) {
  try {
    const res = await fetch(`/api/cuts/bulk?episode_id=${currentEpisodeId}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        category: currentFilter === 'ALL' ? null : currentFilter,
        approved: approved
      })
    });
    if (!res.ok) throw new Error('Bulk update failed');
    const data = await res.json();

    state.cuts.forEach(c => {
      if (currentFilter === 'ALL' || c.category === currentFilter) {
        c.approved = approved;
      }
    });

    updateMetricsUI(data.metrics);
    renderCards();
  } catch (err) {
    console.error(err);
    alert('Bulk action failed: ' + err.message);
  }
}

async function updateSettings(paddingSec, skipAssets) {
  try {
    const res = await fetch(`/api/settings?episode_id=${currentEpisodeId}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        padding_sec: paddingSec,
        skip_asset_generation: skipAssets
      })
    });
    if (!res.ok) throw new Error('Failed to update settings');
    const data = await res.json();
    state.padding_sec = data.settings.padding_sec;
    state.skip_asset_generation = data.settings.skip_asset_generation;
    updateMetricsUI(data.metrics);
  } catch (err) {
    console.error(err);
  }
}

async function finalizeProject() {
  const btn = document.getElementById('btnFinalize');
  btn.disabled = true;
  btn.innerHTML = '<span>⏳ Synthesizing Synchronized Video & Audio...</span>';

  const punchInEnabled = document.getElementById('togglePunchIn').checked;
  const formatSelect = document.getElementById('selectTimelineFormat');
  const chosenFormat = formatSelect ? formatSelect.value : 'kdenlive';

  try {
    const res = await fetch(`/api/finalize?episode_id=${currentEpisodeId}&punch_in=${punchInEnabled}&format=${chosenFormat}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' }
    });
    if (!res.ok) throw new Error('Failed to finalize project');
    const data = await res.json();

    const kdenliveSec = document.getElementById('modalKdenliveSection');
    const otioSec = document.getElementById('modalOtioSection');

    if (data.kdenlive_file) {
      document.getElementById('modalKdenlivePath').textContent = data.kdenlive_file;
      if (kdenliveSec) kdenliveSec.style.display = 'block';
    } else if (kdenliveSec) {
      kdenliveSec.style.display = 'none';
    }

    if (data.otio_file) {
      document.getElementById('modalOtioPath').textContent = data.otio_file;
      if (otioSec) otioSec.style.display = 'block';
    } else if (otioSec) {
      otioSec.style.display = 'none';
    }

    document.getElementById('modalYoutubePath').textContent = data.youtube_file;
    document.getElementById('successModal').classList.add('open');
    updateMetricsUI(data.metrics);
  } catch (err) {
    console.error(err);
    alert('Finalization error: ' + err.message);
  } finally {
    btn.disabled = false;
    btn.innerHTML = '<span>⚡ Generate Timeline & Assets</span>';
  }
}

function copyPath(elementId, buttonId) {
  const el = document.getElementById(elementId);
  if (!el) return;
  const text = el.textContent.trim();
  navigator.clipboard.writeText(text).then(() => {
    const btn = document.getElementById(buttonId);
    if (btn) {
      const origText = btn.textContent;
      btn.textContent = '✓ Copied!';
      btn.style.color = '#34D399';
      setTimeout(() => {
        btn.textContent = origText;
        btn.style.color = '';
      }, 2000);
    }
  }).catch(err => {
    console.error('Clipboard copy failed:', err);
  });
}

// Ingestion Logic
function openIngestModal() {
  populateInputFiles();
  document.getElementById('ingestModal').classList.add('open');
}

function closeIngestModal() {
  document.getElementById('ingestModal').classList.remove('open');
}

async function executeIngest() {
  const btn = document.getElementById('btnStartIngest');
  btn.disabled = true;
  btn.textContent = '⏳ Analyzing with Gemini AI... Please wait';

  const epId = parseInt(document.getElementById('ingestEpisodeId').value);
  const payload = {
    episode_id: epId,
    series_name: document.getElementById('ingestSeriesName').value,
    title: document.getElementById('ingestTitle').value,
    primary_speaker: document.getElementById('ingestSpeakerName').value,
    primary_speaker_title: document.getElementById('ingestSpeakerTitle').value,
    video_file: document.getElementById('ingestVideoSelect').value || 'input/episode_01.mp4',
    vtt_file: document.getElementById('ingestVttSelect').value || 'input/episode_01.vtt',
    editorial_mode: document.getElementById('ingestEditorialMode').value,
    min_silence_sec: parseFloat(document.getElementById('ingestMinSilence').value),
    force: document.getElementById('ingestForce').value === 'true'
  };

  try {
    const res = await fetch('/api/ingest', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload)
    });
    if (!res.ok) {
      const err = await res.json();
      throw new Error(err.detail || 'Ingestion failed');
    }
    const data = await res.json();

    closeIngestModal();
    fetchSession(epId);
  } catch (err) {
    console.error(err);
    alert('AI Ingestion Error: ' + err.message);
  } finally {
    btn.disabled = false;
    btn.textContent = 'Start AI Analysis';
  }
}

// Event Listeners
document.addEventListener('DOMContentLoaded', () => {
  fetchSession(1);

  // Filter buttons
  document.querySelectorAll('.filter-btn').forEach(btn => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.filter-btn').forEach(b => b.classList.remove('active'));
      btn.classList.add('active');
      currentFilter = btn.dataset.filter;
      renderCards();
    });
  });

  // Bulk actions
  document.getElementById('btnCutAll').addEventListener('click', () => bulkCuts(true));
  document.getElementById('btnKeepAll').addEventListener('click', () => bulkCuts(false));

  // Asset switch
  document.getElementById('toggleSkipAssets').addEventListener('change', (e) => {
    const enableAssets = e.target.checked;
    updateAssetLabel(enableAssets);
    updateSettings(undefined, !enableAssets);
  });

  // Punch in switch
  document.getElementById('togglePunchIn').addEventListener('change', (e) => {
    document.getElementById('labelPunchIn').textContent = e.target.checked ? 'ACTIVE' : 'DISABLED';
    renderCards();
  });

  // Padding slider
  const slider = document.getElementById('sliderPadding');
  slider.addEventListener('input', (e) => {
    const ms = parseInt(e.target.value);
    document.getElementById('labelPaddingValue').textContent = `${ms} ms`;
    updateSettings(ms / 1000.0, undefined);
  });

  // Finalize
  document.getElementById('btnFinalize').addEventListener('click', finalizeProject);
  document.getElementById('btnCloseModal').addEventListener('click', () => {
    document.getElementById('successModal').classList.remove('open');
  });

  // Ingest modal buttons
  document.getElementById('btnOpenIngestModal').addEventListener('click', openIngestModal);
  document.getElementById('btnCloseIngestModal').addEventListener('click', closeIngestModal);
  document.getElementById('btnStartIngest').addEventListener('click', executeIngest);
});
