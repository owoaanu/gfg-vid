# GFG Video Pipeline Studio — System Workflow & Activity Architecture

This document maps the end-to-end architecture of **GFG Video Pipeline Studio** (Rust + Tauri v2 + Svelte 5 + FFmpeg + `resvg`), bridging user-facing editorial stages with the underlying Rust modules, local caches, and $0 cloud AI fallback pipelines.

> **Cost & Hardware Profile:** All runtime services operate on a **$0 budget** (Groq Free Tier Whisper + Google AI Studio Free Tier Gemini + local CPU-only FFmpeg/`resvg`) with local disk caching so episodes are never re-transcribed or re-analyzed unnecessarily.

---

## 1. End-to-End System Workflow Diagram

The workflow below traces a raw webinar recording from ingestion through hybrid acoustic + AI cut review to three synchronized output pipelines (**Direct MP4**, **Multi-NLE Team Bundle**, and **9:16 Branded Short Cards**).

```mermaid
flowchart TD
    %% Styling
    classDef userNode fill:#1e293b,stroke:#38bdf8,stroke-width:2px,color:#f8fafc
    classDef engineNode fill:#0f172a,stroke:#22c55e,stroke-width:2px,color:#f8fafc
    classDef aiNode fill:#312e81,stroke:#a78bfa,stroke-width:2px,color:#f8fafc
    classDef storeNode fill:#1f2937,stroke:#f59e0b,stroke-width:1.5px,color:#fef3c7
    classDef decisionNode fill:#172554,stroke:#60a5fa,stroke-width:2px,color:#eff6ff
    classDef outputNode fill:#064e3b,stroke:#34d399,stroke-width:2px,color:#ecfdf5

    %% STAGE 1: STARTUP & SETTINGS
    subgraph S1["Stage 1: App Startup, Health & Settings"]
        direction TB
        BOOT["Launch Desktop App\n(gfg-desktop / Tauri v2)"]:::userNode
        STREAM["Start Local HTTP 206 Server\n(stream.rs on 127.0.0.1:0)"]:::engineNode
        HEALTH["Auto-Discover FFmpeg & FFprobe\n(media.rs + check_system_health)"]:::engineNode
        SETTINGS[("config/settings.json\nAPI Keys, Gemini Model, GFG Branding")]:::storeNode
        BOOT --> STREAM
        BOOT --> HEALTH
        BOOT --> SETTINGS
    end

    %% STAGE 2: INGESTION & HYBRID ANALYSIS
    subgraph S2["Stage 2: Episode Ingestion & Hybrid Analysis (ingest_episode)"]
        direction TB
        INPUT["Drop Raw Video (.mp4/.mov/.mkv)\n+ Optional .vtt + Editorial Profile"]:::userNode
        HAS_VTT{"Manual .vtt\nProvided?"}:::decisionNode
        CACHE_STT{"Cached Transcript\nin cache/transcripts/?"}:::decisionNode
        FF_AUDIO["Extract 16kHz Mono MP3 (24kbps)\nChunk into 15-min segments (transcribe.rs)"]:::engineNode
        GROQ_TURBO["Groq Whisper API (HTTP/1.1)\nwhisper-large-v3-turbo\n(segment + word timestamps)"]:::aiNode
        GROQ_429{"HTTP 429\nRate Limit?"}:::decisionNode
        GROQ_V3["Automatic Fallback\nwhisper-large-v3"]:::aiNode
        STITCH_VTT[("Save Cached .vtt\n+ .words.json Sidecar")]:::storeNode

        PROBE["ffprobe Media Metadata & Waveform Peaks\n(media.rs: FPS, Resolution, True Duration)"]:::engineNode
        MECH["Mechanical + Acoustic Cut Detection\n(vtt.rs pauses/stutters + audio.rs fillers\n+ FFmpeg silencedetect reconciliation)"]:::engineNode

        GEM_CACHE{"SHA-256 Prompt\nCache Hit?"}:::decisionNode
        GEM_CALL["Gemini Editorial Analysis (gemini.rs)\nDefault: gemini-flash-latest\nProfile: GFG Convener Prayer-to-Prayer"]:::aiNode
        GEM_ERR{"HTTP 404 /\n429 / 503?"}:::decisionNode
        GEM_FB["Fast Fallback Chain\n3.8 -> 3.7 -> 3.6 -> 3.5 -> flash-lite"]:::aiNode
        GEM_WARN["Surface ai_warning Banner\n(Keep Mechanical Cuts Intact)"]:::userNode
        MERGE["Merge Cuts + Chapters + Speaker Intros\nAbsorb Outer Mechanical Cuts into Boundary Trims"]:::engineNode
        STATE_DB[("cache/episodes/\nep_XX_review_state.json")]:::storeNode

        INPUT --> HAS_VTT
        HAS_VTT -- "Yes" --> PROBE
        HAS_VTT -- "No" --> CACHE_STT
        CACHE_STT -- "Cache Hit" --> PROBE
        CACHE_STT -- "Cache Miss" --> FF_AUDIO --> GROQ_TURBO --> GROQ_429
        GROQ_429 -- "Yes" --> GROQ_V3 --> STITCH_VTT
        GROQ_429 -- "No (200 OK)" --> STITCH_VTT
        STITCH_VTT --> PROBE

        PROBE --> MECH --> GEM_CACHE
        GEM_CACHE -- "Cache Hit" --> MERGE
        GEM_CACHE -- "Cache Miss" --> GEM_CALL --> GEM_ERR
        GEM_ERR -- "Retry Next Model" --> GEM_FB --> GEM_ERR
        GEM_ERR -- "All Failed" --> GEM_WARN --> MERGE
        GEM_ERR -- "200 OK" --> MERGE
        MERGE --> STATE_DB
    end

    %% STAGE 3: INTERACTIVE REVIEW STUDIO
    subgraph S3["Stage 3: Interactive Editorial Review Studio (Svelte 5)"]
        direction TB
        PLAYER["VideoPlayer + TimelineScrubber\nHTTP 206 Byte-Range Playback + Audio Waveform"]:::userNode
        REVIEW["Editorial Decisions\nAudition Skip, Approve/Reject Cuts,\nCustom I/O/C Cuts, Padding, Chapters"]:::userNode
        TIMELINE["Timeline Math Engine (timeline/mod.rs)\ncalculate_keep_ranges() + Re-timed .srt/.vtt\n+ Shifted YouTube Chapters"]:::engineNode
        PLAYER --> REVIEW --> TIMELINE
    end

    %% STAGE 4: MASTER EPISODE DELIVERY
    subgraph S4["Stage 4: Master Episode Delivery (FinalizeModal)"]
        direction TB
        DELIVERY{"Export Mode"}:::decisionNode
        RENDER_MP4["Direct FFmpeg Render (render.rs)\n10ms Crossfades, -14 LUFS loudnorm,\n112% Punch-In Zoom, Optional Burned ASS,\nLive -progress pipe:1"]:::engineNode
        NLE_BUILD["Multi-NLE Builders + resvg Lower-Thirds\n(.kdenlive, .fcpxml, .otio, PNG overlays)\n+ Streaming ZIP Packager (packager.rs)"]:::engineNode
        OUT_MP4["Master Episode Output\nfinal.mp4 + retimed .srt + chapters.txt"]:::outputNode
        OUT_ZIP["Portable Team Delivery Bundle\nepisode_XX_bundle.zip"]:::outputNode

        DELIVERY -- "Direct MP4" --> RENDER_MP4 --> OUT_MP4
        DELIVERY -- "NLE / Team Bundle" --> NLE_BUILD --> OUT_ZIP
    end

    %% STAGE 5: POST-CUT BRANDED SHORTS STUDIO
    subgraph S5["Stage 5: Post-Cut Branded Short-Form Studio (ShortsPanel)"]
        direction TB
        CLEAN_TX["Cleaned Post-Cut Transcript\n(Approved Cuts Excluded Automatically)"]:::engineNode
        GEM_SHORTS["Gemini Short-Form Highlight Detection\n(3-8 Viral 30-75s Clips + Hook Scores)"]:::aiNode
        DESIGNER["Branded Card Designer & Convener Cropper\nDrag-to-Crop Frame (short_crop) + Presets\nLive 1:4 Preview (270x480) + Logo/Caption Sliders"]:::userNode
        CARD_PNG["Pure-Rust resvg Card Renderer (assets.rs)\n1080x1920 Card PNG: BG/Waves, Logo,\n#MRG1010 Tag, White Card, Episode Title"]:::engineNode
        WORD_SYNC{"Word Timings\n(.words.json)?"}:::decisionNode
        EXACT_W["Map Exact Groq Word Timestamps\nThrough Keep Ranges"]:::engineNode
        PROP_W["Proportional Word Split Fallback\nAcross Re-timed VTT Cues"]:::engineNode
        ASS_GEN["White-Box ASS Generator (shorts.rs)\nStatic Black OR Brand-Green Active-Word Highlight"]:::engineNode
        FF_SHORT["FFmpeg Direct Source-Subrange Composite\nCrop -> Scale 924x520 -> Overlay on Card\n-> Burn ASS -> -14 LUFS -> H.264/AAC"]:::engineNode
        OUT_SHORTS["Exported Vertical Shorts\nepisode_XX_shorts/epXX_short_YY.mp4 + .srt"]:::outputNode

        CLEAN_TX --> GEM_SHORTS --> DESIGNER
        DESIGNER --> CARD_PNG
        DESIGNER --> WORD_SYNC
        WORD_SYNC -- "Available" --> EXACT_W --> ASS_GEN
        WORD_SYNC -- "Manual VTT" --> PROP_W --> ASS_GEN
        CARD_PNG --> FF_SHORT
        ASS_GEN --> FF_SHORT
        FF_SHORT --> OUT_SHORTS
    end

    %% Cross-stage connections
    S1 --> S2
    STATE_DB --> PLAYER
    REVIEW -. "Persist Changes" .-> STATE_DB
    TIMELINE --> DELIVERY
    TIMELINE --> CLEAN_TX
```

