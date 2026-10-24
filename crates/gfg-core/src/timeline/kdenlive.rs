use std::path::Path;
use uuid::Uuid;

use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

pub struct KdenliveBuilder {
    pub fps: f64,
    pub width: u32,
    pub height: u32,
}

impl Default for KdenliveBuilder {
    fn default() -> Self {
        Self {
            fps: 30.0,
            width: 1920,
            height: 1080,
        }
    }
}

impl KdenliveBuilder {
    pub fn new(fps: f64, width: u32, height: u32) -> Self {
        Self { fps, width, height }
    }

    pub fn build_project(
        &self,
        project_name: &str,
        media_path: &str,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        punch_in: bool,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
        relative_paths: bool,
    ) -> String {
        let fps = self.fps;
        let keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec, 0.15);
        let total_frames = (total_duration_sec * fps).round() as i64;
        let sequence_uuid = Uuid::new_v4().to_string();

        let (media_resource, clip_name) = if relative_paths {
            let name = Path::new(media_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".to_string());
            (media_path.to_string(), name)
        } else {
            let abs_path = std::fs::canonicalize(media_path)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| media_path.to_string());
            let name = Path::new(&abs_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "clip".to_string());
            (abs_path, name)
        };

        let mut clip_id_counter = 2;
        let master_clip_id = clip_id_counter;
        clip_id_counter += 1;

        let mut out = String::with_capacity(8192);
        out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        out.push_str(&format!(
            "<mlt LC_NUMERIC=\"C\" producer=\"main_bin\" version=\"7.24.0\" title=\"{}\">\n",
            escape_xml(project_name)
        ));

        // 1. Profile
        out.push_str(&format!(
            "  <profile description=\"HD {}p {} fps\" width=\"{}\" height=\"{}\" progressive=\"1\" sample_aspect_num=\"1\" sample_aspect_den=\"1\" display_aspect_num=\"16\" display_aspect_den=\"9\" frame_rate_num=\"{}\" frame_rate_den=\"1\" colorspace=\"709\"/>\n",
            self.height, fps as u32, self.width, self.height, fps as u32
        ));

        // 2. Master Media Producer
        out.push_str(&format!(
            "  <producer id=\"producer0\" in=\"0\" out=\"{}\">\n",
            (total_frames - 1).max(0)
        ));
        out.push_str(&format!(
            "    <property name=\"resource\">{}</property>\n",
            escape_xml(&media_resource)
        ));
        out.push_str("    <property name=\"mlt_service\">avformat</property>\n");
        out.push_str("    <property name=\"seekable\">1</property>\n");
        out.push_str("    <property name=\"audio_index\">0</property>\n");
        out.push_str("    <property name=\"video_index\">0</property>\n");
        out.push_str("    <property name=\"mute_on_pause\">0</property>\n");
        out.push_str(&format!(
            "    <property name=\"kdenlive:id\">{}</property>\n",
            master_clip_id
        ));
        out.push_str(&format!(
            "    <property name=\"kdenlive:clipname\">{}</property>\n",
            escape_xml(&clip_name)
        ));
        out.push_str("  </producer>\n");

        // 3. Lower Third Producers
        let mut lt_producers: Vec<(&SpeakerIntro, String, usize)> = Vec::new();
        if let Some(lts) = lower_thirds {
            for (idx, (speaker, png_path)) in lts.iter().enumerate() {
                let lt_clip_id = clip_id_counter;
                clip_id_counter += 1;
                let prod_id = format!("producer_lt_{}", idx);
                let lt_res = if relative_paths {
                    png_path.clone()
                } else {
                    std::fs::canonicalize(png_path)
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_else(|_| png_path.clone())
                };

                out.push_str(&format!("  <producer id=\"{}\">\n", prod_id));
                out.push_str(&format!(
                    "    <property name=\"resource\">{}</property>\n",
                    escape_xml(&lt_res)
                ));
                out.push_str("    <property name=\"mlt_service\">pixbuf</property>\n");
                out.push_str("    <property name=\"ttl\">25</property>\n");
                out.push_str(&format!(
                    "    <property name=\"kdenlive:id\">{}</property>\n",
                    lt_clip_id
                ));
                out.push_str("  </producer>\n");

                lt_producers.push((speaker, prod_id, lt_clip_id));
            }
        }

