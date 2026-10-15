"""
Apple Final Cut Pro XML (FCP 7 XML / xmeml) Project Generator.
Produces broadcast-standard FCPXML interchange files natively supported by
DaVinci Resolve, Adobe Premiere Pro, and Final Cut Pro.
"""

from pathlib import Path
from typing import List, Tuple, Optional
import xml.etree.ElementTree as ET
from xml.dom import minidom
from core.models import CutSegment, SpeakerIntro
from core.timeline_builder import calculate_keep_ranges, map_source_time_to_timeline


class FCPXMLBuilder:
    def __init__(self, fps: float = 30.0, width: int = 1920, height: int = 1080, sample_rate: int = 48000):
        self.fps = fps
        self.timebase = int(round(fps))
        self.width = width
        self.height = height
        self.sample_rate = sample_rate

    def build_fcpxml(
        self,
        project_name: str,
        media_path: str,
        total_duration_sec: float,
        cuts: List[CutSegment],
        padding_sec: float = 0.25,
        lower_thirds: Optional[List[Tuple[SpeakerIntro, str]]] = None,
        output_path: Optional[str] = None,
        relative_paths: bool = False
    ) -> str:
        """
        Generates an FCP XML file for DaVinci Resolve & Premiere Pro.
        """
        if relative_paths:
            media_name = Path(media_path).name
            media_url = f"file:{media_path}"
        else:
            abs_media = Path(media_path).resolve()
            media_name = abs_media.name
            media_url = abs_media.as_uri()
            
        fps = self.fps
        tb = self.timebase

        keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec=padding_sec)
        total_source_frames = int(round(total_duration_sec * fps))

        root = ET.Element("xmeml", version="5")
        sequence = ET.SubElement(root, "sequence", id="sequence-1")
        ET.SubElement(sequence, "name").text = project_name
        
        rate = ET.SubElement(sequence, "rate")
        ET.SubElement(rate, "timebase").text = str(tb)
        ET.SubElement(rate, "ntsc").text = "FALSE"

        media_elem = ET.SubElement(sequence, "media")

        # 1. Video Section
        video_elem = ET.SubElement(media_elem, "video")
        v_format = ET.SubElement(video_elem, "format")
        v_sc = ET.SubElement(v_format, "samplecharacteristics")
        v_rate = ET.SubElement(v_sc, "rate")
        ET.SubElement(v_rate, "timebase").text = str(tb)
        ET.SubElement(v_rate, "ntsc").text = "FALSE"
        ET.SubElement(v_sc, "width").text = str(self.width)
        ET.SubElement(v_sc, "height").text = str(self.height)
        ET.SubElement(v_sc, "anamorphic").text = "FALSE"
        ET.SubElement(v_sc, "pixelaspectratio").text = "square"
        ET.SubElement(v_sc, "fielddominance").text = "none"

        v_track = ET.SubElement(video_elem, "track")

        # 2. Audio Section
        audio_elem = ET.SubElement(media_elem, "audio")
        a_format = ET.SubElement(audio_elem, "format")
        a_sc = ET.SubElement(a_format, "samplecharacteristics")
        ET.SubElement(a_sc, "depth").text = "16"
        ET.SubElement(a_sc, "samplerate").text = str(self.sample_rate)
        
        a_track = ET.SubElement(audio_elem, "track")

        timeline_cursor_frame = 0

        for idx, (k_start, k_end) in enumerate(keeps):
            in_frame = int(round(k_start * fps))
            out_frame = int(round(k_end * fps))
            dur_frames = out_frame - in_frame
            if dur_frames <= 0:
                continue

            clip_id = f"clipitem-{idx+1}"
            start_frame = timeline_cursor_frame
            end_frame = timeline_cursor_frame + dur_frames

            # --- Video Clipitem ---
            v_clip = ET.SubElement(v_track, "clipitem", id=f"{clip_id}-v")
            ET.SubElement(v_clip, "name").text = f"Clip {idx+1:03d}"
            ET.SubElement(v_clip, "duration").text = str(dur_frames)
            c_rate = ET.SubElement(v_clip, "rate")
            ET.SubElement(c_rate, "timebase").text = str(tb)
            ET.SubElement(v_clip, "start").text = str(start_frame)
            ET.SubElement(v_clip, "end").text = str(end_frame)
            ET.SubElement(v_clip, "in").text = str(in_frame)
            ET.SubElement(v_clip, "out").text = str(out_frame)

            # Master File Element
            file_elem = ET.SubElement(v_clip, "file", id="file-master")
            ET.SubElement(file_elem, "name").text = media_name
            ET.SubElement(file_elem, "pathurl").text = media_url
            f_rate = ET.SubElement(file_elem, "rate")
            ET.SubElement(f_rate, "timebase").text = str(tb)
            ET.SubElement(file_elem, "duration").text = str(total_source_frames)

            # --- Audio Clipitem ---
            a_clip = ET.SubElement(a_track, "clipitem", id=f"{clip_id}-a")
            ET.SubElement(a_clip, "name").text = f"Audio {idx+1:03d}"
            ET.SubElement(a_clip, "duration").text = str(dur_frames)
            ca_rate = ET.SubElement(a_clip, "rate")
            ET.SubElement(ca_rate, "timebase").text = str(tb)
            ET.SubElement(a_clip, "start").text = str(start_frame)
            ET.SubElement(a_clip, "end").text = str(end_frame)
            ET.SubElement(a_clip, "in").text = str(in_frame)
            ET.SubElement(a_clip, "out").text = str(out_frame)

            # Reference same master file
            ET.SubElement(a_clip, "file", id="file-master")

            timeline_cursor_frame = end_frame

        # Set total sequence duration
        ET.SubElement(sequence, "duration").text = str(timeline_cursor_frame)

        # 3. Lower Third Overlay Track (Track 2 of Video)
        if lower_thirds:
            v_overlay_track = ET.SubElement(video_elem, "track")
            for lt_idx, (sp, png_path) in enumerate(lower_thirds):
                timeline_t = map_source_time_to_timeline(sp.timestamp_sec, keeps)
                if timeline_t is None:
                    continue

                lt_start_frame = int(round(timeline_t * fps))
                lt_dur_frames = int(round(sp.duration_sec * fps))
                lt_end_frame = lt_start_frame + lt_dur_frames

                if relative_paths:
                    lt_name = Path(png_path).name
                    lt_url = f"file:{png_path}"
                else:
                    png_abs = Path(png_path).resolve()
                    lt_name = png_abs.name
                    lt_url = png_abs.as_uri()

                lt_clip = ET.SubElement(v_overlay_track, "clipitem", id=f"clip-lt-{lt_idx+1}")
                ET.SubElement(lt_clip, "name").text = f"Lower Third: {sp.speaker_name}"
                ET.SubElement(lt_clip, "duration").text = str(lt_dur_frames)
                l_rate = ET.SubElement(lt_clip, "rate")
                ET.SubElement(l_rate, "timebase").text = str(tb)
                ET.SubElement(lt_clip, "start").text = str(lt_start_frame)
                ET.SubElement(lt_clip, "end").text = str(lt_end_frame)
                ET.SubElement(lt_clip, "in").text = "0"
                ET.SubElement(lt_clip, "out").text = str(lt_dur_frames)

                lt_file = ET.SubElement(lt_clip, "file", id=f"file-lt-{lt_idx+1}")
                ET.SubElement(lt_file, "name").text = lt_name
                ET.SubElement(lt_file, "pathurl").text = lt_url
                lf_rate = ET.SubElement(lt_file, "rate")
                ET.SubElement(lf_rate, "timebase").text = str(tb)
                ET.SubElement(lt_file, "duration").text = str(lt_dur_frames)

        # Output formatting
        raw_xml = ET.tostring(root, encoding="utf-8")
        parsed = minidom.parseString(raw_xml)
        pretty_xml = parsed.toprettyxml(indent="  ", encoding="utf-8").decode("utf-8")

        target_file = Path(output_path) if output_path else Path("output") / f"{abs_media.stem}_cut.fcpxml"
        target_file.parent.mkdir(parents=True, exist_ok=True)
        with open(target_file, "w", encoding="utf-8") as f:
            f.write(pretty_xml)

        return str(target_file)