---

## 2. System Activity Diagram (4-Lane Swimlane Flow)

The activity diagram below separates responsibilities across **User / Producer**, **Desktop UI (Svelte 5 + Tauri IPC)**, **Local Engine (Rust + FFmpeg + `resvg`)**, and **Cloud AI ($0 Free Tier)**, highlighting every decision gate, cache lookup, iterative review loop, and fallback path.

```mermaid
flowchart TD
    classDef startEnd fill:#10b981,stroke:#059669,stroke-width:2px,color:#ffffff
    classDef userAct fill:#1e293b,stroke:#38bdf8,stroke-width:1.5px,color:#f8fafc
    classDef uiAct fill:#1e1b4b,stroke:#818cf8,stroke-width:1.5px,color:#f8fafc
    classDef localAct fill:#052e16,stroke:#22c55e,stroke-width:1.5px,color:#f8fafc
    classDef aiAct fill:#3b0764,stroke:#c084fc,stroke-width:1.5px,color:#f8fafc
    classDef gate fill:#172554,stroke:#60a5fa,stroke-width:2px,color:#eff6ff

    %% LANE 1: USER / PRODUCER
    subgraph L_USER["Lane 1: User / Producer"]
        direction TB
        START(("Start Session")):::startEnd
        U_CFG["Configure API Keys & GFG Branding\n(Logo, BG Image, Hashtag, Defaults)"]:::userAct
        U_INGEST["Select Raw Video + Optional .vtt\nChoose Editorial Profile & Episode Info"]:::userAct
        U_REVIEW["Watch with Audition Skip\nApprove/Reject Cuts or Add Custom Cuts (I/O/C)"]:::userAct
        U_SATISFIED{"Review Complete?"}:::gate
        U_BRANCH{"Choose Next Action"}:::gate
        U_CROP["Drag Convener Crop Box on Frame\nTune Logo/Caption Scale & Subtitle Style"]:::userAct
        U_PICK["Select Shorts Clips & Click Export"]:::userAct
        U_FIN["Select Master Format (MP4 or NLE Bundle)\n& Start Final Export"]:::userAct
        DONE(("Deliverables Ready")):::startEnd
    end

    %% LANE 2: DESKTOP UI (SVELTE 5 + TAURI IPC)
    subgraph L_UI["Lane 2: Desktop UI (Svelte 5 + Tauri IPC)"]
        direction TB
        UI_HEALTH["Display Startup FFmpeg Health Banner\n& Load Episode Library"]:::uiAct
        UI_PROG["Show Live Progress Modal\n(ingest-progress events)"]:::uiAct
        UI_STUDIO["Render VideoPlayer + Waveform Timeline\n+ Cut List & AI Warning Banner (if any)"]:::uiAct
        UI_SHORTS["Render Shorts Studio + Live 1:4 Card Preview\n(270x480 Canvas Crop + Branded Layout)"]:::uiAct
        UI_HUB["Track Background Jobs in Activity Hub\n(render-progress / shorts-progress events)"]:::uiAct
    end

    %% LANE 3: LOCAL RUST & MEDIA ENGINE
    subgraph L_LOCAL["Lane 3: Local Engine (gfg-core + FFmpeg + resvg)"]
        direction TB
        E_BOOT["Start HTTP 206 Stream Server (stream.rs)\nLocate Bundled or PATH FFmpeg/FFprobe"]:::localAct
        E_VTT_CHK{"Manual .vtt or\nCached Transcript?"}:::gate
        E_AUDIO["Extract 16kHz 24kbps Mono MP3\nSplit into 15-min Chunks (transcribe.rs)"]:::localAct
        E_SAVE_VTT["Stitch & Cache .vtt + .words.json\n(cache/transcripts/)"]:::localAct
        E_PROBE["Probe Media (ffprobe) + Extract Waveform Peaks\nRun Mechanical VTT + Acoustic silencedetect"]:::localAct
        E_GEM_CACHE{"Cached Gemini\nResult?"}:::gate
        E_MERGE["Reconcile Cuts, Apply Boundary Absorption\nSave ep_XX_review_state.json"]:::localAct
        E_PERSIST["Update Review State & Recalculate Metrics\n(toggle_cut / add_custom_cut / update_settings)"]:::localAct
        E_KEEP["Compute Keep Ranges & Re-timed Subtitles\n(timeline/mod.rs)"]:::localAct
        E_FRAME["Extract Preview JPEG Frame (media.rs)\nSave Per-Episode short_crop"]:::localAct
        E_SHORT_RENDER["Render 1080x1920 Card PNG (resvg)\nBuild Static or Word-Highlight ASS\nComposite Cropped Video + -14 LUFS (FFmpeg)"]:::localAct
        E_MASTER_RENDER["Run FFmpeg Master Render (-14 LUFS + Zoom)\nOR Build Kdenlive/FCPXML/OTIO + ZIP Bundle"]:::localAct
    end

    %% LANE 4: CLOUD AI ($0 FREE TIER)
    subgraph L_AI["Lane 4: Cloud AI ($0 Free Tier)"]
        direction TB
        AI_GROQ["Groq Whisper (whisper-large-v3-turbo)\nHTTP/1.1 + 3x Backoff"]:::aiAct
        AI_GROQ_429{"429 Quota Hit?"}:::gate
        AI_GROQ_V3["Fallback: whisper-large-v3"]:::aiAct
        AI_GEM["Gemini Editorial Pass (gemini-flash-latest)\nConvener Prayer-to-Prayer + Chapters"]:::aiAct
        AI_GEM_FB{"404 / 429 / 503?"}:::gate
        AI_GEM_NEXT["Fallback Chain\n(3.8 -> 3.7 -> 3.6 -> 3.5 -> flash-lite)"]:::aiAct
        AI_SHORTS["Gemini Post-Cut Highlight Selection\n(3-8 Standalone Viral Clips)"]:::aiAct
    end

    %% ACTIVITY FLOW CONNECTIONS
    START --> E_BOOT --> UI_HEALTH --> U_CFG --> U_INGEST
    U_INGEST --> UI_PROG --> E_VTT_CHK

    E_VTT_CHK -- "Need Transcription" --> E_AUDIO --> AI_GROQ --> AI_GROQ_429
    AI_GROQ_429 -- "Yes" --> AI_GROQ_V3 --> E_SAVE_VTT
    AI_GROQ_429 -- "No" --> E_SAVE_VTT
    E_SAVE_VTT --> E_PROBE
    E_VTT_CHK -- "Present / Cached" --> E_PROBE

    E_PROBE --> E_GEM_CACHE
    E_GEM_CACHE -- "Miss" --> AI_GEM --> AI_GEM_FB
    AI_GEM_FB -- "Try Next" --> AI_GEM_NEXT --> AI_GEM_FB
    AI_GEM_FB -- "OK / Exhausted" --> E_MERGE
    E_GEM_CACHE -- "Hit" --> E_MERGE

    E_MERGE --> UI_STUDIO --> U_REVIEW --> E_PERSIST --> U_SATISFIED
    U_SATISFIED -- "Keep Refining" --> U_REVIEW
    U_SATISFIED -- "Approved" --> E_KEEP --> U_BRANCH

    %% Branch A: Master Episode Export
    U_BRANCH -- "Export Master Episode" --> U_FIN --> E_MASTER_RENDER --> UI_HUB --> DONE

    %% Branch B: Post-Cut Branded Shorts
    U_BRANCH -- "Create Branded Shorts" --> AI_SHORTS --> UI_SHORTS
    UI_SHORTS --> E_FRAME --> U_CROP --> U_PICK --> E_SHORT_RENDER --> UI_HUB
```