        // 4a. Black Background Track
        out.push_str(&format!(
            "  <producer id=\"black_track\" in=\"0\" out=\"{}\">\n",
            (total_frames - 1).max(0)
        ));
        out.push_str("    <property name=\"mlt_service\">color</property>\n");
        out.push_str("    <property name=\"resource\">black</property>\n");
        out.push_str(&format!(
            "    <property name=\"length\">{}</property>\n",
            total_frames
        ));
        out.push_str("    <property name=\"aspect_ratio\">1</property>\n");
        out.push_str("  </producer>\n");

        // 4b. Audio Track Playlist (playlist0)
        let mut total_edited_frames: i64 = 0;
        out.push_str("  <playlist id=\"playlist0\">\n");
        out.push_str("    <property name=\"kdenlive:track_name\">Master Audio</property>\n");
        out.push_str("    <property name=\"kdenlive:audio_track\">1</property>\n");
        out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");

        for &(k_start, k_end) in &keeps {
            let in_frame = (k_start * fps).round() as i64;
            let out_frame = (k_end * fps).round() as i64 - 1;
            if out_frame <= in_frame {
                continue;
            }
            total_edited_frames += out_frame - in_frame + 1;
            out.push_str(&format!(
                "    <entry producer=\"producer0\" in=\"{}\" out=\"{}\">\n",
                in_frame, out_frame
            ));
            out.push_str(&format!(
                "      <property name=\"kdenlive:id\">{}</property>\n",
                master_clip_id
            ));
            out.push_str("    </entry>\n");
        }
        out.push_str("  </playlist>\n");
        out.push_str("  <playlist id=\"playlist1\"/>\n");

        // Audio Tractor (tractor0)
        let end_frame = (total_edited_frames - 1).max(0);
        out.push_str(&format!(
            "  <tractor id=\"tractor0\" in=\"0\" out=\"{}\">\n",
            end_frame
        ));
        out.push_str("    <property name=\"kdenlive:track_name\">Master Audio</property>\n");
        out.push_str("    <property name=\"kdenlive:audio_track\">1</property>\n");
        out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");
        out.push_str("    <track producer=\"playlist0\" hide=\"video\"/>\n");
        out.push_str("    <track producer=\"playlist1\" hide=\"video\"/>\n");
        out.push_str("  </tractor>\n");

        // 4c. Video Track Playlist (playlist2)
        out.push_str("  <playlist id=\"playlist2\">\n");
        out.push_str("    <property name=\"kdenlive:track_name\">Master Video</property>\n");
        out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");

        for (clip_idx, &(k_start, k_end)) in keeps.iter().enumerate() {
            let in_frame = (k_start * fps).round() as i64;
            let out_frame = (k_end * fps).round() as i64 - 1;
            if out_frame <= in_frame {
                continue;
            }

            out.push_str(&format!(
                "    <entry producer=\"producer0\" in=\"{}\" out=\"{}\">\n",
                in_frame, out_frame
            ));
            out.push_str(&format!(
                "      <property name=\"kdenlive:id\">{}</property>\n",
                master_clip_id
            ));

            if punch_in && (clip_idx % 2 == 1) {
                out.push_str("      <filter>\n");
                out.push_str("        <property name=\"mlt_service\">qtblend</property>\n");
                let x_off = -((self.width as f64 * 0.05).round() as i32);
                let y_off = -((self.height as f64 * 0.05).round() as i32);
                let new_w = (self.width as f64 * 1.10).round() as u32;
                let new_h = (self.height as f64 * 1.10).round() as u32;
                out.push_str(&format!(
                    "        <property name=\"rect\">{} {} {} {} 1</property>\n",
                    x_off, y_off, new_w, new_h
                ));
                out.push_str("        <property name=\"kdenlive:filter_name\">Descript Punch-In Zoom (110%)</property>\n");
                out.push_str("      </filter>\n");
            }
            out.push_str("    </entry>\n");
        }
        out.push_str("  </playlist>\n");
        out.push_str("  <playlist id=\"playlist3\"/>\n");

        // Video Tractor (tractor1)
        out.push_str(&format!(
            "  <tractor id=\"tractor1\" in=\"0\" out=\"{}\">\n",
            end_frame
        ));
        out.push_str("    <property name=\"kdenlive:track_name\">Master Video</property>\n");
        out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");
        out.push_str("    <track producer=\"playlist2\" hide=\"audio\"/>\n");
        out.push_str("    <track producer=\"playlist3\" hide=\"audio\"/>\n");
        out.push_str("  </tractor>\n");

