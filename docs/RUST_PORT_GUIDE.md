# Rust Porting Specification & Implementation Guide (The North Star)

> **Project:** Automated Webinar Video Ingestion & Rough-Cut Pipeline (`gfg_vid_pipeline`)  
> **Target:** High-Performance, Standalone Rust Desktop Application & Headless CLI  
> **Target Framework:** Rust 2021/2024 + Tauri v2 + Svelte 5  
> **Document Status:** Active Canonical Architectural Guide

---

## 1. Vision & Core Philosophy

The primary objective of this port is to transform the existing Python 3.12 / FastAPI / Svelte 5 pipeline into a **single, unified, production-grade Rust desktop application and CLI tool**.

### Core Tenets

1. **Zero Runtime Dependencies:**
   - Eliminate Python interpreter requirements (`.venv`, `pip`, Python 3.12+).
   - Eliminate system C-library dependencies (e.g., CairoSVG requiring `libcairo2`, `libpango`, `gobject`).
   - All SVG vector rasterization, XML parsing, JSON serialization, and interval mathematics must be implemented in 100% memory-safe pure Rust.
2. **Deterministic Domain Mathematics:**
   - Exact parity with the existing cut-inversion algorithms, speech padding adjustments, frame timecodes, and 10ms micro-crossfade audio splicing.
3. **Frontend Parity & Reuse:**
   - Preserve the battle-tested, reactive **Svelte 5** Review Studio located in `gui/frontend/`.
   - Host the frontend inside **Tauri v2**, replacing localhost HTTP servers (`uvicorn`/`fastapi`) with native in-process binary IPC commands and secure custom URI asset streaming.
4. **Unified Workspace:**
   - A single Cargo workspace producing two binaries:
     - `gfg-desktop`: The native graphical desktop application.
     - `gfg-cli`: A high-performance, scriptable headless CLI for automated batch processing.

---

## 2. Workspace & Crate Topology

```text
gfg_vid_pipeline/
├── Cargo.toml                      # Workspace Root
├── crates/
│   ├── gfg-core/                   # Pure domain logic & headless processing engine
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── models.rs           # Serde schemas (CutSegment, EpisodeReviewState, etc.)
│   │       ├── vtt.rs              # WebVTT parser, cue normalization, gap & stutter analysis
│   │       ├── audio.rs            # FFmpeg silencedetect runner & verbal filler word detection
│   │       ├── gemini.rs           # Google Gemini REST client with structured JSON outputs
│   │       ├── state.rs            # Thread-safe review state store (atomic JSON disk writes)
│   │       ├── config.rs           # Configuration & episodes registry manager
│   │       ├── timeline/
│   │       │   ├── mod.rs          # Cut-to-keep interval inversion & time mapping
│   │       │   ├── kdenlive.rs     # Kdenlive Generation-5 MLT XML generator
│   │       │   ├── fcpxml.rs       # Apple Final Cut Pro XML (xmeml v5) generator
│   │       │   └── otio.rs         # Native OpenTimelineIO JSON generator
│   │       ├── render.rs           # Direct MP4 rendering engine (10ms crossfades, overlays)
│   │       ├── assets.rs           # Vector SVG templating & resvg/tiny-skia PNG rasterization
│   │       └── packager.rs         # Portable multi-NLE zip bundle packager
│   │
│   ├── gfg-cli/                    # Headless CLI entrypoint (replaces cli.py)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       └── main.rs             # clap v4 command parser & task orchestration
│   │
│   └── gfg-desktop/                # Tauri v2 Desktop Application
│       ├── Cargo.toml
│       ├── tauri.conf.json         # Tauri v2 configuration (windows, permissions, icons)
│       ├── src/
│       │   ├── main.rs             # Desktop entrypoint & plugin registration
│       │   ├── commands.rs         # Tauri #[tauri::command] handlers (replaces FastAPI routes)
│       │   └── stream.rs           # Custom URI byte-range video streaming protocol
│       └── ui/                     # Symlink or reference to gui/frontend (Svelte 5)
```

---

## 3. Technology Stack & Crate Matrix

