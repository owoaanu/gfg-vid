"""
Headless FFmpeg Direct MP4 Video & Audio Renderer.
Slices approved keep intervals, applies 10ms audio pop-prevention crossfades,
and composites vector lower-third branding into a broadcast rough cut MP4.
"""

import subprocess
import shutil
from pathlib import Path
from typing import List, Tuple, Optional
from core.models import CutSegment, SpeakerIntro
from core.timeline_builder import calculate_keep_ranges, map_source_time_to_timeline
from core.vtt_parser import seconds_to_timestamp


class FFmpegRenderer:
    def __init__(self, ffmpeg_bin: str = "ffmpeg"):
        self.ffmpeg_bin = shutil.which(ffmpeg_bin) or "ffmpeg"

    def render_rough_cut(
        self,
        media_path: str,
        total_duration_sec: float,
        cuts: List[CutSegment],
        padding_sec: float = 0.25,
        lower_thirds: Optional[List[Tuple[SpeakerIntro, str]]] = None,
        output_path: Optional[str] = None,
        quality: str = "draft",
        crossfade_ms: float = 10.0
    ) -> str:
        """
        Renders an immediate rough-cut MP4 directly from source video and approved cuts.
        Uses FFmpeg filter_complex for seamless video concatenation and zero-pop audio splicing.
        """
        src_path = Path(media_path).resolve()
        if not src_path.exists():
            raise FileNotFoundError(f"Source media not found: {src_path}")

        keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec=padding_sec)
        if not keeps:
            keeps = [(0.0, total_duration_sec)]

        out_file = Path(output_path) if output_path else Path("output") / f"{src_path.stem}_rough_cut.mp4"
        out_file.parent.mkdir(parents=True, exist_ok=True)

        # Build FFmpeg command inputs
        inputs = ["-i", str(src_path)]
        lt_inputs_map = []  # (input_idx, t_start, t_end)

        if lower_thirds:
            for speaker, png_path in lower_thirds:
                p = Path(png_path).resolve()
                if p.exists():
                    timeline_t = map_source_time_to_timeline(speaker.timestamp_sec, keeps)
                    if timeline_t is not None:
                        input_idx = len(inputs) // 2
                        inputs.extend(["-i", str(p)])
                        lt_inputs_map.append((input_idx, timeline_t, timeline_t + speaker.duration_sec))

        # Build filter_complex string
        filter_parts = []
        n_segments = len(keeps)

        for i, (k_start, k_end) in enumerate(keeps):
            filter_parts.append(
                f"[0:v]trim=start={k_start}:end={k_end},setpts=PTS-STARTPTS[v{i}];"
            )
            # Audio trim with 10ms micro-fade at boundaries to prevent audible pops
            fade_sec = max(0.005, crossfade_ms / 1000.0)
            seg_dur = k_end - k_start
            filter_parts.append(
                f"[0:a]atrim=start={k_start}:end={k_end},asetpts=PTS-STARTPTS,"
                f"afade=t=in:st=0:d={fade_sec},"
                f"afade=t=out:st={max(0, seg_dur - fade_sec)}:d={fade_sec}[a{i}];"
            )

        # Concat all segments (alternating video and audio streams as required by FFmpeg concat filter)
        concat_inputs = "".join(f"[v{i}][a{i}]" for i in range(n_segments))
        if lt_inputs_map:
            filter_parts.append(
                f"{concat_inputs}concat=n={n_segments}:v=1:a=1[v_cat][a_cat];"
            )
        else:
            filter_parts.append(
                f"{concat_inputs}concat=n={n_segments}:v=1:a=1[v_cat][a_cat]"
            )

        current_v = "[v_cat]"

        # Superimpose lower-third overlay PNGs if mapped
        for lt_idx, (inp_idx, t_start, t_end) in enumerate(lt_inputs_map):
            next_v = f"[v_lt_{lt_idx}]"
            semi = "" if lt_idx == len(lt_inputs_map) - 1 else ";"
            filter_parts.append(
                f"{current_v}[{inp_idx}:v]overlay=0:0:enable=between(t\\,{t_start:.2f}\\,{t_end:.2f}){next_v}{semi}"
            )
            current_v = next_v

        filter_complex = "".join(filter_parts)

        # Quality settings
        preset = "ultrafast" if quality == "draft" else "medium"
        crf = "23" if quality == "draft" else "19"

        cmd = [
            self.ffmpeg_bin,
            "-y",
            *inputs,
            "-filter_complex", filter_complex,
            "-map", current_v,
            "-map", "[a_cat]",
            "-c:v", "libx264",
            "-preset", preset,
            "-crf", crf,
            "-c:a", "aac",
            "-b:a", "192k",
            str(out_file)
        ]

        print(f"[*] Executing headless FFmpeg render -> {out_file} (Preset: {preset}, Segments: {n_segments})")
        res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        if res.returncode != 0:
            err_tail = res.stderr[-800:] if len(res.stderr) > 800 else res.stderr
            raise RuntimeError(f"FFmpeg rendering failed (code {res.returncode}):\n{err_tail}")

        return str(out_file)
