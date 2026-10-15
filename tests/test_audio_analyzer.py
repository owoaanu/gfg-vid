"""
Tests for AudioAnalyzer acoustic silence detection and filler word isolation.
"""

import pytest
from core.audio_analyzer import AudioAnalyzer
from core.vtt_parser import NormalizedCue


def test_detect_filler_words():
    analyzer = AudioAnalyzer()
    cues = [
        NormalizedCue(index=1, start_sec=0.0, end_sec=1.5, speaker="Speaker", text="Um, yeah."),
        NormalizedCue(index=2, start_sec=2.0, end_sec=8.0, speaker="Speaker", text="Let us talk about distributed databases and caching strategies."),
        NormalizedCue(index=3, start_sec=8.5, end_sec=9.8, speaker="Speaker", text="You know"),
    ]

    fillers = analyzer.detect_filler_words(cues)
    assert len(fillers) == 2
    assert fillers[0]["start_sec"] == 0.0
    assert "um" in fillers[0]["reason"].lower()
    assert fillers[1]["start_sec"] == 8.5
    assert "you know" in fillers[1]["reason"].lower()


def test_reconcile_cuts():
    analyzer = AudioAnalyzer()
    vtt_cuts = [
        {
            "start_sec": 10.0,
            "end_sec": 20.0,
            "duration_sec": 10.0,
            "category": "TECHNICAL",
            "reason": "VTT gap",
            "transcript_snippet": "..."
        }
    ]
    # Acoustic detector finds the silence actually started slightly earlier at 9.8s and ended at 20.2s
    acoustic_silences = [
        {
            "start_sec": 9.8,
            "end_sec": 20.2,
            "duration_sec": 10.4,
            "category": "TECHNICAL",
            "reason": "Waveform silence",
            "transcript_snippet": "..."
        },
        {
            "start_sec": 45.0,
            "end_sec": 50.0,
            "duration_sec": 5.0,
            "category": "TECHNICAL",
            "reason": "Uncaptioned dead air",
            "transcript_snippet": "..."
        }
    ]

    reconciled = analyzer.reconcile_cuts(vtt_cuts, acoustic_silences, tolerance_sec=1.0)
    assert len(reconciled) == 2
    # The first cut was snapped to the acoustic waveform boundary
    assert reconciled[0]["start_sec"] == 9.8
    assert reconciled[0]["end_sec"] == 20.2
    assert "Waveform verified" in reconciled[0]["reason"]
    # The second uncaptioned acoustic silence was appended
    assert reconciled[1]["start_sec"] == 45.0
