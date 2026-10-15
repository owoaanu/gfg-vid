"""
Unit tests for Native Kdenlive MLT XML Builder (Generation 5 Format).
Verifies Gen-5 structure: paired playlists per track, per-track tractors,
sequence tractor with UUID, project tractor, synchronized video/audio tracks,
punch-in transforms, XML conformance, and lower-third overlays.
"""

import pytest
from pathlib import Path
import xml.etree.ElementTree as ET
from core.models import CutSegment, CutCategory, SpeakerIntro
from core.kdenlive_builder import KdenliveBuilder


def test_build_kdenlive_project_structure(tmp_path):
    builder = KdenliveBuilder(fps=30.0, width=1920, height=1080)
    cuts = [
        CutSegment(
            id=1,
            start_sec=10.0,
            end_sec=15.0,
            duration_sec=5.0,
            category=CutCategory.TECHNICAL,
            reason="Technical silence pause",
            approved=True
        ),
        CutSegment(
            id=2,
            start_sec=30.0,
            end_sec=35.0,
            duration_sec=5.0,
            category=CutCategory.SEMANTIC,
            reason="Repeated stutter",
            approved=True
        )
    ]

    out_file = tmp_path / "test_project.kdenlive"
    xml_content = builder.build_project(
        project_name="Test Episode 01",
        media_path="/path/to/media.mp4",
        total_duration_sec=50.0,
        cuts=cuts,
        padding_sec=0.25,
        punch_in=True,
        output_path=str(out_file)
    )

    assert out_file.exists()
    root = ET.fromstring(xml_content)
    assert root.tag == "mlt"

    # Verify root producer points to main_bin
    assert root.attrib.get("producer") == "main_bin"

    # Verify Profile
    profile = root.find("profile")
    assert profile is not None
    assert profile.attrib["width"] == "1920"
    assert profile.attrib["height"] == "1080"
    assert profile.attrib["frame_rate_num"] == "30"

    # Verify Master Producer with audio/video indices, in/out, and kdenlive:id
    producer = root.find("producer[@id='producer0']")
    assert producer is not None
    assert producer.attrib.get("in") == "0"
    assert producer.attrib.get("out") is not None
    props = {p.attrib["name"]: p.text for p in producer.findall("property")}
    assert props.get("audio_index") == "0"
    assert props.get("video_index") == "0"
    assert props.get("mlt_service") == "avformat"
    assert props.get("kdenlive:id") is not None

    # Verify Gen-5 paired playlists: playlist0 (audio A), playlist1 (audio B)
    playlist0 = root.find("playlist[@id='playlist0']")
    assert playlist0 is not None
    p0_props = {p.attrib["name"]: p.text for p in playlist0.findall("property")}
    assert p0_props.get("kdenlive:audio_track") == "1"
    audio_entries = playlist0.findall("entry")
    assert len(audio_entries) == 3  # 3 keep segments between 2 cuts

    playlist1 = root.find("playlist[@id='playlist1']")
    assert playlist1 is not None  # Empty B playlist for mixes

    # Verify Gen-5 paired playlists: playlist2 (video A), playlist3 (video B)
    playlist2 = root.find("playlist[@id='playlist2']")
    assert playlist2 is not None
    video_entries = playlist2.findall("entry")
    assert len(video_entries) == 3

    playlist3 = root.find("playlist[@id='playlist3']")
    assert playlist3 is not None  # Empty B playlist for mixes

    # Verify entries have kdenlive:id
    first_audio_entry = audio_entries[0]
    entry_props = {p.attrib["name"]: p.text for p in first_audio_entry.findall("property")}
    assert "kdenlive:id" in entry_props

    # Verify Punch-In filter on alternating clip (clip index 1)
    clip_1 = video_entries[1]
    filter_elem = clip_1.find("filter")
    assert filter_elem is not None
    filter_props = {p.attrib["name"]: p.text for p in filter_elem.findall("property")}
    assert filter_props.get("mlt_service") == "qtblend"
    assert "Descript Punch-In Zoom" in filter_props.get("kdenlive:filter_name", "")

    # Verify per-track tractors
    tractor0 = root.find("tractor[@id='tractor0']")
    assert tractor0 is not None
    t0_tracks = tractor0.findall("track")
    assert len(t0_tracks) == 2
    assert t0_tracks[0].attrib.get("producer") == "playlist0"
    assert t0_tracks[0].attrib.get("hide") == "video"
    assert t0_tracks[1].attrib.get("producer") == "playlist1"

    tractor1 = root.find("tractor[@id='tractor1']")
    assert tractor1 is not None
    t1_tracks = tractor1.findall("track")
    assert len(t1_tracks) == 2
    assert t1_tracks[0].attrib.get("producer") == "playlist2"
    assert t1_tracks[0].attrib.get("hide") == "audio"

    # Verify black track
    black_track = root.find("producer[@id='black_track']")
    assert black_track is not None
    black_props = {p.attrib["name"]: p.text for p in black_track.findall("property")}
    assert black_props.get("mlt_service") == "color"
    assert black_props.get("resource") == "black"

    # Verify sequence tractor with UUID
    seq_tractor = root.find("tractor[@id='tractor_sequence']")
    assert seq_tractor is not None
    seq_props = {p.attrib["name"]: p.text for p in seq_tractor.findall("property")}
    assert seq_props.get("kdenlive:uuid") is not None
    assert len(seq_props.get("kdenlive:uuid", "")) > 10  # Valid UUID
    assert seq_props.get("kdenlive:sequenceproperties.hasAudio") == "1"
    assert seq_props.get("kdenlive:sequenceproperties.hasVideo") == "1"

    # Sequence tractor tracks: black, audio, video
    seq_tracks = seq_tractor.findall("track")
    assert len(seq_tracks) == 3
    assert seq_tracks[0].attrib.get("producer") == "tractor_black"
    assert seq_tracks[1].attrib.get("producer") == "tractor0"
    assert seq_tracks[2].attrib.get("producer") == "tractor1"

    # Verify transitions in sequence tractor
    transitions = seq_tractor.findall("transition")
    assert len(transitions) >= 2
    trans_services = [
        t.find("property[@name='mlt_service']").text
        for t in transitions if t.find("property[@name='mlt_service']") is not None
    ]
    assert "mix" in trans_services
    assert "qtblend" in trans_services

    # Verify project tractor is the LAST tractor (Gen-5 requirement)
    all_tractors = root.findall("tractor")
    last_tractor = all_tractors[-1]
    assert last_tractor.attrib.get("id") == "tractor_project"
    proj_props = {p.attrib["name"]: p.text for p in last_tractor.findall("property")}
    assert proj_props.get("kdenlive:projectTractor") == "1"
    proj_tracks = last_tractor.findall("track")
    assert len(proj_tracks) == 1
    assert proj_tracks[0].attrib.get("producer") == "tractor_sequence"

    # Verify Main Bin Playlist with version metadata
    main_bin = root.find("playlist[@id='main_bin']")
    assert main_bin is not None
    bin_props = {p.attrib["name"]: p.text for p in main_bin.findall("property")}
    assert bin_props.get("kdenlive:docproperties.version") == "1.1"
    assert bin_props.get("kdenlive:docproperties.kdenliveversion") == "26.08.0"
    assert bin_props.get("kdenlive:docproperties.decimalPoint") == "."

    # Verify activetimeline matches sequence UUID
    assert bin_props.get("kdenlive:docproperties.activetimeline") == seq_props.get("kdenlive:uuid")


