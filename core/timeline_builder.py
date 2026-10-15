"""
OpenTimelineIO (OTIO) Multi-Track Timeline Builder.
Performs cut-to-keep inversion with speech boundary padding and builds non-destructive Kdenlive timelines.
"""

from pathlib import Path
from typing import List, Tuple, Optional
import opentimelineio as otio
from core.models import CutSegment, SpeakerIntro


def calculate_keep_ranges(
    cuts: List[CutSegment],
    total_duration_sec: float,
    padding_sec: float = 0.25,
    min_clip_duration_sec: float = 0.15
) -> List[Tuple[float, float]]:
    """
    Applies boundary padding to approved cuts, merges overlapping intervals,
    and inverts the cuts into contiguous 'keep' intervals spanning 0.0 to total_duration_sec.
    """
    padded_cuts: List[Tuple[float, float]] = []

    for cut in cuts:
        if not cut.approved:
            continue
        # Padding delays cut start and pulls back cut end
        c_start = max(0.0, cut.start_sec + padding_sec)
        c_end = min(total_duration_sec, cut.end_sec - padding_sec)
        if c_end > c_start:
            padded_cuts.append((c_start, c_end))

    if not padded_cuts:
        return [(0.0, total_duration_sec)]

    # Sort cuts by start time
    padded_cuts.sort(key=lambda x: x[0])

    # Merge overlapping or contiguous cuts
    merged_cuts: List[Tuple[float, float]] = []
    current_start, current_end = padded_cuts[0]

    for next_start, next_end in padded_cuts[1:]:
        if next_start <= current_end:
            current_end = max(current_end, next_end)
        else:
            merged_cuts.append((current_start, current_end))
            current_start, current_end = next_start, next_end
    merged_cuts.append((current_start, current_end))

    # Invert cuts to keeps
    keeps: List[Tuple[float, float]] = []
    cursor = 0.0

    for cut_start, cut_end in merged_cuts:
        if cut_start > cursor:
            seg_duration = cut_start - cursor
            if seg_duration >= min_clip_duration_sec:
                keeps.append((round(cursor, 3), round(cut_start, 3)))
        cursor = max(cursor, cut_end)

    if cursor < total_duration_sec:
        seg_duration = total_duration_sec - cursor
        if seg_duration >= min_clip_duration_sec:
            keeps.append((round(cursor, 3), round(total_duration_sec, 3)))

    return keeps


def map_source_time_to_timeline(source_time_sec: float, keeps: List[Tuple[float, float]]) -> Optional[float]:
    """
    Maps a timestamp from the original raw video source into the timeline's cumulative playback time.
    Returns None if the source timestamp falls within an edited-out cut segment.
    """
    timeline_accum = 0.0
    for keep_start, keep_end in keeps:
        if source_time_sec < keep_start:
            # Timestamp was cut out before this segment
            return None
        if keep_start <= source_time_sec <= keep_end:
            # Timestamp falls within this active segment
            offset_within_segment = source_time_sec - keep_start
            return timeline_accum + offset_within_segment
        timeline_accum += (keep_end - keep_start)
    return None