---

## 3. Core Module-to-Workflow Reference

| Workflow Stage | Key Workspace Files | Primary Responsibility |
|---|---|---|
| **Startup & Streaming** | `crates/gfg-desktop/src/main.rs`, `crates/gfg-desktop/src/stream.rs` | Registers 27 Tauri IPC commands and serves local HTTP 206 byte-range video streams for instant HTML5 seeking. |
| **Media & Health** | `crates/gfg-core/src/media.rs` | Bundled/PATH FFmpeg & FFprobe discovery, `ffprobe` metadata probing, waveform peak caching, preview frame extraction. |
| **Auto-Transcription** | `crates/gfg-core/src/transcribe.rs` | 24kbps 15-min MP3 chunking, Groq Whisper HTTP/1.1 multipart upload (`turbo` → `v3` fallback), `.vtt` + `.words.json` cache. |
| **Hybrid Cut Engine** | `crates/gfg-core/src/vtt.rs`, `crates/gfg-core/src/audio.rs`, `crates/gfg-core/src/gemini.rs` | Mechanical silence/stutter/filler detection, FFmpeg `silencedetect` reconciliation, Gemini `gemini-flash-latest` Prayer-to-Prayer boundary + semantic cuts. |
| **Review State & UI** | `crates/gfg-core/src/state.rs`, `gui/frontend/src/App.svelte`, `gui/frontend/src/components/TimelineScrubber.svelte` | Persistent JSON episode state (`cache/episodes/`), waveform canvas scrubber, audition skip, custom `I`/`O`/`C` cuts. |
| **Master Finishing** | `crates/gfg-core/src/timeline/mod.rs`, `crates/gfg-core/src/render.rs`, `crates/gfg-core/src/packager.rs` | Keep-range math, re-timed `.srt`/`.vtt`/chapters, direct FFmpeg MP4 (`-14 LUFS`, punch-in zoom), and Kdenlive/FCPXML/OTIO `.zip` bundles. |
| **Branded Shorts Studio** | `crates/gfg-core/src/assets.rs`, `crates/gfg-core/src/shorts.rs`, `gui/frontend/src/components/ShortsPanel.svelte` | Post-cut Gemini highlights, interactive Convener cropper, live 1:4 9:16 preview, `resvg` `1080×1920` card PNG, static/active-word ASS captions, FFmpeg batch export. |

---

## 4. Local Persistence & Caching Layout

| Local Path | Contents | Purpose |
|---|---|---|
| `config/settings.json` *(gitignored)* | API keys, default Gemini model, editorial profile, GFG branding assets & scale sliders | Persists user setup & branding across sessions securely. |
| `cache/transcripts/` | `<hash>.vtt` + `<hash>.words.json` | Avoids re-transcribing videos and powers word-level highlight subtitles. |
| `cache/episodes/` | `ep_XX_review_state.json` + waveform peak caches | Stores cuts, approvals, chapters, speakers, detected Shorts, and saved `short_crop`. |
| `output/` | `episode_XX_final.mp4`, `episode_XX_bundle.zip`, `episode_XX_shorts/` | Final YouTube-ready renders, NLE team packages, and 9:16 Branded Shorts. |
