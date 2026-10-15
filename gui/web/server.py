"""
FastAPI Server for the Video Pipeline Review Studio.
Provides a comprehensive REST API for direct GUI ingestion, AI analysis, cut reviews, and OTIO timeline assembly.
"""

import shutil
from pathlib import Path
from typing import Optional, List
from fastapi import FastAPI, HTTPException, Query, Request, UploadFile, File
from fastapi.staticfiles import StaticFiles
from fastapi.responses import FileResponse, StreamingResponse
from pydantic import BaseModel, Field

from core.models import EpisodeReviewState, EpisodeConfig, CutCategory, CutSegment
from core.state_store import StateStore
from core.timeline_builder import TimelineBuilder
from core.kdenlive_builder import KdenliveBuilder
from core.asset_generator import AssetGenerator
from core.config_manager import ConfigManager
from core.vtt_parser import VTTParser, seconds_to_timestamp
from core.gemini_analyzer import GeminiAnalyzer
from core.ffmpeg_renderer import FFmpegRenderer
from core.fcpxml_builder import FCPXMLBuilder
from core.project_packager import ProjectPackager


class IngestRequest(BaseModel):
    episode_id: int = Field(default=1, description="Episode number")
    title: str = Field(description="Episode title")
    series_name: str = Field(default="Webinar Series", description="Series name")
    primary_speaker: str = Field(default="", description="Presenter name")
    primary_speaker_title: str = Field(default="", description="Presenter title/organization")
    video_file: str = Field(description="Path to MP4 file")
    vtt_file: str = Field(description="Path to WebVTT transcript file")
    editorial_mode: str = Field(default="descript_aggressive", description="standard or descript_aggressive")
    min_silence_sec: float = Field(default=1.5, description="Silence threshold in seconds")
    skip_asset_generation: bool = Field(default=False)
    punch_in: bool = Field(default=True)
    force: bool = Field(default=False)


class ToggleCutRequest(BaseModel):
    cut_id: int
    approved: Optional[bool] = None


class BulkCutRequest(BaseModel):
    category: Optional[str] = None
    approved: bool = True


class AddCutRequest(BaseModel):
    start_sec: float = Field(description="Start time of the cut in seconds")
    end_sec: float = Field(description="End time of the cut in seconds")
    category: str = Field(default="CUSTOM", description="Cut category: CUSTOM, TECHNICAL, or SEMANTIC")
    reason: str = Field(default="User custom cut", description="Rationale for cut")
    transcript_snippet: Optional[str] = Field(default="", description="Context text")
    approved: bool = Field(default=True, description="Whether cut is approved")


class DeleteCutRequest(BaseModel):
    cut_id: int


class UpdateSettingsRequest(BaseModel):
    padding_sec: Optional[float] = None
    skip_asset_generation: Optional[bool] = None
    punch_in: Optional[bool] = None


from fastapi.middleware.cors import CORSMiddleware


def resolve_target_id(ep_id: Optional[int], fallback_id: Optional[int] = None, default: int = 1) -> int:
    if ep_id is not None:
        return ep_id
    if fallback_id is not None:
        return fallback_id
    return default


