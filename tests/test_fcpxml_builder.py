"""
Tests for FCPXMLBuilder generating Apple Final Cut Pro XML for DaVinci Resolve & Premiere Pro.
"""

import xml.etree.ElementTree as ET
from pathlib import Path
from core.fcpxml_builder import FCPXMLBuilder
from core.models import CutSegment, CutCategory, SpeakerIntro


def test_build_fcpxml_structure(tmp_path):
    builder = FCPXMLBuilder(fps=30.0)
    out_file = tmp_path / "test_project.fcpxml"

    cuts = [
        CutSegment(
            id=1,
            start_sec=10.0,
            end_sec=20.0,
            duration_sec=10.0,
            category=CutCategory.TECHNICAL,
            reason="Silence",
            approved=True
        )
    ]
    speakers = [
        (SpeakerIntro(speaker_name="Alex Rivera", speaker_title="Architect", timestamp_sec=5.0, duration_sec=6.0),
         str(tmp_path / "lt_alex.png"))
    ]

    result = builder.build_fcpxml(
        project_name="Test Webinar Episode",
        media_path="input/episode_01_test.mp4",
        total_duration_sec=60.0,
        cuts=cuts,
        padding_sec=0.25,
        lower_thirds=speakers,
        output_path=str(out_file)
    )

    assert Path(result).exists()

    tree = ET.parse(result)
    root = tree.getroot()
    assert root.tag == "xmeml"
    assert root.attrib.get("version") == "5"

    sequence = root.find("sequence")
    assert sequence is not None
    assert sequence.find("name").text == "Test Webinar Episode"

    media = sequence.find("media")
    video = media.find("video")
    audio = media.find("audio")
    assert video is not None
    assert audio is not None

    # Check tracks: Video has 2 tracks (Master Video and Overlay), Audio has 1 track
    video_tracks = video.findall("track")
    assert len(video_tracks) == 2

    # Check that clipitems exist on video track 1
    clipitems = video_tracks[0].findall("clipitem")
    assert len(clipitems) == 2  # Two keep segments around the cut