def test_build_kdenlive_with_overlays(tmp_path):
    builder = KdenliveBuilder(fps=30.0)
    cuts = []  # No cuts
    speaker = SpeakerIntro(
        speaker_name="Sarah Connor",
        speaker_title="Operations Lead",
        timestamp_sec=5.0,
        duration_sec=4.0
    )
    fake_png = tmp_path / "lower_third.png"
    fake_png.write_text("fake png")

    out_file = tmp_path / "overlay_project.kdenlive"
    xml_content = builder.build_project(
        project_name="Overlay Test",
        media_path="/path/to/media.mp4",
        total_duration_sec=30.0,
        cuts=cuts,
        lower_thirds=[(speaker, str(fake_png))],
        output_path=str(out_file)
    )

    root = ET.fromstring(xml_content)

    # With overlays, sequence tractor should have 4 tracks:
    # black, audio, video, overlay
    seq_tractor = root.find("tractor[@id='tractor_sequence']")
    assert seq_tractor is not None
    seq_tracks = seq_tractor.findall("track")
    assert len(seq_tracks) == 4  # black, audio, video, overlay

    # Overlay track should have qtblend transition
    transitions = seq_tractor.findall("transition")
    # At least 3 transitions: audio mix, video composite, overlay composite
    assert len(transitions) >= 3

    # Verify project tractor is still last
    all_tractors = root.findall("tractor")
    last_tractor = all_tractors[-1]
    proj_props = {p.attrib["name"]: p.text for p in last_tractor.findall("property")}
    assert proj_props.get("kdenlive:projectTractor") == "1"


def test_build_kdenlive_no_cuts(tmp_path):
    """With no cuts, the entire media should become one keep segment."""
    builder = KdenliveBuilder(fps=30.0)

    out_file = tmp_path / "no_cuts.kdenlive"
    xml_content = builder.build_project(
        project_name="No Cuts Test",
        media_path="/path/to/media.mp4",
        total_duration_sec=60.0,
        cuts=[],
        output_path=str(out_file)
    )

    root = ET.fromstring(xml_content)

    # Should have exactly 1 entry in each track
    playlist0 = root.find("playlist[@id='playlist0']")
    assert len(playlist0.findall("entry")) == 1

    playlist2 = root.find("playlist[@id='playlist2']")
    assert len(playlist2.findall("entry")) == 1

    # Entry should span the full media
    audio_entry = playlist0.findall("entry")[0]
    assert audio_entry.attrib.get("in") == "0"
    assert audio_entry.attrib.get("out") == "1799"  # 60*30 - 1
