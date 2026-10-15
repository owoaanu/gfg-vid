"""
Native Kdenlive / MLT XML Project Generator (Generation 5 Format).
Produces native .kdenlive project files compatible with Kdenlive 23.04+ (document version 1.1).
Implements the required multi-tractor structure with paired playlists per track,
per-track tractors, sequence tractor with UUID, and project tractor wrapper.
"""

from pathlib import Path
from typing import List, Tuple, Optional
import uuid
import xml.etree.ElementTree as ET
from xml.dom import minidom

from core.models import CutSegment, SpeakerIntro
from core.timeline_builder import calculate_keep_ranges, map_source_time_to_timeline


class KdenliveBuilder:
    def __init__(self, fps: float = 30.0, width: int = 1920, height: int = 1080):
        self.fps = fps
        self.width = width
        self.height = height

    def build_project(
        self,
        project_name: str,
        media_path: str,
        total_duration_sec: float,
        cuts: List[CutSegment],
        padding_sec: float = 0.25,
        punch_in: bool = True,
        lower_thirds: Optional[List[Tuple[SpeakerIntro, str]]] = None,
        output_path: Optional[str] = None,
        relative_paths: bool = False
    ) -> str:
        """
        Generates a native .kdenlive (MLT XML) project file in Generation 5 format
        (Kdenlive 23.04+ / document version 1.1) containing:
          - Video Producer for raw MP4 with explicit audio & video indexing
          - Paired playlists per track (A/B for mix support)
          - Per-track tractors wrapping playlist pairs
          - Black background track
          - Sequence tractor with UUID and transitions
          - Lower Third Overlay Track (with qtblend composite transition)
          - Main project bin (main_bin playlist)
          - Project tractor wrapper (final element, required by Gen-5)
        """
        fps = self.fps
        keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec=padding_sec)
        if relative_paths:
            media_resource = media_path
            clip_name = Path(media_path).stem
        else:
            media_resource = str(Path(media_path).resolve())
            clip_name = Path(media_resource).stem
            
        total_frames = int(round(total_duration_sec * fps))
        sequence_uuid = str(uuid.uuid4())

        # Kdenlive clip ID counter (2 is typical first user clip id)
        clip_id_counter = 2

        root = ET.Element("mlt")
        root.set("LC_NUMERIC", "C")
        root.set("producer", "main_bin")
        root.set("version", "7.24.0")
        root.set("title", project_name)

        # 1. Project Profile
        profile = ET.SubElement(root, "profile")
        profile.set("description", f"HD {self.height}p {int(fps)} fps")
        profile.set("width", str(self.width))
        profile.set("height", str(self.height))
        profile.set("progressive", "1")
        profile.set("sample_aspect_num", "1")
        profile.set("sample_aspect_den", "1")
        profile.set("display_aspect_num", "16")
        profile.set("display_aspect_den", "9")
        profile.set("frame_rate_num", str(int(fps)))
        profile.set("frame_rate_den", "1")
        profile.set("colorspace", "709")

        # 2. Master Media Producer (with in/out and kdenlive:id)
        master_clip_id = clip_id_counter
        clip_id_counter += 1

        prod_master = ET.SubElement(root, "producer", id="producer0",
                                    attrib={"in": "0", "out": str(total_frames - 1)})
        ET.SubElement(prod_master, "property", name="resource").text = media_resource
        ET.SubElement(prod_master, "property", name="mlt_service").text = "avformat"
        ET.SubElement(prod_master, "property", name="seekable").text = "1"
        ET.SubElement(prod_master, "property", name="audio_index").text = "0"
        ET.SubElement(prod_master, "property", name="video_index").text = "0"
        ET.SubElement(prod_master, "property", name="mute_on_pause").text = "0"
        ET.SubElement(prod_master, "property", name="kdenlive:id").text = str(master_clip_id)
        ET.SubElement(prod_master, "property", name="kdenlive:clipname").text = clip_name

        # 3. Lower Third Producers (if any)
        lt_producers = []
        if lower_thirds:
            for idx, (speaker, png_path) in enumerate(lower_thirds):
                lt_clip_id = clip_id_counter
                clip_id_counter += 1
                prod_id = f"producer_lt_{idx}"
                lt_prod = ET.SubElement(root, "producer", id=prod_id)
                lt_resource = png_path if relative_paths else str(Path(png_path).resolve())
                ET.SubElement(lt_prod, "property", name="resource").text = lt_resource
                ET.SubElement(lt_prod, "property", name="mlt_service").text = "pixbuf"
                ET.SubElement(lt_prod, "property", name="ttl").text = "25"
                ET.SubElement(lt_prod, "property", name="kdenlive:id").text = str(lt_clip_id)
                lt_producers.append((speaker, prod_id, lt_clip_id))

        # ========================================================================
        # 4. Build timeline tracks with Gen-5 paired-playlist + tractor structure
        # ========================================================================
        # Each Kdenlive timeline track = 2 playlists (A+B for mixes) inside 1 tractor

        total_edited_frames = 0

        # --- 4a. Black Background Track ---
        black_prod = ET.SubElement(root, "producer", id="black_track",
                                   attrib={"in": "0", "out": str(total_frames - 1)})
        ET.SubElement(black_prod, "property", name="mlt_service").text = "color"
        ET.SubElement(black_prod, "property", name="resource").text = "black"
        ET.SubElement(black_prod, "property", name="length").text = str(total_frames)
        ET.SubElement(black_prod, "property", name="aspect_ratio").text = "1"

        # --- 4b. Audio Track (playlist pair + tractor) ---
        playlist_a0 = ET.SubElement(root, "playlist", id="playlist0")
        ET.SubElement(playlist_a0, "property", name="kdenlive:track_name").text = "Master Audio"
        ET.SubElement(playlist_a0, "property", name="kdenlive:audio_track").text = "1"
        ET.SubElement(playlist_a0, "property", name="kdenlive:timeline_active").text = "1"

        for clip_idx, (k_start, k_end) in enumerate(keeps):
            in_frame = int(round(k_start * fps))
            out_frame = int(round(k_end * fps)) - 1
            if out_frame <= in_frame:
                continue

            seg_frames = out_frame - in_frame + 1
            total_edited_frames += seg_frames

            a_entry = ET.SubElement(playlist_a0, "entry", attrib={
                "producer": "producer0",
                "in": str(in_frame),
                "out": str(out_frame)
            })
            ET.SubElement(a_entry, "property", name="kdenlive:id").text = str(master_clip_id)

        # Second playlist for audio track (empty, for mix support)
        ET.SubElement(root, "playlist", id="playlist1")

        # Audio track tractor
        tractor_a = ET.SubElement(root, "tractor", id="tractor0",
                                  attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
        ET.SubElement(tractor_a, "property", name="kdenlive:track_name").text = "Master Audio"
        ET.SubElement(tractor_a, "property", name="kdenlive:audio_track").text = "1"
        ET.SubElement(tractor_a, "property", name="kdenlive:timeline_active").text = "1"
        t_a0 = ET.SubElement(tractor_a, "track", producer="playlist0")
        t_a0.set("hide", "video")
        t_a1 = ET.SubElement(tractor_a, "track", producer="playlist1")
        t_a1.set("hide", "video")

        # --- 4c. Video Track (playlist pair + tractor) ---
        playlist_v0 = ET.SubElement(root, "playlist", id="playlist2")
        ET.SubElement(playlist_v0, "property", name="kdenlive:track_name").text = "Master Video"
        ET.SubElement(playlist_v0, "property", name="kdenlive:timeline_active").text = "1"

        for clip_idx, (k_start, k_end) in enumerate(keeps):
            in_frame = int(round(k_start * fps))
            out_frame = int(round(k_end * fps)) - 1
            if out_frame <= in_frame:
                continue

            v_entry = ET.SubElement(playlist_v0, "entry", attrib={
                "producer": "producer0",
                "in": str(in_frame),
                "out": str(out_frame)
            })
            ET.SubElement(v_entry, "property", name="kdenlive:id").text = str(master_clip_id)

            # Descript-style punch-in: 110% zoom on alternating cuts
            if punch_in and (clip_idx % 2 == 1):
                filt = ET.SubElement(v_entry, "filter")
                ET.SubElement(filt, "property", name="mlt_service").text = "qtblend"
                x_off = -int(round(self.width * 0.05))
                y_off = -int(round(self.height * 0.05))
                new_w = int(round(self.width * 1.10))
                new_h = int(round(self.height * 1.10))
                ET.SubElement(filt, "property", name="rect").text = f"{x_off} {y_off} {new_w} {new_h} 1"
                ET.SubElement(filt, "property", name="kdenlive:filter_name").text = "Descript Punch-In Zoom (110%)"

        # Second playlist for video track (empty, for mix support)
        ET.SubElement(root, "playlist", id="playlist3")

        # Video track tractor
        tractor_v = ET.SubElement(root, "tractor", id="tractor1",
                                  attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
        ET.SubElement(tractor_v, "property", name="kdenlive:track_name").text = "Master Video"
        ET.SubElement(tractor_v, "property", name="kdenlive:timeline_active").text = "1"
        t_v0 = ET.SubElement(tractor_v, "track", producer="playlist2")
        t_v0.set("hide", "audio")
        t_v1 = ET.SubElement(tractor_v, "track", producer="playlist3")
        t_v1.set("hide", "audio")

        # --- 4d. Overlay Track (if lower thirds) ---
        has_overlay = False
        overlay_tractor_id = None
        next_playlist_id = 4
        next_tractor_id = 2

        if lt_producers:
            overlay_pl_id = f"playlist{next_playlist_id}"
            next_playlist_id += 1
            overlay_pl_b_id = f"playlist{next_playlist_id}"
            next_playlist_id += 1
            overlay_tractor_id = f"tractor{next_tractor_id}"
            next_tractor_id += 1

            playlist_overlay = ET.SubElement(root, "playlist", id=overlay_pl_id)
            ET.SubElement(playlist_overlay, "property", name="kdenlive:track_name").text = "Lower Third Overlays"
            ET.SubElement(playlist_overlay, "property", name="kdenlive:timeline_active").text = "1"

            cursor_frame = 0
            sorted_lt = sorted(lt_producers, key=lambda x: x[0].timestamp_sec)

            for speaker, prod_id, lt_clip_id in sorted_lt:
                target_sec = map_source_time_to_timeline(speaker.timestamp_sec, keeps)
                if target_sec is None:
                    continue

                target_frame = int(round(target_sec * fps))
                duration_frames = int(round(speaker.duration_sec * fps))

                if target_frame > cursor_frame:
                    blank_len = target_frame - cursor_frame
                    ET.SubElement(playlist_overlay, "blank", length=str(blank_len))
                    cursor_frame = target_frame

                ol_entry = ET.SubElement(playlist_overlay, "entry", attrib={
                    "producer": prod_id,
                    "in": "0",
                    "out": str(duration_frames - 1)
                })
                ET.SubElement(ol_entry, "property", name="kdenlive:id").text = str(lt_clip_id)
                cursor_frame += duration_frames
                has_overlay = True

            # Second playlist for overlay (empty, for mix support)
            ET.SubElement(root, "playlist", id=overlay_pl_b_id)

            # Overlay track tractor
            tractor_ol = ET.SubElement(root, "tractor", id=overlay_tractor_id,
                                       attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
            ET.SubElement(tractor_ol, "property", name="kdenlive:track_name").text = "Lower Third Overlays"
            ET.SubElement(tractor_ol, "property", name="kdenlive:timeline_active").text = "1"
            ET.SubElement(tractor_ol, "track", producer=overlay_pl_id)
            ET.SubElement(tractor_ol, "track", producer=overlay_pl_b_id)

        # --- 4e. Black track playlist + tractor ---
        playlist_black = ET.SubElement(root, "playlist", id="playlist_black")
        ET.SubElement(playlist_black, "entry", attrib={
            "producer": "black_track",
            "in": "0",
            "out": str(max(0, total_edited_frames - 1))
        })

        tractor_black = ET.SubElement(root, "tractor", id="tractor_black",
                                      attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
        ET.SubElement(tractor_black, "track", producer="playlist_black")

        # ========================================================================
        # 5. Sequence Tractor (the timeline with UUID and transitions)
        # ========================================================================
        seq_tractor = ET.SubElement(root, "tractor", id="tractor_sequence",
                                    attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
        ET.SubElement(seq_tractor, "property", name="kdenlive:uuid").text = sequence_uuid
        ET.SubElement(seq_tractor, "property", name="kdenlive:clipname").text = project_name
        ET.SubElement(seq_tractor, "property", name="kdenlive:producer_type").text = "17"

        track_count = 3 if has_overlay else 2
        ET.SubElement(seq_tractor, "property", name="kdenlive:sequenceproperties.activeTrack").text = "1"
        ET.SubElement(seq_tractor, "property", name="kdenlive:sequenceproperties.hasAudio").text = "1"
        ET.SubElement(seq_tractor, "property", name="kdenlive:sequenceproperties.hasVideo").text = "1"
        ET.SubElement(seq_tractor, "property", name="kdenlive:sequenceproperties.tracks").text = str(track_count)
        ET.SubElement(seq_tractor, "property", name="kdenlive:sequenceproperties.tracksCount").text = str(track_count)

        # Tracks inside the sequence tractor: black, audio, video, [overlay]
        ET.SubElement(seq_tractor, "track", producer="tractor_black")
        ET.SubElement(seq_tractor, "track", producer="tractor0")
        ET.SubElement(seq_tractor, "track", producer="tractor1")
        if has_overlay and overlay_tractor_id:
            ET.SubElement(seq_tractor, "track", producer=overlay_tractor_id)

        # Transitions
        # Audio mix: between black track (a_track=0) and audio track (b_track=1)
        trans_audio = ET.SubElement(seq_tractor, "transition", id="transition_audio")
        ET.SubElement(trans_audio, "property", name="a_track").text = "0"
        ET.SubElement(trans_audio, "property", name="b_track").text = "1"
        ET.SubElement(trans_audio, "property", name="mlt_service").text = "mix"
        ET.SubElement(trans_audio, "property", name="always_active").text = "1"
        ET.SubElement(trans_audio, "property", name="internal_added").text = "237"

        # Composite: video over black
        trans_composite = ET.SubElement(seq_tractor, "transition", id="transition_composite")
        ET.SubElement(trans_composite, "property", name="a_track").text = "0"
        ET.SubElement(trans_composite, "property", name="b_track").text = "2"
        ET.SubElement(trans_composite, "property", name="mlt_service").text = "qtblend"
        ET.SubElement(trans_composite, "property", name="always_active").text = "1"
        ET.SubElement(trans_composite, "property", name="internal_added").text = "237"

        # Overlay composite (if overlay present)
        if has_overlay:
            trans_overlay = ET.SubElement(seq_tractor, "transition", id="transition_overlay")
            ET.SubElement(trans_overlay, "property", name="a_track").text = "2"
            ET.SubElement(trans_overlay, "property", name="b_track").text = "3"
            ET.SubElement(trans_overlay, "property", name="mlt_service").text = "qtblend"
            ET.SubElement(trans_overlay, "property", name="always_active").text = "1"
            ET.SubElement(trans_overlay, "property", name="internal_added").text = "237"

        # ========================================================================
        # 6. Main Project Bin (Kdenlive Media Pool & Document Properties)
        # ========================================================================
        main_bin = ET.SubElement(root, "playlist", id="main_bin")
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.version").text = "1.1"
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.patchversion").text = "0"
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.kdenliveversion").text = "26.08.0"
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.decimalPoint").text = "."
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.activetimeline").text = sequence_uuid
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.activeTrack").text = "1"
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.audioChannels").text = "2"
        ET.SubElement(main_bin, "property", name="kdenlive:docproperties.binsort").text = "0"
        ET.SubElement(main_bin, "property", name="xml_retain").text = "1"

        # Register clips into project bin
        bin_entry_master = ET.SubElement(main_bin, "entry", producer="producer0")
        ET.SubElement(bin_entry_master, "property", name="kdenlive:id").text = str(master_clip_id)

        if lt_producers:
            for _, prod_id, lt_clip_id in lt_producers:
                lt_bin_entry = ET.SubElement(main_bin, "entry", producer=prod_id)
                ET.SubElement(lt_bin_entry, "property", name="kdenlive:id").text = str(lt_clip_id)

        # Register the sequence tractor
        seq_bin_entry = ET.SubElement(main_bin, "entry", producer="tractor_sequence")
        ET.SubElement(seq_bin_entry, "property", name="kdenlive:id").text = str(clip_id_counter)

        # ========================================================================
        # 7. Project Tractor (must be LAST element - required by Gen-5)
        # ========================================================================
        project_tractor = ET.SubElement(root, "tractor", id="tractor_project",
                                        attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})
        ET.SubElement(project_tractor, "property", name="kdenlive:projectTractor").text = "1"
        ET.SubElement(project_tractor, "track", producer="tractor_sequence",
                      attrib={"in": "0", "out": str(max(0, total_edited_frames - 1))})

        # Convert to pretty XML string
        xml_str = ET.tostring(root, encoding="utf-8")
        parsed_str = minidom.parseString(xml_str)
        pretty_xml = parsed_str.toprettyxml(indent="  ", encoding="utf-8").decode("utf-8")

        if output_path:
            out_file = Path(output_path)
            out_file.parent.mkdir(parents=True, exist_ok=True)
            with open(out_file, "w", encoding="utf-8") as f:
                f.write(pretty_xml)

        return pretty_xml
