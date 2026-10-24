use serde_json::{json, Value};

use crate::models::{CutSegment, SpeakerIntro};
use crate::timeline::{calculate_keep_ranges, map_source_time_to_timeline};

pub struct OTIOBuilder {
    pub fps: f64,
}

impl Default for OTIOBuilder {
    fn default() -> Self {
        Self { fps: 30.0 }
    }
}

impl OTIOBuilder {
    pub fn new(fps: f64) -> Self {
        Self { fps }
    }

    pub fn build_timeline(
        &self,
        timeline_name: &str,
        media_path: &str,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        punch_in: bool,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
    ) -> Value {
        let fps = self.fps;
        let keeps = calculate_keep_ranges(cuts, total_duration_sec, padding_sec, 0.15);

        let mut video_children = Vec::new();
        let mut audio_children = Vec::new();

        for (i, &(k_start, k_end)) in keeps.iter().enumerate() {
            let start_frame = (k_start * fps).round();
            let duration_frames = ((k_end - k_start) * fps).round();

            if duration_frames <= 0.0 {
                continue;
            }

            let source_range = json!({
                "OTIO_SCHEMA": "TimeRange.1",
                "start_time": {
                    "OTIO_SCHEMA": "RationalTime.1",
                    "rate": fps,
                    "value": start_frame
                },
                "duration": {
                    "OTIO_SCHEMA": "RationalTime.1",
                    "rate": fps,
                    "value": duration_frames
                }
            });

            let media_ref = json!({
                "DEFAULT_MEDIA": {
                    "OTIO_SCHEMA": "ExternalReference.1",
                    "metadata": {},
                    "name": "",
                    "available_range": null,
                    "available_image_bounds": null,
                    "target_url": media_path
                }
            });

            let mut metadata = json!({});
            let mut markers = json!([]);

            if punch_in && (i % 2 == 1) {
                metadata = json!({
                    "transform": {
                        "scale": 1.10,
                        "punch_in": true
                    }
                });
                markers = json!([
                    {
                        "OTIO_SCHEMA": "Marker.2",
                        "metadata": {},
                        "name": "Punch-In (110%)",
                        "color": "CYAN",
                        "comment": "",
                        "marked_range": {
                            "OTIO_SCHEMA": "TimeRange.1",
                            "start_time": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "rate": fps,
                                "value": 0.0
                            },
                            "duration": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "rate": fps,
                                "value": duration_frames
                            }
                        }
                    }
                ]);
            }

            let video_clip = json!({
                "OTIO_SCHEMA": "Clip.2",
                "metadata": metadata,
                "name": format!("Clip_{:03}", i + 1),
                "source_range": source_range,
                "effects": [],
                "markers": markers,
                "enabled": true,
                "color": null,
                "media_references": media_ref,
                "active_media_reference_key": "DEFAULT_MEDIA"
            });
            video_children.push(video_clip);