| Subsystem | Current Python Stack | Rust Replacement | Rationale |
| :--- | :--- | :--- | :--- |
| **Data Serialization** | Pydantic v2 | `serde`, `serde_json`, `strum` | Zero-cost abstractions, compile-time schema validation, instant serialization. |
| **CLI Argument Parsing** | `argparse` | `clap` v4 (with `derive`) | Rich help screens, shell completions, strict type checking. |
| **Async Runtime** | Python `asyncio` / `uvicorn` | `tokio` (full features) | Industry-standard high-performance async executor for process and network I/O. |
| **HTTP & LLM Client** | `google-genai` SDK / `httpx` | `reqwest` (json, stream) | Direct REST invocation of Google Generative AI API; no bulky wrapper dependencies. |
| **Vector Graphics & Rasterization** | `cairosvg` | `resvg` + `tiny-skia` + `usvg` | **Pure Rust SVG rendering**. Completely eliminates system C dependencies (`libcairo`, `libpango`). |
| **XML Generation** | `xml.etree.ElementTree` / `minidom` | `quick-xml` | Extremely fast streaming XML generation with minimal memory overhead. |
| **Compression & Bundling** | `zipfile` | `zip`, `walkdir` | Multi-threaded zip creation and portable project packaging. |
| **Regular Expressions** | `re` | `regex` | High-performance linear-time regex matching for VTT timecodes and filler words. |
| **Desktop Shell** | Browser + FastAPI server | `tauri` v2 (`tauri-build`, `tauri-plugin-dialog`, `tauri-plugin-fs`) | Native window management, low resource usage, direct binary IPC, native file pickers. |
| **Hash Verification** | `hashlib` | `sha2` | Secure transcript hashing for LLM response disk caching. |

---

## 4. Subsystem Deep Dive & Mathematical Contracts

### 4.1. Models & Review State (`gfg-core::models`)
The data models must serialize to JSON matching the exact schema expected by the Svelte 5 frontend:

```rust
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CutCategory {
    Technical,
    Semantic,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CutSegment {
    pub id: usize,
    pub start_sec: f64,
    pub end_sec: f64,
    pub duration_sec: f64,
    pub category: CutCategory,
    pub reason: String,
    #[serde(default)]
    pub transcript_snippet: String,
    #[serde(default = "default_true")]
    pub approved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YouTubeChapter {
    pub time_str: String,
    pub seconds: f64,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeakerIntro {
    pub speaker_name: String,
    #[serde(default)]
    pub speaker_title: String,
    pub timestamp_sec: f64,
    #[serde(default = "default_speaker_duration")]
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeReviewState {
    pub episode_id: usize,
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_series")]
    pub series_name: String,
    pub video_file: String,
    pub vtt_file: String,
    pub total_duration_sec: f64,
    #[serde(default = "default_padding")]
    pub padding_sec: f64,
    #[serde(default)]
    pub skip_asset_generation: bool,
    #[serde(default)]
    pub cuts: Vec<CutSegment>,
    #[serde(default)]
    pub chapters: Vec<YouTubeChapter>,
    #[serde(default)]
    pub speakers: Vec<SpeakerIntro>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub is_finalized: bool,
    #[serde(default)]
    pub updated_at: String,
}
```

---

### 4.2. Timecode & Interval Inversion Math (`gfg-core::timeline`)

The core mathematical invariants must remain identical to Python:

1. **Speech Padding:**
   $$\text{padded\_start} = \max(0.0, \text{cut.start} + \text{padding\_sec})$$
   $$\text{padded\_end} = \min(\text{total\_duration}, \text{cut.end} - \text{padding\_sec})$$
   *If $\text{padded\_end} \le \text{padded\_start}$, the cut is collapsed to zero duration.*

2. **Overlapping Interval Merging:**
   Sorted intervals $[s_i, e_i]$ merge when $s_{i+1} \le e_i$.

3. **Cut-to-Keep Inversion:**
   - From cursor $0.0$, if $\text{cut.start} > \text{cursor}$, keep segment is $[\text{cursor}, \text{cut.start}]$.
   - Enforce $\text{min\_clip\_duration\_sec} = 0.150$s to prevent micro-glitches.
   - Tail keep: if $\text{cursor} < \text{total\_duration}$, keep $[\text{cursor}, \text{total\_duration}]$.

