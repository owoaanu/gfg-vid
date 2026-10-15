"""
Project Packager for Self-Contained Multi-NLE Timelines.
Bundles .kdenlive, .fcpxml, .otio timelines, media, assets, and metadata into portable .zip archives.
Ensures all internal media references are relative so teammates can open projects without missing media errors.
"""

import os
import shutil
import zipfile
from pathlib import Path
from typing import List, Tuple, Optional, Dict, Any

from core.models import EpisodeReviewState, SpeakerIntro
from core.kdenlive_builder import KdenliveBuilder
from core.fcpxml_builder import FCPXMLBuilder
from core.timeline_builder import TimelineBuilder


class ProjectPackager:
    def __init__(self, fps: float = 30.0):
        self.fps = fps

    def create_bundle(
        self,
        state: EpisodeReviewState,
        output_dir: str | Path,
        project_title: Optional[str] = None,
        project_slug: Optional[str] = None,
        video_source_path: Optional[str | Path] = None,
        lower_thirds: Optional[List[Tuple[SpeakerIntro, str]]] = None,
        formats: Optional[List[str]] = None,
        punch_in: bool = True,
        bundle_mode: str = "full"  # "full" or "lightweight"
    ) -> Dict[str, Any]:
        """
        Creates a self-contained portable project directory and compresses it into a .zip archive.

        Structure:
          {project_slug}_bundle/
          ├── {project_slug}.kdenlive
          ├── {project_slug}.fcpxml
          ├── {project_slug}.otio
          ├── media/
          │   └── {video_filename}
          ├── assets/
          │   └── {lower_third_assets...}
          ├── metadata/
          │   ├── youtube_chapters.txt
          │   └── review_state.json
          └── README_FOR_EDITORS.md
        """
        output_dir = Path(output_dir)
        output_dir.mkdir(parents=True, exist_ok=True)

        if not formats:
            formats = ["kdenlive", "fcpxml", "otio"]

        title = project_title or state.title or f"Episode {state.episode_id:02d}"
        slug = project_slug or f"episode_{state.episode_id:02d}"

        bundle_dir_name = f"{slug}_project_bundle"
        bundle_dir = output_dir / bundle_dir_name
        media_dir = bundle_dir / "media"
        assets_dir = bundle_dir / "assets"
        meta_dir = bundle_dir / "metadata"

        bundle_dir.mkdir(parents=True, exist_ok=True)
        media_dir.mkdir(parents=True, exist_ok=True)
        assets_dir.mkdir(parents=True, exist_ok=True)
        meta_dir.mkdir(parents=True, exist_ok=True)

        # Clear old generated files from previous exports, while preserving media_dir files
        for f in bundle_dir.iterdir():
            if f.is_file():
                f.unlink()
        for f in assets_dir.iterdir():
            if f.is_file():
                f.unlink()

        # 1. Resolve source video file
        src_video = None
        if video_source_path:
            src_video = Path(video_source_path)
        elif state.video_file:
            src_video = Path(state.video_file)

        if src_video and not src_video.exists():
            if (media_dir / src_video.name).exists():
                src_video = media_dir / src_video.name
            elif (Path("input") / src_video.name).exists():
                src_video = Path("input") / src_video.name
            elif (Path("input/uploads") / src_video.name).exists():
                src_video = Path("input/uploads") / src_video.name

        video_filename = src_video.name if src_video else f"{slug}.mp4"
        dest_video = media_dir / video_filename
        rel_media_path = f"media/{video_filename}"

        if bundle_mode == "full" and src_video and src_video.exists():
            # If src_video is already dest_video, do nothing
            if src_video.resolve() != dest_video.resolve():
                if dest_video.exists():
                    dest_video.unlink()

                # If uploaded file, move it directly into the package to avoid having duplicate copies on disk
                is_uploaded = "uploads" in src_video.parts or "input/uploads" in str(src_video)
                if is_uploaded:
                    shutil.move(str(src_video), str(dest_video))
                else:
                    # For existing files, try hardlinking to use 0 extra bytes; fallback to copy if cross-filesystem
                    try:
                        os.link(str(src_video), str(dest_video))
                    except (OSError, AttributeError):
                        shutil.copy2(str(src_video), str(dest_video))

            state.video_file = str(dest_video)
        else:
            # Create a clear instruction file for lightweight bundles
            placeholder_path = media_dir / f"PLACE_{video_filename}_HERE.txt"
            with open(placeholder_path, "w", encoding="utf-8") as f:
                f.write(
                    f"=== Video Media Placement ===\n\n"
                    f"To connect media seamlessly, place your source video file named:\n"
                    f"  {video_filename}\n\n"
                    f"directly inside this 'media/' folder.\n"
                    f"All timeline project files (.kdenlive, .fcpxml, .otio) reference this relative path.\n"
                )

        # Move or link uploaded VTT transcript into metadata/ to avoid leftover uploads
        if state.vtt_file:
            src_vtt = Path(state.vtt_file)
            if not src_vtt.exists() and (Path("input/uploads") / src_vtt.name).exists():
                src_vtt = Path("input/uploads") / src_vtt.name

            if src_vtt.exists():
                dest_vtt = meta_dir / src_vtt.name
                if src_vtt.resolve() != dest_vtt.resolve():
                    if dest_vtt.exists():
                        dest_vtt.unlink()
                    if "uploads" in src_vtt.parts or "input/uploads" in str(src_vtt):
                        shutil.move(str(src_vtt), str(dest_vtt))
                    else:
                        try:
                            os.link(str(src_vtt), str(dest_vtt))
                        except (OSError, AttributeError):
                            shutil.copy2(str(src_vtt), str(dest_vtt))
                state.vtt_file = str(dest_vtt)

        # 2. Bundle lower third assets
        bundle_lower_thirds: List[Tuple[SpeakerIntro, str]] = []
        if lower_thirds:
            for speaker, png_path in lower_thirds:
                p = Path(png_path)
                if p.exists():
                    dest_png = assets_dir / p.name
                    shutil.copy2(p, dest_png)
                    bundle_lower_thirds.append((speaker, f"assets/{p.name}"))
                else:
                    bundle_lower_thirds.append((speaker, f"assets/{p.name}"))

        # 3. Generate Timeline Projects with relative paths
        generated_files: Dict[str, str] = {}

        if "kdenlive" in formats or "both" in formats or "all" in formats:
            kdenlive_path = bundle_dir / f"{slug}.kdenlive"
            k_builder = KdenliveBuilder(fps=self.fps)
            k_builder.build_project(
                project_name=title,
                media_path=rel_media_path,
                total_duration_sec=state.total_duration_sec,
                cuts=state.cuts,
                padding_sec=state.padding_sec,
                punch_in=punch_in,
                lower_thirds=bundle_lower_thirds if bundle_lower_thirds else None,
                output_path=str(kdenlive_path),
                relative_paths=True
            )
            generated_files["kdenlive"] = str(kdenlive_path)

        if "fcpxml" in formats or "all" in formats:
            fcpxml_path = bundle_dir / f"{slug}.fcpxml"
            fcpxml_builder = FCPXMLBuilder(fps=self.fps)
            fcpxml_builder.build_fcpxml(
                project_name=title,
                media_path=rel_media_path,
                total_duration_sec=state.total_duration_sec,
                cuts=state.cuts,
                padding_sec=state.padding_sec,
                lower_thirds=bundle_lower_thirds if bundle_lower_thirds else None,
                output_path=str(fcpxml_path),
                relative_paths=True
            )
            generated_files["fcpxml"] = str(fcpxml_path)

        if "otio" in formats or "both" in formats or "all" in formats:
            otio_path = bundle_dir / f"{slug}.otio"
            otio_builder = TimelineBuilder(fps=self.fps)
            otio_builder.build_timeline(
                timeline_name=title,
                media_path=rel_media_path,
                total_duration_sec=state.total_duration_sec,
                cuts=state.cuts,
                padding_sec=state.padding_sec,
                punch_in=punch_in,
                lower_thirds=bundle_lower_thirds if bundle_lower_thirds else None,
                output_path=str(otio_path),
                relative_paths=True
            )
            generated_files["otio"] = str(otio_path)

        # 4. Generate Metadata Files
        youtube_file = meta_dir / "youtube_chapters.txt"
        with open(youtube_file, "w", encoding="utf-8") as f:
            f.write(f"=== {title} ===\n\n")
            if state.summary:
                f.write(f"ABOUT THIS EPISODE:\n{state.summary}\n\n")
            f.write("TIMESTAMPS / CHAPTERS:\n")
            for ch in state.chapters:
                f.write(f"{ch.time_str} {ch.title}\n")
        generated_files["youtube"] = str(youtube_file)

        review_state_file = meta_dir / "review_state.json"
        with open(review_state_file, "w", encoding="utf-8") as f:
            f.write(state.model_dump_json(indent=2))
        generated_files["review_state"] = str(review_state_file)

        # 5. Generate Editor Documentation
        readme_file = bundle_dir / "README_FOR_EDITORS.md"
        with open(readme_file, "w", encoding="utf-8") as f:
            f.write(self._generate_readme_content(title, slug, video_filename, formats, bundle_mode))

        # 6. Compress into .zip archive
        # 6. Compress into .zip archive
        zip_path = output_dir / f"{bundle_dir_name}.zip"
        with zipfile.ZipFile(zip_path, "w") as zipf:
            for root, dirs, files in os.walk(bundle_dir):
                for file in files:
                    file_path = Path(root) / file
                    arcname = file_path.relative_to(bundle_dir.parent)
                    compress_type = zipfile.ZIP_STORED if file_path.suffix.lower() in [".mp4", ".mov", ".mkv", ".avi"] else zipfile.ZIP_DEFLATED
                    zipf.write(file_path, arcname, compress_type=compress_type)

        return {
            "status": "success",
            "bundle_dir": str(bundle_dir),
            "zip_path": str(zip_path),
            "zip_size_bytes": zip_path.stat().st_size,
            "bundle_mode": bundle_mode,
            "dest_video": str(dest_video) if dest_video.exists() else None,
            "generated_files": generated_files
        }

    def _generate_readme_content(
        self,
        title: str,
        slug: str,
        video_filename: str,
        formats: List[str],
        bundle_mode: str
    ) -> str:
        return f"""# {title} - Self-Contained Project Package

This package contains pre-cut, synchronized multi-track timelines and branding assets ready for video editors.

## Package Contents
- `media/{video_filename}`: Source webinar video ({'included' if bundle_mode == 'full' else 'placeholder - drop your copy here'}).
- `assets/`: Rendered lower-third speaker branding overlays (.png).
- `metadata/youtube_chapters.txt`: YouTube chapter markers and episode summary.
- `metadata/review_state.json`: Full AI & human editorial review decisions.

---

## How to Open in Your Video Editor

### 1. DaVinci Resolve
1. Open DaVinci Resolve and create or open a project.
2. Go to **File -> Import -> Timeline...** (or press `Cmd+Shift+I` / `Ctrl+Shift+I`).
3. Select `{slug}.fcpxml` from this folder.
4. DaVinci will load the sequence with synchronized video and audio tracks, jump cuts, and lower-third overlays.

### 2. Adobe Premiere Pro
1. Open Premiere Pro.
2. Go to **File -> Import...** and select `{slug}.fcpxml`.
3. Premiere will import the sequence bin and create a synchronized timeline.

### 3. Kdenlive
1. Double-click `{slug}.kdenlive` or open Kdenlive and select **File -> Open Project**.
2. All media connects automatically through relative resource paths.

### 4. OpenTimelineIO (.otio)
- Supported by any OTIO-compatible tool or can be converted to other NLE formats via `otioconvert`.

---
*Generated by the Automated Webinar Video Pipeline.*
"""