        // 4d. Overlay Track (if lower thirds)
        let mut has_overlay = false;
        let overlay_tractor_id = "tractor2";

        if !lt_producers.is_empty() {
            out.push_str("  <playlist id=\"playlist4\">\n");
            out.push_str("    <property name=\"kdenlive:track_name\">Lower Third Overlays</property>\n");
            out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");

            let mut cursor_frame = 0;
            let mut sorted_lt = lt_producers.clone();
            sorted_lt.sort_by(|a, b| {
                a.0.timestamp_sec
                    .partial_cmp(&b.0.timestamp_sec)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            for (speaker, prod_id, lt_clip_id) in sorted_lt {
                if let Some(target_sec) = map_source_time_to_timeline(speaker.timestamp_sec, &keeps) {
                    let target_frame = (target_sec * fps).round() as i64;
                    let duration_frames = (speaker.duration_sec * fps).round() as i64;

                    if target_frame > cursor_frame {
                        let blank_len = target_frame - cursor_frame;
                        out.push_str(&format!("    <blank length=\"{}\"/>\n", blank_len));
                        cursor_frame = target_frame;
                    }

                    out.push_str(&format!(
                        "    <entry producer=\"{}\" in=\"0\" out=\"{}\">\n",
                        prod_id,
                        (duration_frames - 1).max(0)
                    ));
                    out.push_str(&format!(
                        "      <property name=\"kdenlive:id\">{}</property>\n",
                        lt_clip_id
                    ));
                    out.push_str("    </entry>\n");

                    cursor_frame += duration_frames;
                    has_overlay = true;
                }
            }

            out.push_str("  </playlist>\n");
            out.push_str("  <playlist id=\"playlist5\"/>\n");

            out.push_str(&format!(
                "  <tractor id=\"{}\" in=\"0\" out=\"{}\">\n",
                overlay_tractor_id, end_frame
            ));
            out.push_str("    <property name=\"kdenlive:track_name\">Lower Third Overlays</property>\n");
            out.push_str("    <property name=\"kdenlive:timeline_active\">1</property>\n");
            out.push_str("    <track producer=\"playlist4\"/>\n");
            out.push_str("    <track producer=\"playlist5\"/>\n");
            out.push_str("  </tractor>\n");
        }

        // 4e. Black Track playlist + tractor
        out.push_str("  <playlist id=\"playlist_black\">\n");
        out.push_str(&format!(
            "    <entry producer=\"black_track\" in=\"0\" out=\"{}\"/>\n",
            end_frame
        ));
        out.push_str("  </playlist>\n");
        out.push_str(&format!(
            "  <tractor id=\"tractor_black\" in=\"0\" out=\"{}\">\n",
            end_frame
        ));
        out.push_str("    <track producer=\"playlist_black\"/>\n");
        out.push_str("  </tractor>\n");

        // 5. Sequence Tractor
        out.push_str(&format!(
            "  <tractor id=\"tractor_sequence\" in=\"0\" out=\"{}\">\n",
            end_frame
        ));
        out.push_str(&format!(
            "    <property name=\"kdenlive:uuid\">{}</property>\n",
            sequence_uuid
        ));
        out.push_str(&format!(
            "    <property name=\"kdenlive:clipname\">{}</property>\n",
            escape_xml(project_name)
        ));
        out.push_str("    <property name=\"kdenlive:producer_type\">17</property>\n");
        let track_count = if has_overlay { 3 } else { 2 };
        out.push_str("    <property name=\"kdenlive:sequenceproperties.activeTrack\">1</property>\n");
        out.push_str("    <property name=\"kdenlive:sequenceproperties.hasAudio\">1</property>\n");
        out.push_str("    <property name=\"kdenlive:sequenceproperties.hasVideo\">1</property>\n");
        out.push_str(&format!(
            "    <property name=\"kdenlive:sequenceproperties.tracks\">{}</property>\n",
            track_count
        ));
        out.push_str(&format!(
            "    <property name=\"kdenlive:sequenceproperties.tracksCount\">{}</property>\n",
            track_count
        ));

        out.push_str("    <track producer=\"tractor_black\"/>\n");
        out.push_str("    <track producer=\"tractor0\"/>\n");
        out.push_str("    <track producer=\"tractor1\"/>\n");
        if has_overlay {
            out.push_str(&format!("    <track producer=\"{}\"/>\n", overlay_tractor_id));
        }

        // Transitions
        out.push_str("    <transition id=\"transition_audio\">\n");
        out.push_str("      <property name=\"a_track\">0</property>\n");
        out.push_str("      <property name=\"b_track\">1</property>\n");
        out.push_str("      <property name=\"mlt_service\">mix</property>\n");
        out.push_str("      <property name=\"always_active\">1</property>\n");
        out.push_str("      <property name=\"internal_added\">237</property>\n");
        out.push_str("    </transition>\n");

        out.push_str("    <transition id=\"transition_composite\">\n");
        out.push_str("      <property name=\"a_track\">0</property>\n");
        out.push_str("      <property name=\"b_track\">2</property>\n");
        out.push_str("      <property name=\"mlt_service\">qtblend</property>\n");
        out.push_str("      <property name=\"always_active\">1</property>\n");
        out.push_str("      <property name=\"internal_added\">237</property>\n");
        out.push_str("    </transition>\n");

        if has_overlay {
            out.push_str("    <transition id=\"transition_overlay\">\n");
            out.push_str("      <property name=\"a_track\">2</property>\n");
            out.push_str("      <property name=\"b_track\">3</property>\n");
            out.push_str("      <property name=\"mlt_service\">qtblend</property>\n");
            out.push_str("      <property name=\"always_active\">1</property>\n");
            out.push_str("      <property name=\"internal_added\">237</property>\n");
            out.push_str("    </transition>\n");
        }
        out.push_str("  </tractor>\n");

        // 6. Main Project Bin
        out.push_str("  <playlist id=\"main_bin\">\n");
        out.push_str("    <property name=\"kdenlive:docproperties.version\">1.1</property>\n");
        out.push_str("    <property name=\"kdenlive:docproperties.patchversion\">0</property>\n");
        out.push_str("    <property name=\"kdenlive:docproperties.kdenliveversion\">26.08.0</property>\n");
        out.push_str("    <property name=\"kdenlive:docproperties.decimalPoint\">.</property>\n");
        out.push_str(&format!(
            "    <property name=\"kdenlive:docproperties.activetimeline\">{}</property>\n",
            sequence_uuid
        ));
        out.push_str("    <property name=\"kdenlive:docproperties.activeTrack\">1</property>\n");
        out.push_str("    <property name=\"kdenlive:docproperties.audioChannels\">2</property>\n");
        out.push_str("    <property name=\"kdenlive:docproperties.binsort\">0</property>\n");
        out.push_str("    <property name=\"xml_retain\">1</property>\n");

        out.push_str("    <entry producer=\"producer0\">\n");
        out.push_str(&format!(
            "      <property name=\"kdenlive:id\">{}</property>\n",
            master_clip_id
        ));
        out.push_str("    </entry>\n");

        for (_, prod_id, lt_clip_id) in &lt_producers {
            out.push_str(&format!("    <entry producer=\"{}\">\n", prod_id));
            out.push_str(&format!(
                "      <property name=\"kdenlive:id\">{}</property>\n",
                lt_clip_id
            ));
            out.push_str("    </entry>\n");
        }

        out.push_str("    <entry producer=\"tractor_sequence\">\n");
        out.push_str(&format!(
            "      <property name=\"kdenlive:id\">{}</property>\n",
            clip_id_counter
        ));
        out.push_str("    </entry>\n");
        out.push_str("  </playlist>\n");

        // 7. Project Tractor wrapper (must be last)
        out.push_str(&format!(
            "  <tractor id=\"tractor_project\" in=\"0\" out=\"{}\">\n",
            end_frame
        ));
        out.push_str("    <property name=\"kdenlive:projectTractor\">1</property>\n");
        out.push_str(&format!(
            "    <track producer=\"tractor_sequence\" in=\"0\" out=\"{}\"/>\n",
            end_frame
        ));
        out.push_str("  </tractor>\n");
        out.push_str("</mlt>\n");

        out
    }
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kdenlive_builder_generation() {
        let builder = KdenliveBuilder::new(30.0, 1920, 1080);
        let xml = builder.build_project(
            "Test Episode",
            "media/test.mp4",
            60.0,
            &[],
            0.25,
            true,
            None,
            true,
        );

        assert!(xml.contains("<mlt LC_NUMERIC=\"C\" producer=\"main_bin\" version=\"7.24.0\""));
        assert!(xml.contains("<tractor id=\"tractor_sequence\""));
        assert!(xml.contains("<tractor id=\"tractor_project\""));
        assert!(xml.contains("kdenlive:docproperties.version"));
    }
}