4. **Source Time to Timeline Mapping:**
   Given a raw video timestamp $T_{\text{source}}$, map it into the cumulative playback position $T_{\text{timeline}}$:
   $$T_{\text{timeline}} = \sum_{k < i} \text{duration}(K_k) + (T_{\text{source}} - K_i.\text{start})$$
   If $T_{\text{source}}$ falls inside an approved cut, return `None`.

---

### 4.3. WebVTT Parser & Acoustic Analyzer (`gfg-core::vtt`, `gfg-core::audio`)

- **VTT Parser:**
  - Robust against CRLF and LF newlines.
  - Parse cue timecodes in `HH:MM:SS.mmm` or `MM:SS.mmm`.
  - Clean Meet voice tags: `<v Speaker Name>Text</v>` and `Speaker Name: Text`.
  - Calculate conversational pauses ($\ge 1.5$s) and word stutters using regular expression `\b([A-Za-z]{2,})\s+\1\b`.
- **Audio Silence Detector:**
  - Asynchronously spawn `ffmpeg -nostats -i <media> -af silencedetect=noise=-32dB:d=1.5 -f null -`.
  - Stream and parse `silence_start: (\d+\.?\d*)` and `silence_end: (\d+\.?\d*) | silence_duration: (\d+\.?\d*)` from stderr.
- **Reconciliation Engine:**
  - Snap transcript-based cuts to millisecond-accurate acoustic waveform silence intervals when boundaries overlap within $1.0$s tolerance.

---

### 4.4. Gemini Semantic Intelligence (`gfg-core::gemini`)

- Direct invocation of Google Generative AI REST API endpoint:
  `POST https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}`
- Configure `generationConfig`:
  - `responseMimeType: "application/json"`
  - `responseSchema`: Send JSON schema for `GeminiEditorialResponse`.
- Cache response in `cache/episodes/ep_{id:02d}_analysis.json` keyed by SHA-256 hash of `(transcript + editorial_mode)`.

---

### 4.5. NLE Project Timeline Generators (`gfg-core::timeline::*`)

1. **Kdenlive Generation-5 MLT XML:**
   - Must produce MLT XML compliant with Kdenlive 23.04+ (document version 1.1).
   - Generate:
     - Root `<mlt LC_NUMERIC="C" version="7.24.0">`
     - Video producer with `<property name="resource">`
     - Paired track playlists (`playlist_v1_a`, `playlist_v1_b`) for transitions
     - Per-track tractors (`tractor_v1`, `tractor_a1`)
     - Black background track producer (`black_track`)
     - Sequence tractor with UUID and transitions
     - Lower Third overlay track using `qtblend` composite transition
     - Project tractor wrapper as the root output
2. **DaVinci Resolve & Premiere Pro FCPXML:**
   - Apple Final Cut Pro XML (`xmeml` version 5).
   - 30fps timebase, correct clip references, audio/video track linking.
3. **OpenTimelineIO:**
   - Native serialization of `otio.schema.Timeline` in standard JSON format without C++ shared library overhead.

---

### 4.6. Cairo-Free Vector Branding (`gfg-core::assets`)

Replace `cairosvg` with pure Rust `resvg`:
1. Load SVG template (`templates/lower_third_template.svg`).
2. Substitute text tokens: `{{SERIES_NAME}}`, `{{SPEAKER_NAME}}`, `{{SPEAKER_TITLE}}` (HTML-escaped).
3. Parse SVG tree with `usvg::Tree::from_str`.
4. Render to `tiny_skia::Pixmap` at native 1080p resolution ($1920 \times 1080$).
5. Save as transparent PNG for NLE overlays and FFmpeg compositing.

---

### 4.7. Direct MP4 Renderer (`gfg-core::render`)

- Construct dynamic FFmpeg command:
  - Trim video: `[0:v]trim=start=...:end=...,setpts=PTS-STARTPTS[v0]; ...; [v0][v1]concat=n=N:v=1:a=0[vcat]`
  - Trim audio with 10ms micro-crossfades: `[0:a]atrim=start=...:end=...,asetpts=PTS-STARTPTS[a0]; ...; acrossfade=d=0.010`
  - Overlay lower-thirds: `[vcat][1:v]overlay=enable='between(t,T_START,T_END)'[vout]`
