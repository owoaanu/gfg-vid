# GFG Video Pipeline Studio (Rust + Tauri v2 + Svelte 5)

A **standalone, local-first desktop studio and headless CLI** built in pure Rust for automating spoken-word, webinar, and podcast post-production:

**Drop-in `.mp4` → Auto-Transcription (\$0 Groq Whisper) → Hybrid Acoustic + Gemini Cut Review → Direct MP4 / Multi-NLE Export → Post-Cut Short-Form Studio (9:16 Vertical Clips).**

---

## Key Capabilities

- **Drop-In `.mp4` Ingestion (Optional `.vtt`):**
  - Drop in any raw `.mp4`, `.mov`, `.mkv`, or `.webm`. If you don't attach a `.vtt` transcript, the app extracts a lightweight 16 kHz mono MP3 via FFmpeg and transcribes it automatically via **Groq's Free Tier (`whisper-large-v3-turbo`**, with automatic fallback to **`whisper-large-v3`** on HTTP 429 and automatic chunking for 90+ minute recordings).
  - Transcripts are cached locally in `cache/transcripts/` so an episode is never transcribed twice.
- **Hybrid Editorial Cut Detection:**
  - Combines FFmpeg `silencedetect` acoustic dead-air analysis, filler-word & stutter detection, and **Google Gemini** semantic editorial review (free AI Studio tier).
  - Automatic `ffprobe` media probing locks exact FPS, resolution, true duration, and audio sample rate across all timelines and renders.
- **Interactive Editorial Review Studio:**
  - Embedded local HTTP 206 byte-range video player with real-time **Audition Skip** playback.
  - Zoomable timeline scrubber with live **audio waveform visualization** and custom cut selection (`I`/`O`/`C` shortcuts).
  - Non-disruptive **Activity Hub** tracking background renders and exports with real-time progress bars.
- **Direct MP4 Finishing & Multi-NLE Packaging:**
  - Direct FFmpeg MP4 render with **10ms audio crossfades**, optional **EBU R128 `-14 LUFS` loudness leveling**, **alternating 112% punch-in zoom**, optional burned-in subtitles, and automatic companion **re-timed `.srt` + shifted YouTube chapters**.
  - Portable `.zip` team bundles exporting **Kdenlive (`.kdenlive`)**, **DaVinci Resolve / Premiere (`.fcpxml`)**, **OpenTimelineIO (`.otio`)**, pure-Rust `resvg` PNG lower-thirds, and re-timed subtitles/chapters.
- **Post-Cut Short-Form Studio:**
  - Runs directly on your **cleaned, post-cut episode** (every approved cut is automatically excluded).
  - Gemini identifies 3–8 standalone 30–75s highlight clips with hook scores and editable start/end bounds.
  - Batch-exports **9:16 Vertical (Blurred Fit for slides/webinars OR Full Portrait Crop)**, **1:1 Square**, or **16:9** MP4s with optional burned-in `.ass` captions and `-14 LUFS` audio mastering.

---

## \$0 API Setup (Settings Panel)

Open **⚙️ Settings** inside the desktop app (stored locally in `config/settings.json`, gitignored):
1. **Google Gemini API Key** — Free at [aistudio.google.com](https://aistudio.google.com/) (editorial cuts, chapters, and Short-Form highlight selection).
2. **Groq API Key** — Free at [console.groq.com](https://console.groq.com/) (optional; enables drop-in `.mp4` auto-transcription via `whisper-large-v3-turbo` with automatic `whisper-large-v3` fallback — up to 16 hrs of audio/day at \$0, no GPU required).

---

## Workspace Architecture

> See [docs/SYSTEM_WORKFLOW.md](docs/SYSTEM_WORKFLOW.md) for the complete **End-to-End System Workflow** and **4-Lane Swimlane Activity** Mermaid diagrams.

```text
gfg_vid_pipeline/
├── Cargo.toml                  # Rust workspace root
├── docs/SYSTEM_WORKFLOW.md     # End-to-end workflow & activity diagrams (Mermaid)
├── crates/
│   ├── gfg-core/               # Core engine: media probing, waveform, Groq STT, Gemini AI,
│   │                           # timeline math, NLE builders, resvg assets, FFmpeg renderer, Shorts
│   ├── gfg-cli/                # Scriptable headless CLI (clap v4)
│   └── gfg-desktop/            # Tauri v2 native desktop app + HTTP 206 streaming server
├── gui/frontend/               # Svelte 5 + Vite Review & Short-Form Studio UI
├── templates/                  # SVG lower-third graphic templates
└── .github/workflows/          # Multi-platform Windows (.msi/.exe) & Linux (.deb/.AppImage) CI
```

---

## Local Development

### Prerequisites
- **Rust** (stable toolchain)
- **Node.js 20+**
- **FFmpeg & FFprobe** on `PATH` (or placed in `crates/gfg-desktop/resources/bin/`)
- *Linux only:* `libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`, `zenity` (or `kdialog`)

### Build & Run Desktop Studio
```bash
# 1. Build Svelte 5 frontend bundle
cd gui/frontend && npm install && npm run build && cd ../..

# 2. Launch native desktop application
cargo run --package gfg-desktop
```

### Run Tests
```bash
cargo test --workspace
```

### Build & Publish Windows / Linux Installers (`v0.9.0-beta.1`)

The GitHub Actions workflow in `.github/workflows/release.yml` automatically bundles static `ffmpeg` + `ffprobe` for **both Windows (`.exe` NSIS) and Linux (`.deb` + `.AppImage`)**, runs all workspace tests, generates `SHA256SUMS.txt`, and creates a **Draft GitHub Release** with all installers attached:

```bash
# 1. Push your branch to your private GitHub repository
git push -u origin feat/rust-port   # or merge to main and push main

# 2. Tag and push to trigger Windows + Linux release builds
git tag v0.9.0-beta.1
git push origin v0.9.0-beta.1
```

Once the workflow finishes (~6–10 minutes), open **GitHub → Releases**, review the draft release for `v0.9.0-beta.1`, and click **Publish release**.

- **Windows note (unsigned beta):** Per-user NSIS installer (`*-setup.exe`, no admin UAC required). If Windows SmartScreen appears on unsigned beta builds, click **More info → Run anyway**.
- **Linux note:** Install the `.deb` via `sudo apt install ./GFG*.deb`, or run the self-contained `.AppImage` directly (`chmod +x *.AppImage && ./GFG*.AppImage`).
- **Installed data & exports:** Installed builds store settings/cache in OS app-data (`%APPDATA%\GFG Video Pipeline Studio` on Windows, `~/.local/share/gfg-video-pipeline` on Linux) and export videos to `~/Videos/GFG Studio Output` by default. See [CHANGELOG.md](CHANGELOG.md) for release notes.
