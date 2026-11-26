use anyhow::Result;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::media::MediaInfo;
use crate::models::{EpisodeReviewState, SpeakerIntro};
use crate::timeline::fcpxml::FCPXMLBuilder;
use crate::timeline::kdenlive::KdenliveBuilder;
use crate::timeline::otio::OTIOBuilder;
use crate::timeline::{
    calculate_keep_ranges, format_srt, format_vtt, retime_chapters_to_timeline,
    retime_cues_to_timeline,
};
use crate::vtt::parse_vtt_file;

pub struct ProjectPackager {
    pub fps: f64,
    pub width: u32,
    pub height: u32,
    pub audio_sample_rate: u32,
}

impl Default for ProjectPackager {
    fn default() -> Self {
        Self {
            fps: 30.0,
            width: 1920,
            height: 1080,
            audio_sample_rate: 48000,
        }
    }
}

use std::collections::HashMap;

pub struct BundleResult {
    pub bundle_dir: PathBuf,
    pub zip_path: PathBuf,
    pub zip_size_bytes: u64,
    pub generated_files: HashMap<String, PathBuf>,
    pub dest_video: Option<String>,
}

impl ProjectPackager {
    pub fn new(fps: f64) -> Self {
        Self {
            fps,
            ..Self::default()
        }
    }

    pub fn with_media_info(info: &MediaInfo) -> Self {
        Self {
            fps: info.fps,
            width: info.width,
            height: info.height,
            audio_sample_rate: info.audio_sample_rate,
        }
    }

