# Automated Webinar Video Ingestion & Rough-Cut Pipeline (`gfg_vid_pipeline`)

A decoupled, high-performance post-production automation tool built in Python and Svelte 5. Designed to ingest raw Google Meet webinar recordings (`.mp4`) and WebVTT transcripts (`.vtt`), detect technical and semantic cuts using Gemini structured outputs alongside acoustic waveform analysis (`ffmpeg silencedetect`), provide a reactive **Svelte 5** review studio with an **in-browser video player and real-time cut auditioning**, and export multi-track timelines for **Kdenlive (`.kdenlive`)**, **OpenTimelineIO (`.otio`)**, and **DaVinci Resolve / Premiere Pro (`.fcpxml`)** or render rough-cut MP4s directly with 10ms audio pop protection.

---

## Key Capabilities

- **Reactive Svelte 5 Studio with In-Browser Video Player:**
  - Embedded HTML5 video player with HTTP 206 byte-range partial-content streaming.
  - **Live Auditioning Mode:** Automatically fast-forwards/skips past approved cuts in real-time as the video plays so you can preview the rough cut directly in the browser.
  - **Interactive Visual Timeline Strip:** Full-width visual scrub bar displaying kept speech in cyan/emerald and cut segments in rose/amber.
  - **"Jump & Audition" Action:** Instantly seeks player to 2 seconds before any proposed cut.
- **Direct Headless MP4 Rendering (FFmpeg):**
  - Render an immediate rough-cut MP4 without launching video editing software (`python cli.py render --episode 1` or via Web Studio).
  - **10ms Audio Pop Protection:** Automatic micro-crossfades at cut boundaries eliminate room-tone jumps, clicks, and pops.
- **Dual-Layer Editorial & Acoustic Detection:**
  - **Acoustic Waveform Analysis:** Uses FFmpeg `silencedetect` to catch millisecond-accurate dead air independent of transcript lag.
  - **Conversational Filler-Word Isolation:** Flags verbal hesitations (*"um"*, *"uh"*, *"you know"*, *"like"*).
  - **Gemini Semantic Pruning:** Flags tangents, fluff, screen-share lag, and repetitive explanations using structured output validation.
- **Universal NLE Compatibility:**
  - **Native Kdenlive:** Generates `.kdenlive` (MLT XML) with synchronized A1 audio and V1 video tracks.
  - **OpenTimelineIO:** Universal `.otio` timeline interchange.
  - **DaVinci Resolve & Premiere Pro:** Industry-standard Final Cut Pro XML (`.fcpxml`) with multi-track mapping.
- **Dynamic Vector Branding:** Auto-generates high-resolution transparent lower-thirds using SVG templates (`cairosvg`) placed at speaker introduction timestamps.
- **Batch Pipeline Processing:** Run automated analysis or builds across all configured episodes (`batch-analyze`, `batch-build`).

---

## Directory Layout

```text
gfg_vid_pipeline/
├── config/
│   └── episodes.json            # Master configuration for all 11 episodes
├── templates/
│   └── lower_third_template.svg # Broadcast-grade SVG template with {{TOKENS}}
├── core/                        # 100% Headless Core Engine (Zero GUI/Web dependencies)
│   ├── models.py                # Pydantic schemas (Cuts, Chapters, ReviewState)
│   ├── config_manager.py        # Validates and persists configuration
│   ├── vtt_parser.py            # VTT ingestion, cue normalization, gap analysis
│   ├── audio_analyzer.py        # FFmpeg silencedetect & filler word analyzer
│   ├── gemini_analyzer.py       # Gemini API client with structured outputs & caching
│   ├── state_store.py           # Portable JSON review state management
│   ├── timeline_builder.py      # Cut inversion, padding, and multi-track OTIO creation
│   ├── kdenlive_builder.py      # Native Kdenlive MLT XML with synced A1/V1 tracks
│   ├── fcpxml_builder.py        # Apple Final Cut Pro XML for DaVinci Resolve & Premiere
│   ├── ffmpeg_renderer.py       # Headless direct MP4 rendering with 10ms audio crossfades
│   └── asset_generator.py       # Dynamic SVG token replacement and PNG rasterization
├── gui/
│   ├── frontend/                # Svelte 5 + Vite Web Studio (compiled to dist/)
│   └── web/
│       ├── server.py            # FastAPI micro-service with byte-range video streaming
│       └── static/              # Fallback static assets
├── input/                       # Source recordings (.mp4) and transcripts (.vtt)
├── output/                      # Generated .kdenlive, .otio, .fcpxml, rough-cut .mp4, and assets
├── cache/                       # Cached LLM analyses and review states
├── cli.py                       # Headless CLI entrypoint
├── run_gui.py                   # Interactive Svelte Review Studio Launcher
├── requirements.txt
└── tests/                       # Complete Pytest automated test suite (18 tests)
```

---

## Quickstart Guide

### 1. Setup Environment
```bash
python3 -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
```

### 2. Configure API Key
Create a `.env` file in the root directory:
```bash
GEMINI_API_KEY=your_gemini_api_key_here
GEMINI_MODEL=gemini-flash-lite-latest
```

### 3. Step 1: Analyze Episode
Run Gemini semantic analysis + FFmpeg acoustic silence detection:
```bash
python cli.py analyze --episode 1
```

### 4. Step 2: Interactive Review in Svelte Studio
Launch the local review studio:
```bash
python run_gui.py --episode 1
```
Open **`http://127.0.0.1:8765`** in your browser:
- Watch and scrub video in-browser with byte-range streaming.
- Toggle **Audition Mode** to preview rough cuts with cuts skipped in real time.
- Click **"Jump & Audition"** on individual cards to verify specific cut points.
- Adjust the speech buffer padding slider (`0ms - 500ms`).
- Click **"🎥 Render MP4"** for instant direct rough cut or **"⚡ Export Timeline"** for NLE projects.

### 5. Step 3: Direct Headless MP4 Rendering
Render an immediate rough-cut MP4 directly from the terminal:
```bash
python cli.py render --episode 1 --quality draft
```
High quality broadcast master:
```bash
python cli.py render --episode 1 --quality high
```

### 6. Step 4: Export to Kdenlive, DaVinci Resolve, or OTIO
Generate project timelines headlessly:
```bash
# Export all formats (Kdenlive + OTIO + DaVinci Resolve FCPXML)
python cli.py build --episode 1 --format all

# Or specific formats:
python cli.py build --episode 1 --format fcpxml   # DaVinci Resolve / Premiere
python cli.py build --episode 1 --format kdenlive # Native Kdenlive MLT XML
python cli.py build --episode 1 --format otio     # OpenTimelineIO
```

### 7. Step 5: Batch Multi-Episode Automation
```bash
# Analyze all configured episodes with available media:
python cli.py batch-analyze

# Build all timelines in bulk:
python cli.py batch-build --format all
```

---

## Running Tests
Run the complete automated test suite:
```bash
.venv/bin/pytest -v
```
Rebuild Svelte frontend if modifying UI components:
```bash
cd gui/frontend && npm run build
```

---

## Standalone Rust Desktop Port
For the full architectural specification, crate topology, and migration roadmap for porting this pipeline to a standalone Rust desktop application (Tauri v2 + Svelte 5), see:
- [Rust Porting Specification & Implementation Guide](file:///home/edsu-dev/Documents/dev/python/gfg_vid_pipeline/docs/RUST_PORT_GUIDE.md)

