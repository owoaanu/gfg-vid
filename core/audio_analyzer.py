"""
Acoustic Audio Silence Detector and Verbal Filler-Word Analyzer.
Uses FFmpeg 'silencedetect' to identify true acoustic dead air independent of transcript lag,
and isolates conversational verbal filler tics (um, uh, you know, etc.).
"""

import re
import shutil
import subprocess
from pathlib import Path
from typing import List, Tuple, Dict, Any, Optional
from core.models import CutSegment, CutCategory
from core.vtt_parser import seconds_to_timestamp, NormalizedCue


class AudioAnalyzer:
    def __init__(self, ffmpeg_bin: str = "ffmpeg"):
        self.ffmpeg_bin = shutil.which(ffmpeg_bin) or "ffmpeg"

    def detect_acoustic_silences(
        self,
        media_path: str,
        min_silence_sec: float = 1.5,
        noise_threshold_db: float = -32.0
    ) -> List[Dict[str, Any]]:
        """
        Uses FFmpeg's silencedetect filter to discover millisecond-accurate silence intervals
        directly from the raw audio waveform.
        """
        src = Path(media_path).resolve()
        if not src.exists():
            raise FileNotFoundError(f"Media file not found: {src}")

        cmd = [
            self.ffmpeg_bin,
            "-nostats",
            "-i", str(src),
            "-af", f"silencedetect=noise={noise_threshold_db}dB:d={min_silence_sec}",
            "-f", "null",
            "-"
        ]

        res = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        # silencedetect outputs its logging exclusively to stderr
        output = res.stderr

        start_pattern = re.compile(r"silence_start:\s*([\d\.]+)")
        end_pattern = re.compile(r"silence_end:\s*([\d\.]+)\s*\|\s*silence_duration:\s*([\d\.]+)")

        silences: List[Dict[str, Any]] = []
        current_start: Optional[float] = None

        for line in output.splitlines():
            s_match = start_pattern.search(line)
            if s_match:
                current_start = float(s_match.group(1))

            e_match = end_pattern.search(line)
            if e_match and current_start is not None:
                end_sec = float(e_match.group(1))
                duration = float(e_match.group(2))

                if duration >= min_silence_sec:
                    silences.append({
                        "start_sec": round(current_start, 3),
                        "end_sec": round(end_sec, 3),
                        "duration_sec": round(duration, 3),
                        "category": "TECHNICAL",
                        "reason": f"Acoustic silence / dead air ({duration:.1f}s)",
                        "transcript_snippet": f"[ACOUSTIC SILENCE {duration:.1f}s at {seconds_to_timestamp(current_start)}]"
                    })
                current_start = None

        return silences

    def detect_filler_words(self, cues: List[NormalizedCue]) -> List[Dict[str, Any]]:
        """
        Scans normalized transcript cues for isolated vocal hesitations and verbal tics
        ('um', 'uh', 'you know', 'kind of', 'sort of', etc.).
        """
        filler_pattern = re.compile(
            r"\b(um+|uh+|er+|ah+|you\s+know|kind\s+of|sort\s+of)\b",
            re.IGNORECASE
        )
        cuts = []

        for cue in cues:
            matches = filler_pattern.findall(cue.text)
            if matches:
                # If cue is short (< 3.0s) and predominantly filler
                words = cue.text.strip().split()
                if len(words) <= 5 and cue.duration_sec <= 3.0:
                    cuts.append({
                        "start_sec": cue.start_sec,
                        "end_sec": cue.end_sec,
                        "duration_sec": cue.duration_sec,
                        "category": "TECHNICAL",
                        "reason": f"Conversational filler word / verbal tic ({', '.join(matches)})",
                        "transcript_snippet": cue.text
                    })

        return cuts

    def reconcile_cuts(
        self,
        vtt_cuts: List[Dict[str, Any]],
        acoustic_silences: List[Dict[str, Any]],
        tolerance_sec: float = 1.0
    ) -> List[Dict[str, Any]]:
        """
        Merges VTT text-gap cuts with acoustic waveform silences, snapping boundaries
        to millisecond-precise acoustic intervals where overlapping.
        """
        merged = []
        used_acoustic = set()

        for v_cut in vtt_cuts:
            matched_acoustic = None
            for idx, a_cut in enumerate(acoustic_silences):
                if idx in used_acoustic:
                    continue
                # Check overlap or proximity
                if (abs(v_cut["start_sec"] - a_cut["start_sec"]) <= tolerance_sec or
                    abs(v_cut["end_sec"] - a_cut["end_sec"]) <= tolerance_sec or
                    (a_cut["start_sec"] <= v_cut["start_sec"] <= a_cut["end_sec"])):
                    matched_acoustic = a_cut
                    used_acoustic.add(idx)
                    break

            if matched_acoustic:
                # Use the acoustic boundary which has true waveform accuracy
                v_cut["start_sec"] = matched_acoustic["start_sec"]
                v_cut["end_sec"] = matched_acoustic["end_sec"]
                v_cut["duration_sec"] = matched_acoustic["duration_sec"]
                v_cut["reason"] += " (Waveform verified)"
            merged.append(v_cut)

        # Append any acoustic silences that weren't captured in VTT
        for idx, a_cut in enumerate(acoustic_silences):
            if idx not in used_acoustic and a_cut["duration_sec"] >= 2.0:
                merged.append(a_cut)

        # Sort chronologically
        merged.sort(key=lambda x: x["start_sec"])
        return merged