    pub fn create_bundle<P: AsRef<Path>>(
        &self,
        state: &EpisodeReviewState,
        output_dir: P,
        project_title: Option<&str>,
        project_slug: Option<&str>,
        video_source_path: Option<&str>,
        lower_thirds: Option<&[(SpeakerIntro, String)]>,
        formats: &[&str],
        punch_in: bool,
        bundle_mode: &str, // "full" or "lightweight"
    ) -> Result<BundleResult> {
        let out_dir = output_dir.as_ref();
        fs::create_dir_all(out_dir)?;

        let title = project_title
            .unwrap_or(if !state.title.is_empty() {
                &state.title
            } else {
                "Episode Project"
            });
        let default_slug = format!("episode_{:02}", state.episode_id);
        let slug = project_slug.unwrap_or(&default_slug);

        let bundle_dir_name = format!("{}_project_bundle", slug);
        let bundle_dir = out_dir.join(&bundle_dir_name);
        let media_dir = bundle_dir.join("media");
        let assets_dir = bundle_dir.join("assets");
        let meta_dir = bundle_dir.join("metadata");

        fs::create_dir_all(&bundle_dir)?;
        fs::create_dir_all(&media_dir)?;
        fs::create_dir_all(&assets_dir)?;
        fs::create_dir_all(&meta_dir)?;

        // 1. Resolve source video file
        let src_video = video_source_path
            .map(PathBuf::from)
            .or_else(|| {
                if !state.video_file.is_empty() {
                    Some(PathBuf::from(&state.video_file))
                } else {
                    None
                }
            });

        let video_filename = src_video
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{}.mp4", slug));

        let dest_video = media_dir.join(&video_filename);
        let rel_media_path = format!("media/{}", video_filename);

        if bundle_mode == "full" {
            if let Some(ref sv) = src_video {
                if sv.exists() && sv != &dest_video {
                    // Try hardlink, fallback to copy
                    if fs::hard_link(sv, &dest_video).is_err() {
                        fs::copy(sv, &dest_video)?;
                    }
                }
            }
        } else {
            let placeholder = media_dir.join(format!("PLACE_{}_HERE.txt", video_filename));
            let content = format!(
                "=== Video Media Placement ===\n\n\
                To connect media seamlessly, place your source video file named:\n  {}\n\n\
                directly inside this 'media/' folder.\n\
                All timeline project files (.kdenlive, .fcpxml, .otio) reference this relative path.\n",
                video_filename
            );
            fs::write(placeholder, content)?;
        }

        // 2. Bundle lower third assets
        let mut bundle_lower_thirds: Vec<(SpeakerIntro, String)> = Vec::new();
        if let Some(lts) = lower_thirds {
            for (speaker, png_path) in lts {
                let p = Path::new(png_path);
                if p.exists() {
                    let dest_png = assets_dir.join(p.file_name().unwrap());
                    fs::copy(p, &dest_png)?;
                    bundle_lower_thirds.push((
                        speaker.clone(),
                        format!("assets/{}", p.file_name().unwrap().to_string_lossy()),
                    ));
                }
            }
        }

        // 3. Generate Timeline Projects
        let formats_vec = if formats.is_empty() {
            vec!["kdenlive", "fcpxml", "otio"]
        } else {
            formats.to_vec()
        };

        let lts_slice = if bundle_lower_thirds.is_empty() {
            None
        } else {
            Some(bundle_lower_thirds.as_slice())
        };

        let mut generated_files = HashMap::new();

        if formats_vec.contains(&"kdenlive") || formats_vec.contains(&"all") {
            let k_builder = KdenliveBuilder::new(self.fps, self.width, self.height);
            let kdenlive_xml = k_builder.build_project(
                title,
                &rel_media_path,
                state.total_duration_sec,
                &state.cuts,
                state.padding_sec,
                punch_in,
                lts_slice,
                true,
            );
            let p = bundle_dir.join(format!("{}.kdenlive", slug));
            fs::write(&p, kdenlive_xml)?;
            generated_files.insert("kdenlive".to_string(), p);
        }

        if formats_vec.contains(&"fcpxml") || formats_vec.contains(&"all") {
            let f_builder =
                FCPXMLBuilder::new(self.fps, self.width, self.height, self.audio_sample_rate);
            let fcpxml_content = f_builder.build_fcpxml(
                title,
                &rel_media_path,
                state.total_duration_sec,
                &state.cuts,
                state.padding_sec,
                lts_slice,
                true,
            );
            let p = bundle_dir.join(format!("{}.fcpxml", slug));
            fs::write(&p, fcpxml_content)?;
            generated_files.insert("fcpxml".to_string(), p);
        }

        if formats_vec.contains(&"otio") || formats_vec.contains(&"all") {
            let o_builder = OTIOBuilder::new(self.fps);
            let otio_json = o_builder.to_string_pretty(
                title,
                &rel_media_path,
                state.total_duration_sec,
                &state.cuts,
                state.padding_sec,
                punch_in,
                lts_slice,
            )?;
            let p = bundle_dir.join(format!("{}.otio", slug));
            fs::write(&p, otio_json)?;
            generated_files.insert("otio".to_string(), p);
        }

        // 4. Metadata Files (with post-cut re-timed chapters and subtitles)
        let keeps = calculate_keep_ranges(
            &state.cuts,
            state.total_duration_sec,
            state.padding_sec,
            0.15,
        );
        let shifted_chapters = retime_chapters_to_timeline(&state.chapters, &keeps);

        let mut yt_text = format!("=== {} ===\n\n", title);
        if !state.summary.is_empty() {
            yt_text.push_str(&format!("ABOUT THIS EPISODE:\n{}\n\n", state.summary));
        }
        yt_text.push_str("TIMESTAMPS / CHAPTERS (EDITED TIMELINE):\n");
        for ch in &shifted_chapters {
            yt_text.push_str(&format!("{} {}\n", ch.time_str, ch.title));
        }
        fs::write(meta_dir.join("youtube_chapters.txt"), yt_text)?;

        if !state.vtt_file.is_empty() && Path::new(&state.vtt_file).exists() {
            if let Ok(raw_cues) = parse_vtt_file(&state.vtt_file) {
                let retimed = retime_cues_to_timeline(&raw_cues, &keeps);
                if !retimed.is_empty() {
                    let srt_path = meta_dir.join(format!("{}_edited.srt", slug));
                    let vtt_path = meta_dir.join(format!("{}_edited.vtt", slug));
                    let _ = fs::write(&srt_path, format_srt(&retimed));
                    let _ = fs::write(&vtt_path, format_vtt(&retimed));
                    generated_files.insert("srt".to_string(), srt_path);
                    generated_files.insert("vtt".to_string(), vtt_path);
                }
            }
        }

        let state_json = serde_json::to_string_pretty(&state)?;
        fs::write(meta_dir.join("review_state.json"), state_json)?;

        // 5. README for editors
        let readme_content = format!(
            "# Editorial Bundle: {}\n\n\
            This bundle contains synchronized multi-track project timelines configured with relative paths.\n\n\
            ## Included Formats\n\
            - Kdenlive: `{}.kdenlive` (Generation 5 / 23.04+)\n\
            - Final Cut Pro XML: `{}.fcpxml` (DaVinci Resolve / Premiere Pro)\n\
            - OpenTimelineIO: `{}.otio`\n\n\
            ## Directory Layout\n\
            - `media/`: Source video file (`{}`)\n\
            - `assets/`: Broadcast graphics & lower thirds\n\
            - `metadata/`: Shifted YouTube chapters, re-timed subtitles (.srt/.vtt), and review decisions\n",
            title, slug, slug, slug, video_filename
        );
        fs::write(bundle_dir.join("README_FOR_EDITORS.md"), readme_content)?;

        // 6. Zip archive (streamed to avoid loading large video files into RAM)
        let zip_path = out_dir.join(format!("{}.zip", bundle_dir_name));
        let zip_file = File::create(&zip_path)?;
        let mut zip_writer = ZipWriter::new(zip_file);

        let walk = WalkDir::new(&bundle_dir);
        let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for entry in walk.into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            let name = path.strip_prefix(out_dir)?;

            if path.is_file() {
                zip_writer.start_file(name.to_string_lossy(), options)?;
                let mut f = File::open(path)?;
                io::copy(&mut f, &mut zip_writer)?;
            } else if !name.as_os_str().is_empty() {
                zip_writer.add_directory(name.to_string_lossy(), options)?;
            }
        }
        zip_writer.finish()?;

