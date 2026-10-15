"""
Unit tests for Timeline Builder and Cut-to-Keep inversion algorithms.
"""

import pytest
from pathlib import Path
import opentimelineio as otio
from core.models import CutSegment, CutCategory, SpeakerIntro
from core.timeline_builder import (
    calculate_keep_ranges,
    map_source_time_to_timeline,
    TimelineBuilder
)


def test_calculate_keep_ranges_with_padding():
    # Video total duration = 100s
    # Cut from 20s to 30s. With 0.25s padding: cut is 20.25 to 29.75.
    # Keep 1: 0.0 -> 20.25
    # Keep 2: 29.75 -> 100.0
    cuts = [
        CutSegment(
            id=1,
            start_sec=20.0,
            end_sec=30.0,
            duration_sec=10.0,
            category=CutCategory.TECHNICAL,
            reason="Dead air",
            approved=True
        )
    ]

    keeps = calculate_keep_ranges(cuts, total_duration_sec=100.0, padding_sec=0.25)
    assert len(keeps) == 2
    assert keeps[0] == (0.0, 20.25)
    assert keeps[1] == (29.75, 100.0)


def test_calculate_keep_ranges_unapproved_cut():
    # Cut is not approved (approved=False), so whole 100s is kept
    cuts = [
        CutSegment(
            id=1,
            start_sec=20.0,
            end_sec=30.0,
            duration_sec=10.0,
            category=CutCategory.SEMANTIC,
            reason="Tangent",
            approved=False
        )
    ]

    keeps = calculate_keep_ranges(cuts, total_duration_sec=100.0, padding_sec=0.25)
    assert len(keeps) == 1
    assert keeps[0] == (0.0, 100.0)


def test_calculate_keep_ranges_overlapping_cuts():
    # Two overlapping cuts: 10->20 and 15->25
    cuts = [
        CutSegment(id=1, start_sec=10.0, end_sec=20.0, duration_sec=10.0, category=CutCategory.TECHNICAL, reason="", approved=True),
        CutSegment(id=2, start_sec=15.0, end_sec=25.0, duration_sec=10.0, category=CutCategory.SEMANTIC, reason="", approved=True),
    ]

    # With padding 0.0s for simplicity:
    keeps = calculate_keep_ranges(cuts, total_duration_sec=50.0, padding_sec=0.0)
    assert len(keeps) == 2
    assert keeps[0] == (0.0, 10.0)
    assert keeps[1] == (25.0, 50.0)


def test_map_source_time_to_timeline():
    keeps = [(0.0, 20.0), (30.0, 60.0)]
    # Source at 10s falls in first keep -> timeline 10s
    assert map_source_time_to_timeline(10.0, keeps) == 10.0

    # Source at 25s falls in cut between 20 and 30 -> None
    assert map_source_time_to_timeline(25.0, keeps) is None

    # Source at 35s falls in second keep (offset 5s from 30) -> timeline 20 + 5 = 25s
    assert map_source_time_to_timeline(35.0, keeps) == 25.0


def test_build_otio_timeline(tmp_path):
    builder = TimelineBuilder(fps=30.0)
    cuts = [
        CutSegment(id=1, start_sec=10.0, end_sec=20.0, duration_sec=10.0, category=CutCategory.TECHNICAL, reason="", approved=True)
    ]
    out_file = tmp_path / "test.otio"

    timeline = builder.build_timeline(
        timeline_name="Test Episode",
        media_path="/path/to/video.mp4",
        total_duration_sec=60.0,
        cuts=cuts,
        padding_sec=0.0,
        output_path=str(out_file)
    )

    assert out_file.exists()
    assert len(timeline.tracks) == 2
    video_track = timeline.tracks[0]
    audio_track = timeline.tracks[1]
    assert video_track.kind == otio.schema.TrackKind.Video
    assert audio_track.kind == otio.schema.TrackKind.Audio
    assert len(video_track) == 2  # 0->10 and 20->60
    assert len(audio_track) == 2  # 0->10 and 20->60

    # Verify OTIO can read back the file
    loaded_tl = otio.adapters.read_from_file(str(out_file))
    assert loaded_tl.name == "Test Episode"
    assert len(loaded_tl.tracks) == 2

    # Verify available_range is set on media references (required for NLE audio import)
    for track in timeline.tracks:
        for clip in track:
            if hasattr(clip, 'media_reference') and clip.media_reference:
                ref = clip.media_reference
                assert ref.available_range is not None, f"Clip {clip.name} missing available_range"
                assert ref.available_range.duration.value == int(round(60.0 * 30.0)), (
                    f"Clip {clip.name} available_range duration mismatch"
                )

