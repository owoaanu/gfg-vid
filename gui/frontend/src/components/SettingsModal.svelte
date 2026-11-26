<script>
  import { onMount } from 'svelte';
  import { getAppSettings, saveAppSettings, pickDirectory, pickFile } from '../lib/api.js';

  export let isOpen = false;
  export let onClose = () => {};
  export let onSave = (settings) => {};

  let settings = {
    project_name: 'Video Production Studio',
    default_speaker_name: '',
    default_speaker_title: '',
    output_dir: 'output',
    default_padding_sec: 0.25,
    min_silence_sec: 1.5,
    punch_in_zoom: false,
    loudnorm: true,
    editorial_profile: 'gfg_convener_prayer',
    default_export_format: 'all',
    default_render_quality: 'draft',
    gemini_api_key: '',
    gemini_model: 'gemini-flash-latest',
    groq_api_key: '',
    branding_template_svg: 'templates/lower_third_template.svg',
    series_hashtag: '#MRG1010',
    org_logo_path: '',
    short_bg_image_path: '',
    short_bg_color: '#12601F',
    short_subtitle_style: 'static',
    short_logo_scale_pct: 100,
    short_caption_font_size: 50,
    default_intro_video_path: '',
    default_outro_image_path: '',
    default_bg_music_path: '',
    default_bg_music_volume_db: -16.0,
    default_speaker_lt_png_path: '',
    org_website_domain: 'godfirstgeneration.org'
  };

  let showApiKey = false;
  let showGroqKey = false;
  let isSaving = false;
  let saveSuccess = false;
  let errorMsg = '';
  let dialogEl;

  $: if (dialogEl) {
    if (isOpen && !dialogEl.open) {
      dialogEl.showModal();
      loadSettings();
      saveSuccess = false;
      errorMsg = '';
    } else if (!isOpen && dialogEl.open) {
      dialogEl.close();
    }
  }

  async function loadSettings() {
    try {
      const data = await getAppSettings();
      if (data) {
        settings = { ...settings, ...data };
      }
    } catch (err) {
      console.warn('Failed to fetch settings:', err);
    }
  }

  async function handleBrowseOutputDir() {
    try {
      const folder = await pickDirectory('Select Output Directory for Projects & Renders');
      if (folder) {
        settings.output_dir = folder;
      }
    } catch (err) {
      errorMsg = `Failed to pick directory: ${err.message || err}`;
    }
  }

  async function handleBrowseSvgTemplate() {
    try {
      const file = await pickFile('Select Lower Third SVG Template', ['svg']);
      if (file) {
        settings.branding_template_svg = file;
      }
    } catch (err) {
      errorMsg = `Failed to pick file: ${err.message || err}`;
    }
  }

  async function handleBrowseOrgLogo() {
    try {
      const file = await pickFile('Select Organization Logo (PNG or SVG)', ['png', 'svg', 'jpg', 'jpeg', 'webp']);
      if (file) {
        settings.org_logo_path = file;
      }
    } catch (err) {
      errorMsg = `Failed to pick logo: ${err.message || err}`;
    }
  }

  async function handleBrowseIntroVideo() {
    try {
      const file = await pickFile('Select Reusable Short Intro Video', ['mp4', 'mov', 'mkv', 'webm']);
      if (file) settings.default_intro_video_path = file;
    } catch (err) {
      errorMsg = `Failed to pick intro video: ${err.message || err}`;
    }
  }

  async function handleBrowseOutroImage() {
    try {
      const file = await pickFile('Select Reusable Static Outro Image (16:9)', ['jpg', 'jpeg', 'png', 'webp']);
      if (file) settings.default_outro_image_path = file;
    } catch (err) {
      errorMsg = `Failed to pick outro image: ${err.message || err}`;
    }
  }

  async function handleBrowseBgMusic() {
    try {
      const file = await pickFile('Select Intro / Outro Background Music Track', ['mp3', 'wav', 'm4a', 'aac', 'ogg', 'flac']);
      if (file) settings.default_bg_music_path = file;
    } catch (err) {
      errorMsg = `Failed to pick music track: ${err.message || err}`;
    }
  }

  async function handleBrowseSpeakerLtPng() {
    try {
      const file = await pickFile('Select Optional Custom Speaker Lower-Third PNG', ['png', 'svg']);
      if (file) settings.default_speaker_lt_png_path = file;
    } catch (err) {
      errorMsg = `Failed to pick lower-third PNG: ${err.message || err}`;
    }
  }

  async function handleBrowseShortBg() {
    try {
      const file = await pickFile('Select Custom 9:16 Background Image (Optional)', ['png', 'jpg', 'jpeg', 'webp', 'svg']);
      if (file) {
        settings.short_bg_image_path = file;
      }
    } catch (err) {
      errorMsg = `Failed to pick background: ${err.message || err}`;
    }
  }

  async function handleSave() {
    isSaving = true;
    errorMsg = '';
    saveSuccess = false;

    try {
      const updated = await saveAppSettings({
        ...settings,
        default_padding_sec: Number(settings.default_padding_sec),
        min_silence_sec: Number(settings.min_silence_sec)
      });
      settings = updated;
      saveSuccess = true;
      if (onSave) onSave(updated);
      setTimeout(() => {
        saveSuccess = false;
        onClose();
      }, 700);
    } catch (err) {
      errorMsg = `Failed saving settings: ${err.message || err}`;
    } finally {
      isSaving = false;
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
        <span class="header-icon">⚙️</span>
        <div>
          <h2>Desktop Studio Settings</h2>
          <p class="modal-subtitle">Configure project defaults, storage paths, and AI credentials</p>
        </div>
      </div>
      <button class="btn-close" on:click={onClose} aria-label="Close modal">✕</button>
    </div>

    {#if errorMsg}
      <div class="error-banner">
        ⚠️ {errorMsg}
      </div>
    {/if}

    {#if saveSuccess}
      <div class="success-banner">
        ✓ Settings saved successfully!
      </div>
    {/if}

    <div class="modal-body">
      <!-- Section 1: Project & Identity -->
      <div class="settings-section">
        <div class="section-title">
          <span>🏷️ Project & Series Identity</span>
        </div>
        <div class="form-grid">
          <div class="form-group full-width">
            <label for="setProjName">Project / Channel Name</label>
            <input 
              id="setProjName" 
              type="text" 
              placeholder="e.g. Tech Talk Deep Dives, Devotional Series, Podcast" 
              bind:value={settings.project_name} 
            />
            <span class="field-hint">Used as the default series tag across all ingested episodes and project exports.</span>
          </div>

          <div class="form-group">
            <label for="setDefaultSpeaker">Default Speaker Name</label>
            <input 
              id="setDefaultSpeaker" 
              type="text" 
              placeholder="e.g. Dr. Jane Doe" 
              bind:value={settings.default_speaker_name} 
            />
          </div>

          <div class="form-group">
            <label for="setDefaultSpeakerTitle">Default Speaker Title / Subtitle</label>
            <input 
              id="setDefaultSpeakerTitle" 
              type="text" 
              placeholder="e.g. Lead Researcher, Author" 
              bind:value={settings.default_speaker_title} 
            />
          </div>
        </div>
      </div>

      <!-- Section 2: Storage & Asset Paths -->
      <div class="settings-section">
        <div class="section-title">
          <span>📁 Storage Paths & Assets</span>
        </div>
        <div class="form-grid">
          <div class="form-group full-width">
            <label for="setOutputDir">Output & Export Directory</label>
            <div class="input-with-button">
              <input 
                id="setOutputDir" 
                type="text" 
                placeholder="output" 
                bind:value={settings.output_dir} 
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseOutputDir}>
                📁 Browse...
              </button>
            </div>
            <span class="field-hint">Target directory where team bundles (.zip), timelines (.fcpxml), and rendered videos are placed.</span>
          </div>

          <div class="form-group full-width">
            <label for="setBrandingSvg">Branding Lower Third SVG Template</label>
            <div class="input-with-button">
              <input 
                id="setBrandingSvg" 
                type="text" 
                placeholder="templates/lower_third_template.svg" 
                bind:value={settings.branding_template_svg} 
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseSvgTemplate}>
                📂 Browse...
              </button>
            </div>
          </div>

          <div class="form-group">
            <label for="setSeriesHashtag">Shorts Series Hashtag</label>
            <input
              id="setSeriesHashtag"
              type="text"
              placeholder="#MRG1010"
              bind:value={settings.series_hashtag}
            />
            <span class="field-hint">Displayed at top of Branded Short Cards (e.g. #MRG1010 - EPISODE 4).</span>
          </div>

          <div class="form-group">
            <label for="setShortBgColor">Shorts Brand Primary Color</label>
            <div class="input-with-button">
              <input
                id="setShortBgColor"
                type="text"
                placeholder="#12601F"
                bind:value={settings.short_bg_color}
                class="font-mono"
              />
              <input
                type="color"
                bind:value={settings.short_bg_color}
                style="width: 44px; height: 38px; padding: 2px; cursor: pointer;"
                title="Pick brand color"
              />
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setOrgLogo">Organization Logo (PNG / SVG for Branded Shorts)</label>
            <div class="input-with-button">
              <input
                id="setOrgLogo"
                type="text"
                placeholder="Optional — leave blank to use crisp org wordmark"
                bind:value={settings.org_logo_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseOrgLogo}>
                🖼️ Browse...
              </button>
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setShortBgImg">Custom 9:16 Short Background Image (Optional)</label>
            <div class="input-with-button">
              <input
                id="setShortBgImg"
                type="text"
                placeholder="Optional — leave blank for built-in forest-green wave pattern"
                bind:value={settings.short_bg_image_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseShortBg}>
                🖼️ Browse...
              </button>
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setShortSubStyle">Default Shorts Subtitle Style</label>
            <select id="setShortSubStyle" bind:value={settings.short_subtitle_style}>
              <option value="static">Clean Static Black Lines (Centered in White Box)</option>
              <option value="highlight">Active-Word Highlight in Brand Green (Karaoke)</option>
            </select>
          </div>
        </div>
      </div>

      <!-- Section 2B: Reusable All-In-One Finishing Assets (Intro / Outro / Music / Lower-Third) -->
      <div class="settings-section">
        <div class="section-title">
          <span>🎬 Reusable Finishing Assets (Kdenlive Replacement)</span>
        </div>
        <div class="form-grid">
          <div class="form-group">
            <label for="setOrgDomain">Organization Website Domain</label>
            <input
              id="setOrgDomain"
              type="text"
              placeholder="godfirstgeneration.org"
              bind:value={settings.org_website_domain}
            />
            <span class="field-hint">Used by Gemini to auto-suggest centered link banners & YouTube descriptions.</span>
          </div>

          <div class="form-group">
            <label for="setMusicVol">BG Music Level ({settings.default_bg_music_volume_db} dB)</label>
            <input
              id="setMusicVol"
              type="number"
              step="1"
              min="-32"
              max="-4"
              bind:value={settings.default_bg_music_volume_db}
            />
            <span class="field-hint">Default -16 dB (fades in on Intro/Thumbnail, fades out under opening prayer, returns on Outro).</span>
          </div>

          <div class="form-group full-width">
            <label for="setIntroVideo">Default Short Intro Video (.mp4 / .mov)</label>
            <div class="input-with-button">
              <input
                id="setIntroVideo"
                type="text"
                placeholder="Optional — plays first before the Episode Thumbnail"
                bind:value={settings.default_intro_video_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseIntroVideo}>
                🎬 Browse...
              </button>
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setOutroImage">Default Static Outro Card Image (16:9 .jpg / .png)</label>
            <div class="input-with-button">
              <input
                id="setOutroImage"
                type="text"
                placeholder="Optional — held for 6s after Convener's closing prayer"
                bind:value={settings.default_outro_image_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseOutroImage}>
                🖼️ Browse...
              </button>
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setBgMusic">Default Intro / Outro Background Music (.mp3 / .wav / .m4a)</label>
            <div class="input-with-button">
              <input
                id="setBgMusic"
                type="text"
                placeholder="Optional — automatically fades in/out over Intro, Thumbnail, and Outro"
                bind:value={settings.default_bg_music_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseBgMusic}>
                🎵 Browse...
              </button>
            </div>
          </div>

          <div class="form-group full-width">
            <label for="setSpeakerLtPng">Optional Custom Speaker Lower-Third PNG (Leave blank for built-in GFG gold & green template)</label>
            <div class="input-with-button">
              <input
                id="setSpeakerLtPng"
                type="text"
                placeholder="Optional transparent PNG — leave blank to auto-generate GFG Lower-Third"
                bind:value={settings.default_speaker_lt_png_path}
              />
              <button type="button" class="btn-input-addon" on:click={handleBrowseSpeakerLtPng}>
                🖼️ Browse...
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- Section 3: Editorial & Cut Defaults -->
      <div class="settings-section">
        <div class="section-title">
          <span>✂️ Editorial Trimming Defaults</span>
        </div>
        <div class="form-grid">
          <div class="form-group">
            <label for="setDefaultPadding">Cut Safety Padding ({settings.default_padding_sec}s)</label>
            <input 
              id="setDefaultPadding" 
              type="number" 
              step="0.05" 
              min="0.0" 
              max="1.0" 
              bind:value={settings.default_padding_sec} 
            />
            <span class="field-hint">Audio buffer around cuts to prevent clipped syllables.</span>
          </div>

          <div class="form-group">
            <label for="setMinSilence">Silence Detection Threshold ({settings.min_silence_sec}s)</label>
            <input 
              id="setMinSilence" 
              type="number" 
              step="0.1" 
              min="0.5" 
              max="5.0" 
              bind:value={settings.min_silence_sec} 
            />
            <span class="field-hint">Minimum silence duration to trigger a proposed cut.</span>
          </div>

          <div class="form-group full-width">
            <label for="setEditorialProfile">Editorial Boundary Profile</label>
            <select id="setEditorialProfile" bind:value={settings.editorial_profile}>
              <option value="gfg_convener_prayer">GFG Convener Prayer-to-Prayer (Start at Convener's Opening Prayer → End after Closing Prayer "Amen")</option>
              <option value="general_webinar">General Webinar / Podcast (Trim pre-show/post-show dead air only)</option>
            </select>
            <span class="field-hint">Automatically trims moderator intros, chat roll-calls, screen-share setup, and post-prayer announcements while protecting intentional teaching repetition and prayers.</span>
          </div>

          <div class="form-group full-width check-group">
            <label class="toggle-checkbox" for="setPunchInCheck">
              <input id="setPunchInCheck" type="checkbox" bind:checked={settings.punch_in_zoom} />
              <div>
                <span class="check-title">Default to Alternating 112% Punch-In Zoom Cuts</span>
                <p class="check-desc">Automatically enables Descript-style camera zoom switches on consecutive jump cuts.</p>
              </div>
            </label>
          </div>

          <div class="form-group full-width check-group">
            <label class="toggle-checkbox" for="setLoudnormCheck">
              <input id="setLoudnormCheck" type="checkbox" bind:checked={settings.loudnorm} />
              <div>
                <span class="check-title">Broadcast Audio Leveling (EBU R128 / -14 LUFS)</span>
                <p class="check-desc">Normalizes speaker volume to YouTube/podcast loudness standards during direct MP4 renders.</p>
              </div>
            </label>
          </div>
        </div>
      </div>

      <!-- Section 4: Export Defaults -->
      <div class="settings-section">
        <div class="section-title">
          <span>📦 Export & Delivery Defaults</span>
        </div>
        <div class="form-grid">
          <div class="form-group">
            <label for="setDefaultFormat">Default Package Format</label>
            <select id="setDefaultFormat" bind:value={settings.default_export_format}>
              <option value="all">All Formats (.fcpxml + .kdenlive + .otio)</option>
              <option value="fcpxml">Apple Final Cut Pro XML (.fcpxml - DaVinci / Premiere)</option>
              <option value="kdenlive">Native Kdenlive (.kdenlive MLT XML)</option>
              <option value="otio">OpenTimelineIO (.otio)</option>
              <option value="both">Kdenlive & OTIO (.kdenlive and .otio)</option>
            </select>
          </div>

          <div class="form-group">
            <label for="setDefaultQuality">Default Render Quality</label>
            <select id="setDefaultQuality" bind:value={settings.default_render_quality}>
              <option value="draft">Fast Draft (Ultrafast preset)</option>
              <option value="high">High Quality (Medium preset, CRF 20)</option>
            </select>
          </div>
        </div>
      </div>

      <!-- Section 5: AI Engine & API Key -->
      <div class="settings-section">
        <div class="section-title">
          <span>🤖 AI Analysis Engine</span>
        </div>
        <div class="form-grid">
          <div class="form-group full-width">
            <label for="setApiKey">Google Gemini API Key</label>
            <div class="input-with-button">
              <input 
                id="setApiKey" 
                type={showApiKey ? 'text' : 'password'} 
                placeholder="AIzaSy..." 
                bind:value={settings.gemini_api_key} 
                class="font-mono"
              />
              <button 
                type="button" 
                class="btn-input-addon" 
                on:click={() => showApiKey = !showApiKey}
                title={showApiKey ? 'Hide Key' : 'Show Key'}
              >
                {showApiKey ? '🙈 Hide' : '👁️ Show'}
              </button>
            </div>
            <span class="field-hint">
              Required for smart semantic editorial cuts, chapters, and short-form highlight selection. Stored locally on your machine.
            </span>
          </div>

          <div class="form-group full-width">
            <label for="setGeminiModel">Gemini Model (Default: Latest Flash)</label>
            <input
              id="setGeminiModel"
              type="text"
              placeholder="gemini-flash-latest"
              bind:value={settings.gemini_model}
              class="font-mono"
            />
            <span class="field-hint">
              Defaults to <code>gemini-flash-latest</code> with automatic fallback to <code>gemini-3.8-flash</code> / <code>gemini-3.7-flash</code> on high demand.
            </span>
          </div>

          <div class="form-group full-width">
            <label for="setGroqKey">Groq API Key (Free Whisper Large v3 Turbo Auto-Transcription)</label>
            <div class="input-with-button">
              <input 
                id="setGroqKey" 
                type={showGroqKey ? 'text' : 'password'} 
                placeholder="gsk_..." 
                bind:value={settings.groq_api_key} 
                class="font-mono"
              />
              <button 
                type="button" 
                class="btn-input-addon" 
                on:click={() => showGroqKey = !showGroqKey}
                title={showGroqKey ? 'Hide Key' : 'Show Key'}
              >
                {showGroqKey ? '🙈 Hide' : '👁️ Show'}
              </button>
            </div>
            <span class="field-hint">
              Free at console.groq.com ($0, no GPU needed). Enables drop-in .mp4 ingestion with zero manual .vtt file — auto-falls back from whisper-large-v3-turbo to whisper-large-v3 if hourly limits are hit.
            </span>
          </div>
        </div>
      </div>
    </div>

    <div class="modal-footer">
      <button class="btn btn-secondary" on:click={onClose} disabled={isSaving}>Cancel</button>
      <button class="btn btn-primary" on:click={handleSave} disabled={isSaving}>
        {#if isSaving}
          <span class="spinner"></span> Saving Settings...
        {:else}
          💾 Save Settings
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
    max-width: 680px;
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
    background: transparent;
    color: var(--text-muted);
    font-size: 1.1rem;
    padding: 0.25rem;
    cursor: pointer;
    border: none;
    border-radius: var(--radius-sm);
  }

  .btn-close:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.05);
  }

  .error-banner {
    background: rgba(239, 68, 68, 0.15);
    border-left: 4px solid var(--color-danger);
    padding: 0.75rem 1.25rem;
    color: #fca5a5;
    font-size: 0.85rem;
  }

  .success-banner {
    background: rgba(16, 185, 129, 0.15);
    border-left: 4px solid var(--accent-emerald);
    padding: 0.75rem 1.25rem;
    color: #6ee7b7;
    font-size: 0.85rem;
  }

  .modal-body {
    padding: 1.5rem;
    max-height: 72vh;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 1.5rem;
  }

  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
    padding-bottom: 1.25rem;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
  }

  .settings-section:last-child {
    border-bottom: none;
    padding-bottom: 0;
  }

  .section-title {
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--accent-cyan);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  .form-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    flex: 1;
    min-width: 220px;
  }

  .full-width {
    flex: 100%;
  }

  label {
    font-size: 0.78rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .field-hint {
    font-size: 0.72rem;
    color: var(--text-muted);
    line-height: 1.35;
  }

  input[type="text"],
  input[type="password"],
  input[type="number"] {
    background: #0E1320;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.6rem 0.85rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.88rem;
    outline: none;
    transition: all 0.2s ease;
    color-scheme: dark;
  }

  select {
    appearance: none;
    -webkit-appearance: none;
    -moz-appearance: none;
    background-color: #0E1320;
    background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 24 24' fill='none' stroke='%2394A3B8' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'%3E%3Cpolyline points='6 9 12 15 18 9'%3E%3C/polyline%3E%3C/svg%3E");
    background-repeat: no-repeat;
    background-position: right 0.85rem center;
    background-size: 1rem;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.6rem 2.5rem 0.6rem 0.85rem;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 0.88rem;
    outline: none;
    cursor: pointer;
    color-scheme: dark;
    transition: all 0.2s ease;
  }

  select option {
    background-color: #0E1320;
    color: #F8FAFC;
  }

  input:focus,
  select:focus {
    border-color: var(--accent-primary);
    box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.2);
  }

  .input-with-button {
    display: flex;
    gap: 0.5rem;
  }

  .input-with-button input {
    flex: 1;
  }

  .btn-input-addon {
    background: rgba(99, 102, 241, 0.15);
    border: 1px solid rgba(99, 102, 241, 0.35);
    color: var(--accent-primary);
    border-radius: var(--radius-md);
    padding: 0.5rem 0.85rem;
    font-size: 0.8rem;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
    transition: all 0.2s ease;
  }

  .btn-input-addon:hover {
    background: var(--accent-primary);
    color: white;
  }

  .toggle-checkbox {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    cursor: pointer;
    padding: 0.5rem 0;
  }

  .toggle-checkbox input[type="checkbox"] {
    margin-top: 0.2rem;
    width: 1.1rem;
    height: 1.1rem;
    accent-color: var(--accent-primary);
  }

  .check-title {
    font-size: 0.85rem;
    font-weight: 600;
    color: var(--text-primary);
  }

  .check-desc {
    font-size: 0.74rem;
    color: var(--text-muted);
    margin-top: 0.1rem;
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 0.75rem;
    padding: 1rem 1.5rem;
    border-top: 1px solid var(--border-subtle);
    background: rgba(17, 24, 39, 0.95);
  }

  .btn {
    padding: 0.55rem 1.15rem;
    font-size: 0.85rem;
    font-weight: 600;
    border-radius: var(--radius-md);
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    border: none;
    transition: all 0.2s ease;
  }

  .btn-secondary {
    background: rgba(255, 255, 255, 0.05);
    color: var(--text-secondary);
    border: 1px solid var(--border-subtle);
  }

  .btn-secondary:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
  }

  .btn-primary {
    background: var(--accent-primary);
    color: white;
  }

  .btn-primary:hover:not(:disabled) {
    background: var(--accent-primary-hover);
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .spinner {
    display: inline-block;
    width: 0.85rem;
    height: 0.85rem;
    border: 2px solid rgba(255, 255, 255, 0.3);
    border-radius: 50%;
    border-top-color: white;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
