"""
Tests for FFmpegRenderer direct rough-cut MP4 export.
"""

from pathlib import Path
from core.ffmpeg_renderer import FFmpegRenderer
from core.models import CutSegment, CutCategory, SpeakerIntro


def test_ffmpeg_render_rough_cut(tmp_path):
    renderer = FFmpegRenderer()
    out_file = tmp_path / "rendered_test.mp4"

    cuts = [
        CutSegment(
            id=1,
            start_sec=5.0,
            end_sec=10.0,
            duration_sec=5.0,
            category=CutCategory.TECHNICAL,
            reason="Silence",
            approved=True
        )
    ]

    rendered_path = renderer.render_rough_cut(
        media_path="input/episode_01_test.mp4",
        total_duration_sec=15.0,
        cuts=cuts,
        padding_sec=0.25,
        output_path=str(out_file),
        quality="draft",
        crossfade_ms=10.0
    )

    assert Path(rendered_path).exists()
    assert Path(rendered_path).stat().st_size > 1000