- Real-time progress monitoring:
  - Capture FFmpeg stdout/stderr using `tokio::process::Command`.
  - Parse `out_time_ms` to calculate percentage and stream progress events to the desktop UI.

---

## 5. Tauri v2 Desktop Studio Architecture

### 5.1. IPC Command Migration (FastAPI $\rightarrow$ Tauri)

| Existing FastAPI REST Route | Tauri v2 Command Signature |
| :--- | :--- |
| `GET /api/session?episode_id={id}` | `#[tauri::command] async fn get_session(episode_id: usize) -> Result<SessionData, String>` |
| `POST /api/cuts/toggle` | `#[tauri::command] async fn toggle_cut(episode_id: usize, cut_id: usize, approved: Option<bool>) -> Result<CutStatus, String>` |
| `POST /api/cuts/bulk` | `#[tauri::command] async fn bulk_toggle(episode_id: usize, category: Option<String>, approved: bool) -> Result<Metrics, String>` |
| `POST /api/cuts/add` | `#[tauri::command] async fn add_custom_cut(episode_id: usize, req: AddCutRequest) -> Result<CutSegment, String>` |
| `DELETE /api/cuts/{id}` | `#[tauri::command] async fn delete_cut(episode_id: usize, cut_id: usize) -> Result<Metrics, String>` |
| `POST /api/settings` | `#[tauri::command] async fn update_settings(episode_id: usize, req: UpdateSettingsRequest) -> Result<Settings, String>` |
| `POST /api/ingest` | `#[tauri::command] async fn ingest_episode(req: IngestRequest) -> Result<EpisodeReviewState, String>` |
| `POST /api/render` | `#[tauri::command] async fn render_mp4(episode_id: usize, quality: String) -> Result<RenderResult, String>` |
| `POST /api/finalize` | `#[tauri::command] async fn finalize_project(episode_id: usize, req: FinalizeRequest) -> Result<FinalizeResult, String>` |

### 5.2. Video Streaming & In-Browser Auditioning

Instead of listening on `127.0.0.1:8765`, Tauri v2 registers a custom protocol:
- URL Scheme: `stream://localhost/video/{episode_id}`
- Implementation: Custom URI scheme protocol handler in Rust reading local MP4 file chunks with standard `Range: bytes=start-end` header support.
- Benefit: Zero open TCP ports, immune to local network firewalls, and instant random-access seeking.
- The Svelte 5 audition loop in `VideoPlayer.svelte` continues to operate identically by checking `video.currentTime` against approved cuts.

---

## 6. Phased Implementation Roadmap

```mermaid
gantt
    title Rust Porting Implementation Roadmap
    dateFormat  YYYY-MM-DD
    section Phase 1: Core Foundation
    Crates Structure & Models       :p1_1, 2026-11-01, 3d
    VTT & Silence Gap Parser        :p1_2, after p1_1, 4d
    State Store & Cut Inversion     :p1_3, after p1_2, 3d
    NLE Builders (Kdenlive, FCPXML, OTIO):p1_4, after p1_3, 5d
    Parity Verification (Test Suite):p1_5, after p1_4, 3d

    section Phase 2: Engine & Assets
    Pure Rust SVG via resvg         :p2_1, after p1_5, 3d
    FFmpeg Silencedetect Runner     :p2_2, after p2_1, 3d
    Gemini REST Client              :p2_3, after p2_2, 4d
    Renderer (10ms crossfade)       :p2_4, after p2_3, 4d
    Packager (.zip bundle)          :p2_5, after p2_4, 2d

    section Phase 3: Headless CLI
    clap v4 CLI Interface           :p3_1, after p2_5, 4d
    CLI Parity Testing vs Python    :p3_2, after p3_1, 3d

    section Phase 4: Desktop App
    Tauri v2 Workspace Setup        :p4_1, after p3_2, 3d
    Custom Protocol Video Streamer  :p4_2, after p4_1, 3d
    IPC Commands Bridge             :p4_3, after p4_2, 4d
    Svelte 5 Frontend Integration   :p4_4, after p4_3, 3d
    Native File Dialogs             :p4_5, after p4_4, 2d

    section Phase 5: Packaging & Release
    Standalone Binaries & Bundling  :p5_1, after p4_5, 4d
    End-to-End Release Validation   :p5_2, after p5_1, 3d
```

