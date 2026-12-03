# Changelog

All notable changes to **GFG Video Pipeline Studio** are documented here.

## [0.9.0-beta.1] — Initial Cross-Platform Beta Release (Windows & Linux)

### Highlights
- **Native Rust + Tauri v2 Desktop App** with Svelte 5 Studio UI and embedded HTTP Range media streaming.
- **Automated Ingestion & Editorial Cuts:**
  - Zero-cost automatic transcription via Groq Whisper (`whisper-large-v3-turbo`) with word-level timestamps.
  - Acoustic silence detection (`FFmpeg silencedetect`), filler-word/stutter pruning, and Gemini AI semantic cut detection tailored to GFG's prayer-to-prayer teaching boundaries.
  - Interactive waveform scrubber with click-to-seek, drag-to-cut, and live cut auditioning.
- **All-In-One Finishing & Release Studio:**
  - Full episode assembly: Intro Video → Episode Thumbnail → Cleaned Teaching + Official GFG Lower-Thirds & Centered Callout Banners (with custom PNG override & adjustable font family/size/style) → Static Outro + Intro/Outro Background Music with smooth fade-in/ducking.
  - Live 16:9 Broadcast Preview Monitor + fast ~15s video/audio test sample render.
  - YouTube mastering presets (`1440p VP9-Boost`, `1080p HD`, `720p Draft`) and Gemini YouTube SEO Kit (Title, Offset-Shifted Chapters, Description, Tags).
- **Branded Short-Form Studio (GFG Strategy):**
  - Faith-based youth & young-adult Short-Form AI strategist (`≤ 90s`, Hook → Secular-vs-Biblical Contrast Arc → 1 Practical Action Point), supporting single continuous clips and 2–3 segment stitched Shorts.
  - Full main-video cut inheritance, tight Short pacing (`≥ 0.6s`), subtle alternating `100% ↔ 108%` punch-in zoom, interactive Convener webcam cropper, and live 9:16 Branded Card preview.
  - Inline **Proofread Captions** editor per Short with Save & Reset to Auto, honoring proofread lines across `.srt`, Static Black, and Active-Word Highlight burns.
- **Packaging & Cross-Platform Reliability:**
  - OS-standard writable app-data & export directories (`%APPDATA%\GFG Video Pipeline Studio` / `~/Videos/GFG Studio Output` on installed builds).
  - Bundled static `ffmpeg` + `ffprobe` discovery across Windows NSIS (`.exe`), Linux `.deb`, and Linux `.AppImage`.
  - Embedded `DejaVu Sans` font family (Regular, Bold, Italic, Bold Italic) for pixel-identical overlays and burned captions on both Windows and Linux.
  - Minimalist collapsible workspace UI and first-run API key setup banner.
