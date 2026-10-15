"""
WebVTT parsing, normalization, speaker grouping, and conversational gap analysis.
"""

import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import List, Tuple, Optional


@dataclass
class NormalizedCue:
    index: int
    start_sec: float
    end_sec: float
    speaker: str
    text: str
    duration_sec: float = field(init=False)

    def __post_init__(self):
        self.duration_sec = round(self.end_sec - self.start_sec, 3)


def parse_timestamp_to_seconds(ts_str: str) -> float:
    """
    Parses timestamp string (HH:MM:SS.mmm or MM:SS.mmm or HH:MM:SS,mmm) into float seconds.
    """
    ts_str = ts_str.strip().replace(",", ".")
    parts = ts_str.split(":")
    if len(parts) == 3:
        h = float(parts[0])
        m = float(parts[1])
        s = float(parts[2])
        return round(h * 3600 + m * 60 + s, 3)
    elif len(parts) == 2:
        m = float(parts[0])
        s = float(parts[1])
        return round(m * 60 + s, 3)
    elif len(parts) == 1:
        return round(float(parts[0]), 3)
    raise ValueError(f"Unrecognized timestamp format: {ts_str}")


def seconds_to_timestamp(seconds: float, include_ms: bool = True) -> str:
    """
    Converts float seconds into standard HH:MM:SS.mmm or HH:MM:SS timecode.
    """
    seconds = max(0.0, seconds)
    h = int(seconds // 3600)
    remainder = seconds % 3600
    m = int(remainder // 60)
    s = remainder % 60

    if include_ms:
        return f"{h:02d}:{m:02d}:{s:06.3f}"
    else:
        return f"{h:02d}:{m:02d}:{int(s):02d}"


def clean_vtt_text(text: str) -> Tuple[str, str]:
    """
    Extracts speaker name and clean text from raw cue text.
    Handles Meet voice tags like <v Speaker Name>Text</v> or 'Speaker Name: Text'.
    """
    speaker = ""
    cleaned = text.strip()

    # Case 1: <v Speaker Name>Text</v>
    v_match = re.search(r"<v\s+([^>]+)>(.*?)(?:</v>|$)", cleaned, flags=re.DOTALL)
    if v_match:
        speaker = v_match.group(1).strip()
        cleaned = v_match.group(2).strip()

    # Strip any remaining tags like <b>, <i>, <c.color>
    cleaned = re.sub(r"<[^>]+>", "", cleaned).strip()

    # Case 2: Speaker: Text
    if not speaker:
        colon_match = re.match(r"^([A-Z][A-Za-z0-9\s\.\-_]{1,30}):\s*(.+)$", cleaned)
        if colon_match:
            speaker = colon_match.group(1).strip()
            cleaned = colon_match.group(2).strip()

    return speaker, cleaned


class VTTParser:
    def __init__(self, vtt_path: str):
        self.vtt_path = Path(vtt_path)

    def parse(self) -> List[NormalizedCue]:
        """
        Parses the WebVTT file into NormalizedCue objects.
        Robust to varying header styles, missing numbers, and formatting discrepancies.
        """
        if not self.vtt_path.exists():
            raise FileNotFoundError(f"VTT file does not exist: {self.vtt_path}")

        with open(self.vtt_path, "r", encoding="utf-8", errors="replace") as f:
            content = f.read()

        cues: List[NormalizedCue] = []
        # Match timecode lines: 00:00:01.000 --> 00:00:04.000
        timecode_pattern = re.compile(
            r"((?:\d{1,2}:)?\d{2}:\d{2}[\.,]\d{3})\s*-->\s*((?:\d{1,2}:)?\d{2}:\d{2}[\.,]\d{3})"
        )

        blocks = content.split("\n\n")
        cue_idx = 1

        for block in blocks:
            lines = [line.strip() for line in block.strip().splitlines() if line.strip()]
            if not lines:
                continue

            # Find the timecode line
            tc_line_idx = None
            start_str, end_str = None, None
            for idx, line in enumerate(lines):
                tc_match = timecode_pattern.search(line)
                if tc_match:
                    tc_line_idx = idx
                    start_str = tc_match.group(1)
                    end_str = tc_match.group(2)
                    break

            if tc_line_idx is None:
                continue

            text_lines = lines[tc_line_idx + 1:]
            raw_text = " ".join(text_lines)
            if not raw_text:
                continue

            speaker, cleaned_text = clean_vtt_text(raw_text)
            start_sec = parse_timestamp_to_seconds(start_str)
            end_sec = parse_timestamp_to_seconds(end_str)

            if end_sec > start_sec:
                cues.append(
                    NormalizedCue(
                        index=cue_idx,
                        start_sec=start_sec,
                        end_sec=end_sec,
                        speaker=speaker,
                        text=cleaned_text
                    )
                )
                cue_idx += 1

        return cues

    def find_silence_gaps(self, cues: List[NormalizedCue], min_gap_sec: float = 2.0) -> List[Tuple[float, float, float]]:
        """
        Finds gaps between speech cues where silence exceeds min_gap_sec.
        Returns list of tuples: (gap_start_sec, gap_end_sec, gap_duration_sec).
        """
        gaps = []
        for i in range(len(cues) - 1):
            curr_end = cues[i].end_sec
            next_start = cues[i + 1].start_sec
            gap_duration = next_start - curr_end
            if gap_duration >= min_gap_sec:
                gaps.append((round(curr_end, 3), round(next_start, 3), round(gap_duration, 3)))
        return gaps

    def generate_editorial_transcript_text(self, cues: List[NormalizedCue], annotate_pauses: bool = True) -> str:
        """
        Formats normalized cues into an LLM-friendly editorial transcript,
        annotated with timestamps, detected speaker names, and inline pause durations.
        """
        formatted_lines = []
        for i, cue in enumerate(cues):
            ts = seconds_to_timestamp(cue.start_sec)
            speaker_prefix = f"[{cue.speaker}] " if cue.speaker else ""
            formatted_lines.append(f"[{ts}] {speaker_prefix}{cue.text}")

            if annotate_pauses and i < len(cues) - 1:
                gap = cues[i + 1].start_sec - cue.end_sec
                if gap >= 1.5:
                    formatted_lines.append(f"  --> [DEAD AIR / SILENCE: {gap:.1f}s]")

        return "\n".join(formatted_lines)

    def detect_mechanical_cuts(
        self,
        cues: List[NormalizedCue],
        min_silence_sec: float = 1.5,
        detect_stutters: bool = True
    ) -> List[dict]:
        """
        Detects sample/cue-level mechanical cuts:
          1. Dead air / pauses exceeding min_silence_sec.
          2. Vocal stutters and adjacent repeated words (e.g. 'your your', 'my my my').
        """
        cuts = []

        # 1. Silence Gaps
        for i in range(len(cues) - 1):
            curr_end = cues[i].end_sec
            next_start = cues[i + 1].start_sec
            gap_duration = round(next_start - curr_end, 3)
            if gap_duration >= min_silence_sec:
                prev_snip = cues[i].text[-30:] if len(cues[i].text) > 30 else cues[i].text
                next_snip = cues[i + 1].text[:30] if len(cues[i + 1].text) > 30 else cues[i + 1].text
                cuts.append({
                    "start_sec": curr_end,
                    "end_sec": next_start,
                    "duration_sec": gap_duration,
                    "category": "TECHNICAL",
                    "reason": f"Dead air / speech pause exceeding {min_silence_sec}s",
                    "transcript_snippet": f"...{prev_snip} [SILENCE {gap_duration}s] {next_snip}..."
                })

        # 2. Vocal Stutters (e.g. 'your your', 'my my my', 'they are they are')
        if detect_stutters:
            stutter_pattern = re.compile(r"\b([A-Za-z]{2,})\s+\1\b", re.IGNORECASE)
            for cue in cues:
                match = stutter_pattern.search(cue.text)
                if match and cue.duration_sec <= 4.0:
                    cuts.append({
                        "start_sec": cue.start_sec,
                        "end_sec": cue.end_sec,
                        "duration_sec": cue.duration_sec,
                        "category": "TECHNICAL",
                        "reason": f"Vocal stutter / word repetition ('{match.group(0)}')",
                        "transcript_snippet": cue.text
                    })

        return cuts
