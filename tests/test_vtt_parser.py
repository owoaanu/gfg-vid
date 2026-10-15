"""
Unit tests for VTT Parser and Timecode functions.
"""

import pytest
from pathlib import Path
from core.vtt_parser import (
    parse_timestamp_to_seconds,
    seconds_to_timestamp,
    clean_vtt_text,
    VTTParser
)


def test_timestamp_parsing():
    assert parse_timestamp_to_seconds("00:01:30.500") == 90.5
    assert parse_timestamp_to_seconds("01:00:00.000") == 3600.0
    assert parse_timestamp_to_seconds("00:00:10,250") == 10.25
    assert parse_timestamp_to_seconds("02:15") == 135.0


def test_seconds_to_timestamp():
    assert seconds_to_timestamp(90.5, include_ms=True) == "00:01:30.500"
    assert seconds_to_timestamp(3600.0, include_ms=False) == "01:00:00"
    assert seconds_to_timestamp(0.0, include_ms=True) == "00:00:00.000"


def test_clean_vtt_text():
    # Google Meet voice tag format
    speaker, text = clean_vtt_text("<v Alex Rivera>Hello everyone and welcome.</v>")
    assert speaker == "Alex Rivera"
    assert text == "Hello everyone and welcome."

    # Colon format
    speaker, text = clean_vtt_text("Elena Rostova: Let us jump into the architecture.")
    assert speaker == "Elena Rostova"
    assert text == "Let us jump into the architecture."

    # Plain text without speaker
    speaker, text = clean_vtt_text("Just plain text with <b>formatting</b>.")
    assert speaker == ""
    assert text == "Just plain text with formatting."


def test_vtt_parser_file(tmp_path):
    vtt_content = """WEBVTT

1
00:00:01.000 --> 00:00:04.000
<v Alex>Welcome to Episode 1.</v>

2
00:00:08.000 --> 00:00:12.500
<v Alex>Today we discuss distributed systems.</v>
"""
    vtt_file = tmp_path / "sample.vtt"
    vtt_file.write_text(vtt_content)

    parser = VTTParser(str(vtt_file))
    cues = parser.parse()

    assert len(cues) == 2
    assert cues[0].start_sec == 1.0
    assert cues[0].end_sec == 4.0
    assert cues[0].speaker == "Alex"
    assert cues[0].text == "Welcome to Episode 1."

    # Test silence gap detection (gap between 4.0 and 8.0 is 4.0s >= 2.0s)
    gaps = parser.find_silence_gaps(cues, min_gap_sec=2.0)
    assert len(gaps) == 1
    assert gaps[0] == (4.0, 8.0, 4.0)