def create_app(episode_id: Optional[int] = 1, state_store: Optional[StateStore] = None) -> FastAPI:
    app = FastAPI(title="Webinar Post-Production Review Studio")
    app.add_middleware(
        CORSMiddleware,
        allow_origins=["*"],
        allow_credentials=True,
        allow_methods=["*"],
        allow_headers=["*"],
    )
    store = state_store or StateStore()
    config_mgr = ConfigManager()

    static_dir = Path(__file__).parent / "static"
    frontend_dist_dir = Path(__file__).parent.parent / "frontend" / "dist"

    @app.get("/")
    async def index():
        if (frontend_dist_dir / "index.html").exists():
            return FileResponse(frontend_dist_dir / "index.html")
        return FileResponse(static_dir / "index.html")

    @app.post("/api/upload")
    async def upload_file(file: UploadFile = File(...)):
        """Uploads custom raw video or WebVTT transcript file directly to input/uploads/."""
        try:
            uploads_dir = Path("input/uploads")
            uploads_dir.mkdir(parents=True, exist_ok=True)

            safe_filename = Path(file.filename or "uploaded_file").name
            target_path = uploads_dir / safe_filename

            with open(target_path, "wb") as buffer:
                while chunk := await file.read(1024 * 1024):
                    buffer.write(chunk)

            return {
                "status": "success",
                "filename": safe_filename,
                "filepath": str(target_path),
                "size_bytes": target_path.stat().st_size
            }
        except Exception as e:
            raise HTTPException(status_code=500, detail=f"Upload failed: {str(e)}")

    @app.get("/api/download")
    async def download_file(file: str = Query(..., description="Relative or absolute path of file to download")):
        """Secure file download endpoint allowing downloads from workspace or temporary directories."""
        import tempfile
        clean_file = file.strip()
        file_path = Path(clean_file)
        if not file_path.is_absolute():
            file_path = (Path(".") / clean_file).resolve()
        else:
            file_path = file_path.resolve()

        workspace_dir = Path(".").resolve()
        temp_dir = Path(tempfile.gettempdir()).resolve()

        is_safe = False
        try:
            file_path.relative_to(workspace_dir)
            is_safe = True
        except ValueError:
            try:
                file_path.relative_to(temp_dir)
                is_safe = True
            except ValueError:
                is_safe = False

        if not is_safe:
            raise HTTPException(status_code=403, detail="Access denied: file outside allowed directory.")

        if not file_path.exists() or not file_path.is_file():
            raise HTTPException(status_code=404, detail=f"File not found: {file_path.name}")

        media_type = "application/octet-stream"
        if file_path.suffix == ".zip":
            media_type = "application/zip"
        elif file_path.suffix in [".xml", ".fcpxml"]:
            media_type = "application/xml"
        elif file_path.suffix in [".json", ".otio"]:
            media_type = "application/json"
        elif file_path.suffix == ".kdenlive":
            media_type = "application/xml"
        elif file_path.suffix == ".mp4":
            media_type = "video/mp4"

        return FileResponse(
            file_path,
            media_type=media_type,
            filename=file_path.name
        )

    @app.get("/api/video/stream/{ep_id}")
    @app.get("/api/video/stream")
    async def stream_video(
        request: Request,
        ep_id: Optional[int] = None,
        episode_id: Optional[int] = Query(None)
    ):
        """Streams MP4 video with HTTP 206 Partial Content byte-range support for fast in-browser scrubbing."""
        target_id = resolve_target_id(ep_id, episode_id, 1)
        state = store.load_state(target_id)
        video_path = None

        if state and state.video_file:
            p = Path(state.video_file)
            if p.exists():
                video_path = p
            elif (Path("output") / f"episode_{target_id:02d}_project_bundle" / "media" / p.name).exists():
                video_path = Path("output") / f"episode_{target_id:02d}_project_bundle" / "media" / p.name
            elif (Path("input") / p.name).exists():
                video_path = Path("input") / p.name
            elif (Path("input/uploads") / p.name).exists():
                video_path = Path("input/uploads") / p.name

        if not video_path:
            ep_config = config_mgr.get_episode_config(target_id)
            if ep_config and ep_config.video_file:
                p = Path(ep_config.video_file)
                if p.exists():
                    video_path = p
                elif (Path("output") / f"episode_{target_id:02d}_project_bundle" / "media" / p.name).exists():
                    video_path = Path("output") / f"episode_{target_id:02d}_project_bundle" / "media" / p.name
                elif (Path("input") / p.name).exists():
                    video_path = Path("input") / p.name
                elif (Path("input/uploads") / p.name).exists():
                    video_path = Path("input/uploads") / p.name

        if not video_path or not video_path.exists():
            raise HTTPException(status_code=404, detail=f"Video file for Episode {target_id} not found.")

        file_size = video_path.stat().st_size
        range_header = request.headers.get("range")

        if not range_header:
            return FileResponse(video_path, media_type="video/mp4")

        try:
            range_str = range_header.replace("bytes=", "").strip()
            parts = range_str.split("-")
            start = int(parts[0]) if parts[0] else 0
            end = int(parts[1]) if len(parts) > 1 and parts[1] else file_size - 1
            if end >= file_size:
                end = file_size - 1
            if start > end or start >= file_size:
                raise HTTPException(status_code=416, detail="Requested range not satisfiable")
        except (ValueError, IndexError):
            return FileResponse(video_path, media_type="video/mp4")

        content_length = (end - start) + 1
        chunk_size = 512 * 1024  # 512 KB

        def file_iterator():
            with open(video_path, "rb") as f:
                f.seek(start)
                remaining = content_length
                while remaining > 0:
                    read_len = min(chunk_size, remaining)
                    chunk = f.read(read_len)
                    if not chunk:
                        break
                    remaining -= len(chunk)
                    yield chunk

        headers = {
            "Content-Range": f"bytes {start}-{end}/{file_size}",
            "Accept-Ranges": "bytes",
            "Content-Length": str(content_length),
            "Content-Type": "video/mp4",
        }
        return StreamingResponse(file_iterator(), status_code=206, headers=headers)

    @app.get("/api/files")
    async def list_input_files():
        """Lists available MP4 and VTT files in input/ and input/uploads/."""
        input_dir = Path("input")
        uploads_dir = Path("input/uploads")
        input_dir.mkdir(exist_ok=True)
        uploads_dir.mkdir(exist_ok=True)

        videos = set()
        transcripts = set()

        for d in [input_dir, uploads_dir]:
            for ext in ["*.mp4", "*.mov", "*.mkv", "*.webm"]:
                for f in d.glob(ext):
                    rel = f.relative_to(Path("."))
                    videos.add(str(rel))
            for f in d.glob("*.vtt"):
                rel = f.relative_to(Path("."))
                transcripts.add(str(rel))

        return {
            "videos": sorted(list(videos)),
            "transcripts": sorted(list(transcripts))
        }

    @app.get("/api/episodes")
    async def list_episodes():
        """Lists configured episodes and review status across series config and stored states."""
        series = config_mgr.load_series_config()
        episodes_status = []
        seen_ids = set()

        for ep in series.episodes:
            seen_ids.add(ep.episode_id)
            state = store.load_state(ep.episode_id)
            has_state = state is not None
            metrics = store.calculate_metrics(state) if state else None

            episodes_status.append({
                "episode_id": ep.episode_id,
                "title": ep.title,
                "series_name": ep.series_name,
                "video_file": ep.video_file,
                "vtt_file": ep.vtt_file,
                "has_state": has_state,
                "is_finalized": state.is_finalized if state else False,
                "metrics": metrics
            })

        # Also discover dynamically ingested episodes stored in cache
        cache_episodes_dir = Path("cache/episodes")
        if cache_episodes_dir.exists():
            for sf in sorted(cache_episodes_dir.glob("ep_*_review_state.json")):
                try:
                    eid = int(sf.stem.split("_")[1])
                    if eid not in seen_ids:
                        seen_ids.add(eid)
                        st = store.load_state(eid)
                        if st:
                            episodes_status.append({
                                "episode_id": eid,
                                "title": st.title or f"Episode {eid}",
                                "series_name": st.series_name or "Webinar Series",
                                "video_file": st.video_file,
                                "vtt_file": st.vtt_file,
                                "has_state": True,
                                "is_finalized": st.is_finalized,
                                "metrics": store.calculate_metrics(st)
                            })
                except Exception:
                    pass

        episodes_status.sort(key=lambda x: x["episode_id"])
        return {
            "series_name": series.series_name,
            "episodes": episodes_status
        }

    @app.post("/api/ingest")
    async def ingest_and_analyze(req: IngestRequest):
        """
        Direct GUI Ingestion Endpoint:
        Ingests VTT, detects mechanical silence & stutters, queries Gemini, and creates initial Review State.
        """
        # 0. Resolve VTT and Video paths flexibly
        vtt_path = Path(req.vtt_file)
        if not vtt_path.exists():
            if (Path("input") / vtt_path.name).exists():
                vtt_path = Path("input") / vtt_path.name
            elif (Path("input/uploads") / vtt_path.name).exists():
                vtt_path = Path("input/uploads") / vtt_path.name
            else:
                raise HTTPException(status_code=400, detail=f"VTT file not found: {req.vtt_file}")

        video_path = Path(req.video_file)
        if not video_path.exists():
            if (Path("input") / video_path.name).exists():
                video_path = Path("input") / video_path.name
            elif (Path("input/uploads") / video_path.name).exists():
                video_path = Path("input/uploads") / video_path.name
            else:
                raise HTTPException(status_code=400, detail=f"Video file not found: {req.video_file}")

        # 1. Parse VTT
        parser = VTTParser(str(vtt_path))
        cues = parser.parse()
        if not cues:
            raise HTTPException(status_code=400, detail="No cues found in WebVTT transcript.")

        total_duration = cues[-1].end_sec

        # 2. Extract Mechanical Cuts (Dead air + stutters)
        mechanical_cuts = parser.detect_mechanical_cuts(
            cues,
            min_silence_sec=req.min_silence_sec,
            detect_stutters=True
        )

        # 3. Format Transcript with Pause Annotations
        editorial_text = parser.generate_editorial_transcript_text(cues, annotate_pauses=True)

        # 4. Invoke Gemini with selected editorial mode
        analyzer = GeminiAnalyzer()
        analysis = analyzer.analyze_transcript(
            episode_id=req.episode_id,
            formatted_transcript=editorial_text,
            series_title=req.series_name,
            episode_title=req.title,
            editorial_mode=req.editorial_mode,
            mechanical_cuts=mechanical_cuts,
            force_refresh=req.force
        )

        # 5. Persist Episode Config
        ep_config = EpisodeConfig(
            episode_id=req.episode_id,
            title=req.title,
            series_name=req.series_name,
            primary_speaker=req.primary_speaker,
            primary_speaker_title=req.primary_speaker_title,
            video_file=str(video_path),
            vtt_file=str(vtt_path),
            output_dir="output",
            default_padding_sec=0.25,
            skip_asset_generation=req.skip_asset_generation
        )
        config_mgr.upsert_episode_config(ep_config)

        # 6. Initialize Review State
        state = EpisodeReviewState(
            episode_id=req.episode_id,
            title=req.title,
            series_name=req.series_name,
            video_file=str(video_path),
            vtt_file=str(vtt_path),
            total_duration_sec=total_duration,
            padding_sec=0.25,
            skip_asset_generation=req.skip_asset_generation,
            cuts=analysis.cuts,
            chapters=analysis.chapters,
            speakers=analysis.speakers,
            summary=analysis.summary,
            is_finalized=False
        )

        store.save_state(state)
        metrics = store.calculate_metrics(state)

        return {
            "status": "success",
            "message": f"Episode {req.episode_id} analyzed successfully!",
            "episode_id": req.episode_id,
            "metrics": metrics,
            "state": state.model_dump()
        }

    @app.get("/api/session")
    async def get_session(ep_id: Optional[int] = Query(None, alias="episode_id")):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail=f"Review state for Episode {target_id} not found.")

        ep_config = config_mgr.get_episode_config(target_id)
        metrics = store.calculate_metrics(state)

        return {
            "episode_id": target_id,
            "title": ep_config.title if ep_config else f"Episode {target_id}",
            "series_name": ep_config.series_name if ep_config else "Webinar Series",
            "state": state.model_dump(),
            "metrics": metrics
        }

    @app.post("/api/cuts/toggle")
    async def toggle_cut(req: ToggleCutRequest, ep_id: Optional[int] = Query(None, alias="episode_id")):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        new_status = store.toggle_cut_approval(state, req.cut_id, req.approved)
        metrics = store.calculate_metrics(state)
        return {"cut_id": req.cut_id, "approved": new_status, "metrics": metrics}

    @app.post("/api/cuts/bulk")
    async def bulk_cuts(req: BulkCutRequest, ep_id: Optional[int] = Query(None, alias="episode_id")):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        store.bulk_set_approval(state, req.category, req.approved)
        metrics = store.calculate_metrics(state)
        return {"metrics": metrics, "message": "Bulk cut update applied successfully"}

    @app.post("/api/cuts/add")
    async def add_cut_endpoint(req: AddCutRequest, ep_id: Optional[int] = Query(None, alias="episode_id")):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        cat_str = (req.category or "CUSTOM").upper()
        category = CutCategory.CUSTOM
        if cat_str == "TECHNICAL":
            category = CutCategory.TECHNICAL
        elif cat_str == "SEMANTIC":
            category = CutCategory.SEMANTIC

        new_cut = store.add_cut(
            state=state,
            start_sec=req.start_sec,
            end_sec=req.end_sec,
            category=category,
            reason=req.reason or "Custom cut selection",
            transcript_snippet=req.transcript_snippet or "",
            approved=req.approved
        )
        metrics = store.calculate_metrics(state)
        return {
            "status": "success",
            "cut": new_cut.model_dump(),
            "metrics": metrics,
            "message": f"Added custom cut #{new_cut.id} ({new_cut.start_sec:.2f}s - {new_cut.end_sec:.2f}s)"
        }

    @app.post("/api/cuts/delete")
    @app.delete("/api/cuts/{cut_id}")
    async def delete_cut_endpoint(
        cut_id: Optional[int] = None,
        req: Optional[DeleteCutRequest] = None,
        ep_id: Optional[int] = Query(None, alias="episode_id")
    ):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        target_cut_id = cut_id or (req.cut_id if req else None)
        if target_cut_id is None:
            raise HTTPException(status_code=400, detail="cut_id is required")

        deleted = store.delete_cut(state, target_cut_id)
        if not deleted:
            raise HTTPException(status_code=404, detail=f"Cut #{target_cut_id} not found")

        metrics = store.calculate_metrics(state)
        return {
            "status": "success",
            "deleted_cut_id": target_cut_id,
            "metrics": metrics,
            "message": f"Deleted cut #{target_cut_id}"
        }

    @app.post("/api/settings")
    async def update_settings(req: UpdateSettingsRequest, ep_id: Optional[int] = Query(None, alias="episode_id")):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        store.update_settings(
            state,
            padding_sec=req.padding_sec,
            skip_asset_generation=req.skip_asset_generation
        )
        metrics = store.calculate_metrics(state)
        return {"metrics": metrics, "settings": {
            "padding_sec": state.padding_sec,
            "skip_asset_generation": state.skip_asset_generation
        }}

    @app.post("/api/finalize")
    async def finalize_session(
        ep_id: Optional[int] = Query(None, alias="episode_id"),
        punch_in: bool = Query(True),
        format: str = Query("kdenlive", description="Timeline format: 'kdenlive', 'fcpxml', 'otio', 'both', or 'all'"),
        bundle: bool = Query(False, description="Package into self-contained .zip project bundle"),
        bundle_mode: str = Query("full", description="'full' or 'lightweight'")
    ):
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail="State not found")

        ep_config = config_mgr.get_episode_config(target_id)
        series_config = config_mgr.load_series_config()
        output_dir = Path(ep_config.output_dir if ep_config else "output")
        output_dir.mkdir(parents=True, exist_ok=True)

        # 1. Generate Assets (if enabled)
        lower_thirds_data = []
        rendered_assets = []

        if not state.skip_asset_generation:
            asset_gen = AssetGenerator(template_path=series_config.default_template_svg)
            speakers_to_render = state.speakers or []

            if not speakers_to_render and ep_config and ep_config.primary_speaker:
                from core.models import SpeakerIntro
                speakers_to_render = [
                    SpeakerIntro(
                        speaker_name=ep_config.primary_speaker,
                        speaker_title=ep_config.primary_speaker_title,
                        timestamp_sec=10.0,
                        duration_sec=6.0
                    )
                ]

            for sp in speakers_to_render:
                sanitized_name = "".join(c if c.isalnum() else "_" for c in sp.speaker_name).lower()
                asset_png = output_dir / "assets" / f"ep{target_id:02d}_lt_{sanitized_name}.png"
                asset_gen.render_lower_third(
                    speaker_name=sp.speaker_name,
                    speaker_title=sp.speaker_title,
                    output_png_path=str(asset_png),
                    series_name=ep_config.series_name if ep_config else "Webinar Series",
                    episode_title=ep_config.title if ep_config else f"Episode {target_id}"
                )
                lower_thirds_data.append((sp, str(asset_png.resolve())))
                rendered_assets.append(str(asset_png))

        # 2. Build Timeline Project based on requested format
        chosen_format = format.lower().strip()
        otio_filename = None
        kdenlive_filename = None
        fcpxml_filename = None
        project_title = state.title or (f"Episode {target_id:02d} - {ep_config.title}" if ep_config else f"Episode {target_id:02d}")
        resolved_media_path = str(Path(state.video_file).resolve())
        if not Path(resolved_media_path).exists() and (Path("input") / Path(state.video_file).name).exists():
            resolved_media_path = str((Path("input") / Path(state.video_file).name).resolve())
        elif not Path(resolved_media_path).exists() and (Path("input/uploads") / Path(state.video_file).name).exists():
            resolved_media_path = str((Path("input/uploads") / Path(state.video_file).name).resolve())

        # Always package directly into a self-contained portable project bundle (no loose duplicate files)
        pack_formats = [chosen_format] if chosen_format not in ["both", "all"] else (["kdenlive", "otio"] if chosen_format == "both" else ["kdenlive", "fcpxml", "otio"])
        packager = ProjectPackager(fps=30.0)
        pack_res = packager.create_bundle(
            state=state,
            output_dir=output_dir,
            project_title=project_title,
            project_slug=f"episode_{target_id:02d}",
            video_source_path=resolved_media_path,
            lower_thirds=lower_thirds_data if not state.skip_asset_generation else None,
            formats=pack_formats,
            punch_in=punch_in,
            bundle_mode=bundle_mode
        )

        kdenlive_filename = pack_res["generated_files"].get("kdenlive")
        otio_filename = pack_res["generated_files"].get("otio")
        fcpxml_filename = pack_res["generated_files"].get("fcpxml")
        youtube_file = pack_res["generated_files"].get("youtube")
        bundle_file = pack_res["zip_path"]
        bundle_download_url = f"/api/download?file={bundle_file}"
        bundle_size_bytes = pack_res["zip_size_bytes"]

        if pack_res.get("dest_video"):
            state.video_file = pack_res["dest_video"]

        # Mark finalized
        state.is_finalized = True
        store.save_state(state)
        metrics = store.calculate_metrics(state)

        return {
            "status": "success",
            "message": f"Project assembled successfully ({chosen_format}) with synchronized Audio & Video!",
            "format": chosen_format,
            "kdenlive_file": kdenlive_filename,
            "kdenlive_download_url": f"/api/download?file={kdenlive_filename}" if kdenlive_filename else None,
            "otio_file": otio_filename,
            "otio_download_url": f"/api/download?file={otio_filename}" if otio_filename else None,
            "fcpxml_file": fcpxml_filename,
            "fcpxml_download_url": f"/api/download?file={fcpxml_filename}" if fcpxml_filename else None,
            "bundle_file": bundle_file,
            "bundle_download_url": bundle_download_url,
            "bundle_size_bytes": bundle_size_bytes,
            "youtube_file": str(youtube_file),
            "rendered_assets": rendered_assets,
            "metrics": metrics
        }

    @app.post("/api/render")
    async def render_rough_cut(
        ep_id: Optional[int] = Query(None, alias="episode_id"),
        quality: str = Query("draft")
    ):
        """Headless FFmpeg rough-cut rendering with 10ms audio pop-prevention crossfades."""
        target_id = resolve_target_id(ep_id, None, 1)
        state = store.load_state(target_id)
        if not state:
            raise HTTPException(status_code=404, detail=f"State for Episode {target_id} not found")

        ep_config = config_mgr.get_episode_config(target_id)
        series_config = config_mgr.load_series_config()
        output_dir = Path(ep_config.output_dir if ep_config else "output")
        output_dir.mkdir(parents=True, exist_ok=True)

        resolved_media_path = str(Path(state.video_file).resolve())
        if not Path(resolved_media_path).exists() and (Path("input") / Path(state.video_file).name).exists():
            resolved_media_path = str((Path("input") / Path(state.video_file).name).resolve())
        elif not Path(resolved_media_path).exists() and (Path("input/uploads") / Path(state.video_file).name).exists():
            resolved_media_path = str((Path("input/uploads") / Path(state.video_file).name).resolve())

        # Lower-third overlays
        lower_thirds_data = []
        if not state.skip_asset_generation:
            asset_gen = AssetGenerator(template_path=series_config.default_template_svg)
            speakers = state.speakers or []
            if not speakers and ep_config and ep_config.primary_speaker:
                from core.models import SpeakerIntro
                speakers = [
                    SpeakerIntro(
                        speaker_name=ep_config.primary_speaker,
                        speaker_title=ep_config.primary_speaker_title,
                        timestamp_sec=10.0,
                        duration_sec=6.0
                    )
                ]
            for sp in speakers:
                sanitized_name = "".join(c if c.isalnum() else "_" for c in sp.speaker_name).lower()
                asset_png = output_dir / "assets" / f"ep{target_id:02d}_lt_{sanitized_name}.png"
                asset_gen.render_lower_third(
                    speaker_name=sp.speaker_name,
                    speaker_title=sp.speaker_title,
                    output_png_path=str(asset_png),
                    series_name=ep_config.series_name if ep_config else "Webinar Series",
                    episode_title=ep_config.title if ep_config else f"Episode {target_id}"
                )
                lower_thirds_data.append((sp, str(asset_png.resolve())))

        renderer = FFmpegRenderer()
        out_mp4 = output_dir / f"episode_{target_id:02d}_rough_cut.mp4"
        try:
            rendered_path = renderer.render_rough_cut(
                media_path=resolved_media_path,
                total_duration_sec=state.total_duration_sec,
                cuts=state.cuts,
                padding_sec=state.padding_sec,
                lower_thirds=lower_thirds_data if not state.skip_asset_generation else None,
                output_path=str(out_mp4),
                quality=quality
            )
        except Exception as err:
            raise HTTPException(status_code=500, detail=str(err))

        metrics = store.calculate_metrics(state)
        return {
            "status": "success",
            "message": f"Rough cut MP4 rendered successfully ({quality})!",
            "output_file": rendered_path,
            "duration": seconds_to_timestamp(metrics['final_duration_sec']),
            "metrics": metrics
        }

    # Mount frontend and static assets
    if (frontend_dist_dir / "assets").exists():
        app.mount("/assets", StaticFiles(directory=str(frontend_dist_dir / "assets")), name="frontend_assets")

    if static_dir.exists():
        app.mount("/static", StaticFiles(directory=str(static_dir)), name="static")

    return app