            let audio_clip = json!({
                "OTIO_SCHEMA": "Clip.2",
                "metadata": {},
                "name": format!("Clip_Audio_{:03}", i + 1),
                "source_range": source_range,
                "effects": [],
                "markers": [],
                "enabled": true,
                "color": null,
                "media_references": media_ref,
                "active_media_reference_key": "DEFAULT_MEDIA"
            });
            audio_children.push(audio_clip);
        }

        let mut tracks = vec![
            json!({
                "OTIO_SCHEMA": "Track.1",
                "metadata": {},
                "name": "Master Video",
                "source_range": null,
                "effects": [],
                "markers": [],
                "enabled": true,
                "color": null,
                "children": video_children,
                "kind": "Video"
            }),
            json!({
                "OTIO_SCHEMA": "Track.1",
                "metadata": {},
                "name": "Master Audio",
                "source_range": null,
                "effects": [],
                "markers": [],
                "enabled": true,
                "color": null,
                "children": audio_children,
                "kind": "Audio"
            }),
        ];

        // Lower-Thirds overlay track
        if let Some(lts) = lower_thirds {
            let mut overlay_children = Vec::new();
            let mut cursor_sec = 0.0;
            let mut sorted_lts = lts.to_vec();
            sorted_lts.sort_by(|a, b| {
                a.0.timestamp_sec
                    .partial_cmp(&b.0.timestamp_sec)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            for (speaker, png_path) in sorted_lts {
                if let Some(target_sec) = map_source_time_to_timeline(speaker.timestamp_sec, &keeps) {
                    if target_sec > cursor_sec {
                        let gap_dur = target_sec - cursor_sec;
                        let gap_frames = (gap_dur * fps).round();
                        if gap_frames > 0.0 {
                            overlay_children.push(json!({
                                "OTIO_SCHEMA": "Gap.1",
                                "metadata": {},
                                "name": "",
                                "source_range": {
                                    "OTIO_SCHEMA": "TimeRange.1",
                                    "start_time": {
                                        "OTIO_SCHEMA": "RationalTime.1",
                                        "rate": fps,
                                        "value": 0.0
                                    },
                                    "duration": {
                                        "OTIO_SCHEMA": "RationalTime.1",
                                        "rate": fps,
                                        "value": gap_frames
                                    }
                                },
                                "effects": [],
                                "markers": [],
                                "enabled": true,
                                "color": null
                            }));
                        }
                        cursor_sec = target_sec;
                    }

                    let dur_frames = (speaker.duration_sec * fps).round();
                    let safe_name = format!("LT_{}", speaker.speaker_name.replace(' ', "_"));

                    overlay_children.push(json!({
                        "OTIO_SCHEMA": "Clip.2",
                        "metadata": {},
                        "name": safe_name,
                        "source_range": {
                            "OTIO_SCHEMA": "TimeRange.1",
                            "start_time": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "rate": fps,
                                "value": 0.0
                            },
                            "duration": {
                                "OTIO_SCHEMA": "RationalTime.1",
                                "rate": fps,
                                "value": dur_frames
                            }
                        },
                        "effects": [],
                        "markers": [],
                        "enabled": true,
                        "color": null,
                        "media_references": {
                            "DEFAULT_MEDIA": {
                                "OTIO_SCHEMA": "ExternalReference.1",
                                "metadata": {},
                                "name": "",
                                "available_range": null,
                                "available_image_bounds": null,
                                "target_url": png_path
                            }
                        },
                        "active_media_reference_key": "DEFAULT_MEDIA"
                    }));
                    cursor_sec += speaker.duration_sec;
                }
            }

            if !overlay_children.is_empty() {
                tracks.push(json!({
                    "OTIO_SCHEMA": "Track.1",
                    "metadata": {},
                    "name": "Lower Third Overlays",
                    "source_range": null,
                    "effects": [],
                    "markers": [],
                    "enabled": true,
                    "color": null,
                    "children": overlay_children,
                    "kind": "Video"
                }));
            }
        }

        json!({
            "OTIO_SCHEMA": "Timeline.1",
            "metadata": {},
            "name": timeline_name,
            "global_start_time": null,
            "tracks": {
                "OTIO_SCHEMA": "Stack.1",
                "metadata": {},
                "name": "tracks",
                "source_range": null,
                "effects": [],
                "markers": [],
                "enabled": true,
                "color": null,
                "children": tracks
            }
        })
    }

    pub fn to_string_pretty(
        &self,
        timeline_name: &str,
        media_path: &str,
        total_duration_sec: f64,
        cuts: &[CutSegment],
        padding_sec: f64,
        punch_in: bool,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
    ) -> Result<String, serde_json::Error> {
        let val = self.build_timeline(
            timeline_name,
            media_path,
            total_duration_sec,
            cuts,
            padding_sec,
            punch_in,
            lower_thirds,
        );
        serde_json::to_string_pretty(&val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_otio_builder_generation() {
        let builder = OTIOBuilder::default();
        let val = builder.build_timeline("Test Episode", "media/test.mp4", 100.0, &[], 0.25, true, None);

        assert_eq!(val["OTIO_SCHEMA"], "Timeline.1");
        assert_eq!(val["name"], "Test Episode");
        let tracks = &val["tracks"]["children"];
        assert_eq!(tracks.as_array().unwrap().len(), 2);
        assert_eq!(tracks[0]["name"], "Master Video");
        assert_eq!(tracks[1]["name"], "Master Audio");
    }
}
