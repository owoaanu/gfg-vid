use std::path::Path;

use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

pub struct FCPXMLBuilder {
    pub fps: f64,
    pub timebase: i64,
    pub width: u32,
    pub height: u32,
    pub sample_rate: u32,
}

impl Default for FCPXMLBuilder {
    fn default() -> Self {
        Self {
            fps: 30.0,
            timebase: 30,
            width: 1920,
            height: 1080,
            sample_rate: 48000,
        }
    }
}

impl FCPXMLBuilder {
    pub fn new(fps: f64, width: u32, height: u32, sample_rate: u32) -> Self {
        let timebase = fps.round() as i64;
        Self {
            fps,
            timebase,
            width,
            height,
            sample_rate,
        }
    }

    pub fn build_fcpxml(
        &self,
        project_name: &str,
        media_path: &str,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
        relative_paths: bool,
    ) -> String {
        let (media_name, media_url) = if relative_paths {
            let name = Path::new(media_path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "media.mp4".to_string());
            (name, format!("file:{}", media_path))
        } else {
            let abs_path = std::fs::canonicalize(media_path)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| media_path.to_string());
            let name = Path::new(&abs_path)
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "media.mp4".to_string());
            (name, format!("file://{}", abs_path))
        };

        let fps = self.fps;
        let tb = self.timebase;
        let keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec, 0.15);
        let total_source_frames = (total_duration_sec * fps).round() as i64;

        let mut out = String::with_capacity(8192);
        out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        out.push_str("<!DOCTYPE xmeml>\n");
        out.push_str("<xmeml version=\"5\">\n");
        out.push_str("  <sequence id=\"sequence-1\">\n");
        out.push_str(&format!("    <name>{}</name>\n", escape_xml(project_name)));
        out.push_str("    <rate>\n");
        out.push_str(&format!("      <timebase>{}</timebase>\n", tb));
        out.push_str("      <ntsc>FALSE</ntsc>\n");
        out.push_str("    </rate>\n");
        out.push_str("    <media>\n");

        // Video format & tracks
        out.push_str("      <video>\n");
        out.push_str("        <format>\n");
        out.push_str("          <samplecharacteristics>\n");
        out.push_str("            <rate>\n");
        out.push_str(&format!("              <timebase>{}</timebase>\n", tb));
        out.push_str("              <ntsc>FALSE</ntsc>\n");
        out.push_str("            </rate>\n");
        out.push_str(&format!("            <width>{}</width>\n", self.width));
        out.push_str(&format!("            <height>{}</height>\n", self.height));
        out.push_str("            <anamorphic>FALSE</anamorphic>\n");
        out.push_str("            <pixelaspectratio>square</pixelaspectratio>\n");
        out.push_str("            <fielddominance>none</fielddominance>\n");
        out.push_str("          </samplecharacteristics>\n");
        out.push_str("        </format>\n");
        out.push_str("        <track>\n");

        // Prepare audio track buffer while building video track
        let mut audio_clips = String::new();
        let mut timeline_cursor_frame: i64 = 0;

        for (idx, &(k_start, k_end)) in keeps.iter().enumerate() {
            let in_frame = (k_start * fps).round() as i64;
            let out_frame = (k_end * fps).round() as i64;
            let dur_frames = out_frame - in_frame;
            if dur_frames <= 0 {
                continue;
            }

            let clip_num = idx + 1;
            let start_frame = timeline_cursor_frame;
            let end_frame = timeline_cursor_frame + dur_frames;

            // Video Clipitem
            out.push_str(&format!(
                "          <clipitem id=\"clipitem-{}-v\">\n",
                clip_num
            ));
            out.push_str(&format!(
                "            <name>Clip {:03}</name>\n",
                clip_num
            ));
            out.push_str(&format!(
                "            <duration>{}</duration>\n",
                dur_frames
            ));
            out.push_str("            <rate>\n");
            out.push_str(&format!("              <timebase>{}</timebase>\n", tb));
            out.push_str("            </rate>\n");
            out.push_str(&format!("            <start>{}</start>\n", start_frame));
            out.push_str(&format!("            <end>{}</end>\n", end_frame));
            out.push_str(&format!("            <in>{}</in>\n", in_frame));
            out.push_str(&format!("            <out>{}</out>\n", out_frame));
            out.push_str("            <file id=\"file-master\">\n");
            out.push_str(&format!(
                "              <name>{}</name>\n",
                escape_xml(&media_name)
            ));
            out.push_str(&format!(
                "              <pathurl>{}</pathurl>\n",
                escape_xml(&media_url)
            ));
            out.push_str("              <rate>\n");
            out.push_str(&format!("                <timebase>{}</timebase>\n", tb));
            out.push_str("              </rate>\n");
            out.push_str(&format!(
                "              <duration>{}</duration>\n",
                total_source_frames
            ));
            out.push_str("            </file>\n");
            out.push_str("          </clipitem>\n");

            // Audio Clipitem
            audio_clips.push_str(&format!(
                "          <clipitem id=\"clipitem-{}-a\">\n",
                clip_num
            ));
            audio_clips.push_str(&format!(
                "            <name>Audio {:03}</name>\n",
                clip_num
            ));
            audio_clips.push_str(&format!(
                "            <duration>{}</duration>\n",
                dur_frames
            ));
            audio_clips.push_str("            <rate>\n");
            audio_clips.push_str(&format!("              <timebase>{}</timebase>\n", tb));
            audio_clips.push_str("            </rate>\n");
            audio_clips.push_str(&format!("            <start>{}</start>\n", start_frame));
            audio_clips.push_str(&format!("            <end>{}</end>\n", end_frame));
            audio_clips.push_str(&format!("            <in>{}</in>\n", in_frame));
            audio_clips.push_str(&format!("            <out>{}</out>\n", out_frame));
            audio_clips.push_str("            <file id=\"file-master\"/>\n");
            audio_clips.push_str("          </clipitem>\n");

            timeline_cursor_frame = end_frame;
        }

        out.push_str("        </track>\n");

        // Optional Lower Third Overlay Track
        if let Some(lts) = lower_thirds {
            if !lts.is_empty() {
                out.push_str("        <track>\n");
                for (lt_idx, (sp, png_path)) in lts.iter().enumerate() {
                    if let Some(timeline_t) = map_source_time_to_timeline(sp.timestamp_sec, &keeps) {
                        let lt_start_frame = (timeline_t * fps).round() as i64;
                        let lt_dur_frames = (sp.duration_sec * fps).round() as i64;
                        let lt_end_frame = lt_start_frame + lt_dur_frames;

                        let (lt_name, lt_url) = if relative_paths {
                            let name = Path::new(png_path)
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "lower_third.png".to_string());
                            (name, format!("file:{}", png_path))
                        } else {
                            let abs = std::fs::canonicalize(png_path)
                                .map(|p| p.to_string_lossy().to_string())
                                .unwrap_or_else(|_| png_path.clone());
                            let name = Path::new(&abs)
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "lower_third.png".to_string());
                            (name, format!("file://{}", abs))
                        };

                        out.push_str(&format!(
                            "          <clipitem id=\"clip-lt-{}\">\n",
                            lt_idx + 1
                        ));
                        out.push_str(&format!(
                            "            <name>Lower Third: {}</name>\n",
                            escape_xml(&sp.speaker_name)
                        ));
                        out.push_str(&format!(
                            "            <duration>{}</duration>\n",
                            lt_dur_frames
                        ));
                        out.push_str("            <rate>\n");
                        out.push_str(&format!("              <timebase>{}</timebase>\n", tb));
                        out.push_str("            </rate>\n");
                        out.push_str(&format!(
                            "            <start>{}</start>\n",
                            lt_start_frame
                        ));
                        out.push_str(&format!("            <end>{}</end>\n", lt_end_frame));
                        out.push_str("            <in>0</in>\n");
                        out.push_str(&format!("            <out>{}</out>\n", lt_dur_frames));
                        out.push_str(&format!(
                            "            <file id=\"file-lt-{}\">\n",
                            lt_idx + 1
                        ));
                        out.push_str(&format!(
                            "              <name>{}</name>\n",
                            escape_xml(&lt_name)
                        ));
                        out.push_str(&format!(
                            "              <pathurl>{}</pathurl>\n",
                            escape_xml(&lt_url)
                        ));
                        out.push_str("              <rate>\n");
                        out.push_str(&format!("                <timebase>{}</timebase>\n", tb));
                        out.push_str("              </rate>\n");
                        out.push_str(&format!(
                            "              <duration>{}</duration>\n",
                            lt_dur_frames
                        ));
                        out.push_str("            </file>\n");
                        out.push_str("          </clipitem>\n");
                    }
                }
                out.push_str("        </track>\n");
            }
        }

        out.push_str("      </video>\n");

        // Audio Section
        out.push_str("      <audio>\n");
        out.push_str("        <format>\n");
        out.push_str("          <samplecharacteristics>\n");
        out.push_str("            <depth>16</depth>\n");
        out.push_str(&format!(
            "            <samplerate>{}</samplerate>\n",
            self.sample_rate
        ));
        out.push_str("          </samplecharacteristics>\n");
        out.push_str("        </format>\n");
        out.push_str("        <track>\n");
        out.push_str(&audio_clips);
        out.push_str("        </track>\n");
        out.push_str("      </audio>\n");

        out.push_str("    </media>\n");
        out.push_str(&format!(
            "    <duration>{}</duration>\n",
            timeline_cursor_frame
        ));
        out.push_str("  </sequence>\n");
        out.push_str("</xmeml>\n");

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
    fn test_fcpxml_builder_generation() {
        let builder = FCPXMLBuilder::default();
        let xml = builder.build_fcpxml(
            "Episode 01 Cut",
            "input/test.mp4",
            120.0,
            &[],
            0.25,
            None,
            true,
        );

        assert!(xml.contains("<xmeml version=\"5\">"));
        assert!(xml.contains("<sequence id=\"sequence-1\">"));
        assert!(xml.contains("<name>Episode 01 Cut</name>"));
        assert!(xml.contains("<file id=\"file-master\">"));
        assert!(xml.contains("<samplerate>48000</samplerate>"));
    }
}