        let zip_size_bytes = fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
        let dest_video_str = if bundle_mode == "full" && dest_video.exists() {
            Some(dest_video.to_string_lossy().to_string())
        } else {
            None
        };

        Ok(BundleResult {
            bundle_dir,
            zip_path,
            zip_size_bytes,
            generated_files,
            dest_video: dest_video_str,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_project_packager_bundle() {
        let tmp = tempdir().unwrap();
        let state = EpisodeReviewState {
            episode_id: 1,
            title: "Packager Test".into(),
            series_name: "Webinar".into(),
            video_file: "test.mp4".into(),
            vtt_file: "test.vtt".into(),
            total_duration_sec: 60.0,
            padding_sec: 0.25,
            skip_asset_generation: false,
            cuts: vec![],
            chapters: vec![],
            speakers: vec![],
            shorts: vec![],
            short_crop: None,
            finishing: Default::default(),
            summary: "".into(),
            is_finalized: false,
            updated_at: "".into(),
        };

        let packager = ProjectPackager::default();
        let res = packager
            .create_bundle(
                &state,
                tmp.path(),
                Some("Test Project"),
                Some("ep01_test"),
                None,
                None,
                &["kdenlive", "fcpxml", "otio"],
                true,
                "lightweight",
            )
            .unwrap();

        assert!(res.bundle_dir.exists());
        assert!(res.bundle_dir.join("ep01_test.kdenlive").exists());
        assert!(res.bundle_dir.join("ep01_test.fcpxml").exists());
        assert!(res.bundle_dir.join("ep01_test.otio").exists());
        assert!(res.bundle_dir.join("metadata/youtube_chapters.txt").exists());
        assert!(res.zip_path.exists());
    }
}