class TimelineBuilder:
    def __init__(self, fps: float = 30.0):
        self.fps = fps

    def build_timeline(
        self,
        timeline_name: str,
        media_path: str,
        total_duration_sec: float,
        cuts: List[CutSegment],
        padding_sec: float = 0.25,
        punch_in: bool = True,
        lower_thirds: Optional[List[Tuple[SpeakerIntro, str]]] = None,
        output_path: Optional[str] = None,
        relative_paths: bool = False
    ) -> otio.schema.Timeline:
        """
        Builds a multi-track OTIO timeline:
          - Track 1: Master Video (spliced video keep clips, with alternating punch-in scale)
          - Track 2: Master Audio (spliced audio keep clips synchronized with Track 1)
          - Track 3: Overlay Track (lower-third PNG overlays positioned at speaker timestamps)
        """
        timeline = otio.schema.Timeline(name=timeline_name)
        fps = self.fps

        # 1. Track 1: Master Video Track
        master_video_track = otio.schema.Track(name="Master Video", kind=otio.schema.TrackKind.Video)
        timeline.tracks.append(master_video_track)

        # 2. Track 2: Master Audio Track (Synchronized with Track 1)
        master_audio_track = otio.schema.Track(name="Master Audio", kind=otio.schema.TrackKind.Audio)
        timeline.tracks.append(master_audio_track)

        keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec=padding_sec)
        total_frames = int(round(total_duration_sec * fps))
        media_ref = otio.schema.ExternalReference(
            target_url=media_path,
            available_range=otio.opentime.TimeRange(
                start_time=otio.opentime.RationalTime(0, fps),
                duration=otio.opentime.RationalTime(total_frames, fps)
            )
        )

        for i, (k_start, k_end) in enumerate(keeps):
            start_frame = int(round(k_start * fps))
            duration_frames = int(round((k_end - k_start) * fps))

            if duration_frames <= 0:
                continue

            time_range = otio.opentime.TimeRange(
                start_time=otio.opentime.RationalTime(start_frame, fps),
                duration=otio.opentime.RationalTime(duration_frames, fps)
            )

            # Master Video Clip
            video_clip = otio.schema.Clip(
                name=f"Clip_{i+1:03d}",
                media_reference=media_ref,
                source_range=time_range
            )

            # Descript-style punch-in: alternate 100% and 110% zoom to disguise jump cuts
            if punch_in and (i % 2 == 1):
                video_clip.metadata["transform"] = {"scale": 1.10, "punch_in": True}
                video_clip.markers.append(
                    otio.schema.Marker(
                        name="Punch-In (110%)",
                        color=otio.schema.MarkerColor.CYAN,
                        marked_range=otio.opentime.TimeRange(
                            start_time=otio.opentime.RationalTime(0, fps),
                            duration=otio.opentime.RationalTime(duration_frames, fps)
                        )
                    )
                )

            master_video_track.append(video_clip)

            # Master Audio Clip (Mirrored rational timecode, guaranteed sync)
            audio_clip = otio.schema.Clip(
                name=f"Clip_Audio_{i+1:03d}",
                media_reference=media_ref,
                source_range=time_range
            )
            master_audio_track.append(audio_clip)

        # 3. Track 3: Overlay Track (if lower third assets provided)
        if lower_thirds:
            overlay_track = otio.schema.Track(name="Lower Third Overlays", kind=otio.schema.TrackKind.Video)
            current_overlay_cursor_sec = 0.0

            # Sort lower thirds by introduction time
            sorted_lower_thirds = sorted(lower_thirds, key=lambda x: x[0].timestamp_sec)

            for speaker, asset_png_path in sorted_lower_thirds:
                target_timeline_sec = map_source_time_to_timeline(speaker.timestamp_sec, keeps)
                if target_timeline_sec is None:
                    # Intro was cut out; skip overlay
                    continue

                # Add gap before the asset if needed
                if target_timeline_sec > current_overlay_cursor_sec:
                    gap_duration_sec = target_timeline_sec - current_overlay_cursor_sec
                    gap_frames = int(round(gap_duration_sec * fps))
                    if gap_frames > 0:
                        gap = otio.schema.Gap(
                            source_range=otio.opentime.TimeRange(
                                start_time=otio.opentime.RationalTime(0, fps),
                                duration=otio.opentime.RationalTime(gap_frames, fps)
                            )
                        )
                        overlay_track.append(gap)
                    current_overlay_cursor_sec = target_timeline_sec

                # Append lower third clip
                asset_ref = otio.schema.ExternalReference(target_url=asset_png_path)
                asset_duration_frames = int(round(speaker.duration_sec * fps))

                asset_clip = otio.schema.Clip(
                    name=f"LT_{speaker.speaker_name.replace(' ', '_')}",
                    media_reference=asset_ref,
                    source_range=otio.opentime.TimeRange(
                        start_time=otio.opentime.RationalTime(0, fps),
                        duration=otio.opentime.RationalTime(asset_duration_frames, fps)
                    )
                )
                overlay_track.append(asset_clip)
                current_overlay_cursor_sec += speaker.duration_sec

            if len(overlay_track) > 0:
                timeline.tracks.append(overlay_track)

        # 4. Export to file if output path given
        if output_path:
            out_file = Path(output_path)
            out_file.parent.mkdir(parents=True, exist_ok=True)
            otio.adapters.write_to_file(timeline, str(out_file))

        return timeline