### Phase Details

#### Phase 1: Core Foundation & Domain Math
- Initialize Cargo workspace and create `crates/gfg-core`.
- Port `models.rs` and `state.rs`.
- Implement `vtt.rs` with WebVTT parser, pause extractor, and stutter detector.
- Implement `timeline/mod.rs` (speech padding, keep range inversion, time mapping).
- Implement `timeline/kdenlive.rs`, `timeline/fcpxml.rs`, and `timeline/otio.rs`.
- **Exit Gate:** 100% test pass replicating the existing unit tests in `tests/test_timeline_builder.py`, `tests/test_vtt_parser.py`, `tests/test_kdenlive_builder.py`, and `tests/test_fcpxml_builder.py`.

#### Phase 2: Media Services & Intelligence
- Implement `assets.rs` with `resvg` and `tiny-skia` for zero-C-dependency SVG rendering.
- Implement `audio.rs` for FFmpeg silence detection and filler word isolation.
- Implement `gemini.rs` using `reqwest` calling Google Generative AI REST endpoint.
- Implement `render.rs` for direct MP4 rough-cut compilation with 10ms audio crossfades.
- Implement `packager.rs` for relative-path project archiving using the `zip` crate.
- **Exit Gate:** End-to-end rendering and asset generation matches Python outputs byte-for-byte or visually pixel-perfect.

#### Phase 3: Headless CLI (`gfg-cli`)
- Create `crates/gfg-cli` with `clap` v4.
- Implement commands: `analyze`, `build`, `render`, `batch-analyze`, `batch-build`, `package`.
- **Exit Gate:** Running `gfg-cli analyze --video ... --vtt ...` produces valid review state and project outputs without Python installed.

#### Phase 4: Tauri v2 Desktop Studio (`gfg-desktop`)
- Scaffold Tauri v2 desktop shell in `crates/gfg-desktop`.
- Register custom URI scheme for local video streaming with HTTP 206 byte-range support.
- Implement all IPC commands in `commands.rs`.
- Link `gui/frontend` (Svelte 5) and wire `fetch()` calls to `invoke()` or keep API proxy.
- Integrate native file pickers for choosing raw `.mp4` and `.vtt` files.
- **Exit Gate:** Full interactive review session in native desktop window: scrubbing, live auditioning, cut toggling, and instant MP4 rendering.

#### Phase 5: Packaging & Release Engineering
- Bundle FFmpeg sidecar binaries (or rely on system FFmpeg with graceful fallback instructions).
- Setup multi-platform CI/CD builds (GitHub Actions) for:
  - Linux: `.deb`, `.AppImage`
  - macOS: `.dmg` (Universal binary: Apple Silicon + Intel)
  - Windows: `.msi` / NSIS installer
- **Exit Gate:** Clean installation and execution on fresh environments without developer toolchains.

---

## 7. Verification & Parity Checklist

When implementing the Rust port, each module must pass the following verification criteria against the Python baseline:

- [ ] **VTT Parsing:** Identical cue counts, millisecond-accurate timestamps, and speaker extraction on `input/episode_01.vtt`.
- [ ] **Silence Inversion:** Identical keep intervals given identical cut lists and padding settings.
- [ ] **Kdenlive Generation-5:** Generated `.kdenlive` files open directly in Kdenlive 23.04+ without "Missing Clips" or track alignment warnings.
- [ ] **DaVinci Resolve FCPXML:** Generated `.fcpxml` imports cleanly into DaVinci Resolve with synchronized audio/video tracks.
- [ ] **Audio Micro-Crossfades:** 10ms crossfades eliminate audible waveform clicks at cut boundaries in rendered MP4s.
- [ ] **Lower-Third Asset Quality:** Rendered 1080p PNG from `resvg` matches CairoSVG visual appearance with crisp text and correct alpha transparency.
- [ ] **Review Studio Reactivity:** Timeline scrubbing and live audition skipping in Svelte 5 achieves 60 FPS in the Tauri webview.
