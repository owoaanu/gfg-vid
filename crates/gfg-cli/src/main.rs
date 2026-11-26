use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use colored::Colorize;
use dotenvy::dotenv;
use std::fs;
use std::path::{Path, PathBuf};

use gfg_core::assets::AssetGenerator;
use gfg_core::audio::AudioAnalyzer;
use gfg_core::config::ConfigManager;
use gfg_core::gemini::GeminiAnalyzer;
use gfg_core::models::{EpisodeConfig, EpisodeReviewState, SpeakerIntro};
use gfg_core::packager::ProjectPackager;
use gfg_core::render::FFmpegRenderer;
use gfg_core::state::StateStore;
use gfg_core::vtt::{
    detect_mechanical_cuts, generate_editorial_transcript_text, parse_vtt_file,
    seconds_to_timestamp,
};

#[derive(Parser, Debug)]
#[command(
    name = "gfg-cli",
    version,
    about = "Headless CLI for Automated Webinar Video Pipeline"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Parse VTT, analyze with Gemini, and create review state
    Analyze {
        #[arg(long, help = "Path to raw video MP4 file")]
        video: Option<String>,

        #[arg(long, help = "Path to WebVTT transcript file")]
        vtt: Option<String>,

        #[arg(short, long, help = "Episode number (optional, defaults to 1)")]
        episode: Option<usize>,

        #[arg(long, help = "Episode/project title (defaults to filename)")]
        title: Option<String>,

        #[arg(long, help = "Webinar series name")]
        series: Option<String>,

        #[arg(long, help = "Primary presenter full name")]
        speaker: Option<String>,

        #[arg(long, help = "Presenter role / title")]
        speaker_title: Option<String>,

        #[arg(long, default_value = "output", help = "Output destination folder")]
        output_dir: String,

        #[arg(long, default_value_t = 0.25, help = "Speech boundary padding buffer in seconds")]
        padding: f64,

        #[arg(long, help = "Skip lower-third graphic asset generation")]
        skip_assets: bool,

        #[arg(long, help = "Gemini model name")]
        model: Option<String>,

        #[arg(
            long,
            default_value = "standard",
            help = "Editorial pruning style: 'standard' or 'descript_aggressive'"
        )]
        editorial_mode: String,

        #[arg(
            long,
            default_value_t = 1.5,
            help = "Minimum silence gap in seconds (default: 1.5s)"
        )]
        min_silence: f64,

        #[arg(
            long,
            default_value_t = false,
            help = "Disable FFmpeg silencedetect acoustic analysis"
        )]
        no_acoustic: bool,

        #[arg(long, help = "Bypass cache and force Gemini API call")]
        force: bool,
    },

    /// Build Kdenlive project / OTIO / FCPXML timeline and branding assets from review state
    Build {
        #[arg(short, long, help = "Episode number")]
        episode: usize,

        #[arg(
            short,
            long,
            default_value = "both",
            help = "Timeline output format: kdenlive, otio, fcpxml, both, all"
        )]
        format: String,

        #[arg(long, help = "Output destination folder")]
        output_dir: Option<String>,

        #[arg(long, help = "Override speech padding buffer in seconds")]
        padding: Option<f64>,

        #[arg(
            long,
            help = "Disable Descript-style alternating 110% zoom punch-in markers"
        )]
        no_punch_in: bool,

        #[arg(long, help = "Skip lower-third graphic asset generation")]
        skip_assets: Option<bool>,

        #[arg(
            long,
            alias = "package",
            help = "Create self-contained portable .zip project bundle with relative paths"
        )]
        bundle: bool,

        #[arg(
            long,
            default_value = "full",
            help = "Bundle mode: 'full' (includes video) or 'lightweight' (timelines/assets only)"
        )]
        bundle_mode: String,

        #[arg(long, default_value_t = 30.0, help = "Timeline frame rate")]
        fps: f64,
    },

    /// Directly render rough cut MP4 via FFmpeg with 10ms audio crossfades
    Render {
        #[arg(short, long, help = "Episode number")]
        episode: usize,

        #[arg(long, help = "Output destination folder")]
        output_dir: Option<String>,

        #[arg(
            long,
            default_value = "draft",
            help = "Encoding quality: 'draft' (ultrafast) or 'high' (crf 19)"
        )]
        quality: String,

        #[arg(long, help = "Override speech padding buffer in seconds")]
        padding: Option<f64>,

        #[arg(long, help = "Skip lower-third graphic asset generation")]
        skip_assets: Option<bool>,
    },

    /// Analyze all configured episodes whose transcripts exist in input/
    BatchAnalyze {
        #[arg(long, help = "Gemini model name")]
        model: Option<String>,

        #[arg(
            long,
            default_value = "standard",
            help = "Editorial pruning style: 'standard' or 'descript_aggressive'"
        )]
        editorial_mode: String,

        #[arg(long, default_value_t = 1.5, help = "Minimum silence gap in seconds")]
        min_silence: f64,

        #[arg(long, help = "Bypass cache and force Gemini API call")]
        force: bool,
    },

    /// Build timelines for all episodes with saved review states
    BatchBuild {
        #[arg(
            short,
            long,
            default_value = "all",
            help = "Timeline output format: kdenlive, otio, fcpxml, both, all"
        )]
        format: String,

        #[arg(long, help = "Output destination folder")]
        output_dir: Option<String>,

        #[arg(long, help = "Override speech padding buffer in seconds")]
        padding: Option<f64>,

        #[arg(long, help = "Disable alternating 110% zoom punch-in markers")]
        no_punch_in: bool,

        #[arg(long, help = "Skip lower-third graphic asset generation")]
        skip_assets: Option<bool>,

        #[arg(
            long,
            alias = "package",
            help = "Package into self-contained .zip bundles"
        )]
        bundle: bool,

        #[arg(long, default_value = "full", help = "Bundle mode: 'full' or 'lightweight'")]
        bundle_mode: String,

        #[arg(long, default_value_t = 30.0, help = "Timeline frame rate")]
        fps: f64,
    },

    /// Display current review and metrics status for an episode
    Status {
        #[arg(short, long, help = "Episode number")]
        episode: usize,
    },

    /// List all reviewed episodes/sessions in cache
    Sessions,
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenv();

    let cli = Cli::parse();

    match cli.command {
        Commands::Analyze {
            video,
            vtt,
            episode,
            title,
            series,
            speaker,
            speaker_title,
            output_dir,
            padding,
            skip_assets,
            model,
            editorial_mode,
            min_silence,
            no_acoustic,
            force,
        } => {
            cmd_analyze(
                video,
                vtt,
                episode,
                title,
                series,
                speaker,
                speaker_title,
                output_dir,
                padding,
                skip_assets,
                model,
                editorial_mode,
                min_silence,
                !no_acoustic,
                force,
            )
            .await?;
        }
        Commands::Build {
            episode,
            format,
            output_dir,
            padding,
            no_punch_in,
            skip_assets,
            bundle,
            bundle_mode,
            fps,
        } => {
            cmd_build(
                episode,
                &format,
                output_dir,
                padding,
                !no_punch_in,
                skip_assets,
                bundle,
                &bundle_mode,
                fps,
            )?;
        }
        Commands::Render {
            episode,
            output_dir,
            quality,
            padding,
            skip_assets,
        } => {
            cmd_render(episode, output_dir, &quality, padding, skip_assets).await?;
        }
        Commands::BatchAnalyze {
            model,
            editorial_mode,
            min_silence,
            force,
        } => {
            cmd_batch_analyze(model, &editorial_mode, min_silence, force).await?;
        }
        Commands::BatchBuild {
            format,
            output_dir,
            padding,
            no_punch_in,
            skip_assets,
            bundle,
            bundle_mode,
            fps,
        } => {
            cmd_batch_build(
                &format,
                output_dir,
                padding,
                !no_punch_in,
                skip_assets,
                bundle,
                &bundle_mode,
                fps,
            )?;
        }
        Commands::Status { episode } => {
            cmd_status(episode)?;
        }
        Commands::Sessions => {
            cmd_sessions()?;
        }
    }

    Ok(())
}

fn resolve_path(given: &str) -> PathBuf {
    let p = PathBuf::from(given);
    if p.exists() {
        p
    } else {
        let in_p = Path::new("input").join(p.file_name().unwrap_or_default());
        if in_p.exists() {
            in_p
        } else {
            p
        }
    }
}

async fn cmd_analyze(
    video_arg: Option<String>,
    vtt_arg: Option<String>,
    episode_arg: Option<usize>,
    title_arg: Option<String>,
    series_arg: Option<String>,
    speaker_arg: Option<String>,
    speaker_title_arg: Option<String>,
    output_dir_arg: String,
    padding_arg: f64,
    skip_assets_arg: bool,
    model_arg: Option<String>,
    editorial_mode: String,
    min_silence: f64,
    acoustic: bool,
    force: bool,
) -> Result<()> {
    let config_mgr = ConfigManager::default();

    let (episode_id, title, series_name, video_path, vtt_path, padding_sec, skip_assets) =
        if video_arg.is_some() || vtt_arg.is_some() {
            let v_str = video_arg
                .ok_or_else(|| anyhow!("Both --video and --vtt must be specified for custom media."))?;
            let vtt_str = vtt_arg
                .ok_or_else(|| anyhow!("Both --video and --vtt must be specified for custom media."))?;

            let v_path = resolve_path(&v_str);
            let vtt_p = resolve_path(&vtt_str);

            if !v_path.exists() {
                return Err(anyhow!("Video file not found at: {}", v_str));
            }
            if !vtt_p.exists() {
                return Err(anyhow!("VTT file not found at: {}", vtt_str));
            }

            let ep_id = episode_arg.unwrap_or(1);
            let t = title_arg.unwrap_or_else(|| {
                v_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().replace('_', " "))
                    .unwrap_or_else(|| "Episode".to_string())
            });
            let s_name = series_arg.unwrap_or_else(|| "Webinar Series".to_string());
            let spk = speaker_arg.unwrap_or_default();
            let spk_title = speaker_title_arg.unwrap_or_default();

            let ep_cfg = EpisodeConfig {
                episode_id: ep_id,
                title: t.clone(),
                series_name: s_name.clone(),
                primary_speaker: spk,
                primary_speaker_title: spk_title,
                video_file: v_path.to_string_lossy().to_string(),
                vtt_file: vtt_p.to_string_lossy().to_string(),
                output_dir: output_dir_arg,
                default_padding_sec: padding_arg,
                skip_asset_generation: skip_assets_arg,
            };
            let _ = config_mgr.upsert_episode_config(ep_cfg);

            (ep_id, t, s_name, v_path, vtt_p, padding_arg, skip_assets_arg)
        } else {
            let ep_id = episode_arg.ok_or_else(|| {
                anyhow!("Either provide --video and --vtt, or specify --episode to use config/episodes.json")
            })?;

            let ep_cfg = config_mgr
                .get_episode_config(ep_id)?
                .ok_or_else(|| anyhow!("Episode {} not found in config/episodes.json", ep_id))?;

            let v_path = resolve_path(&ep_cfg.video_file);
            let vtt_p = resolve_path(&ep_cfg.vtt_file);

            if !vtt_p.exists() {
                return Err(anyhow!("VTT file not found at: {:?}", vtt_p));
            }

            (
                ep_id,
                ep_cfg.title.clone(),
                ep_cfg.series_name.clone(),
                v_path,
                vtt_p,
                ep_cfg.default_padding_sec,
                ep_cfg.skip_asset_generation,
            )
        };

    println!(
        "{} Ingesting VTT transcript: {}",
        "[*]".cyan().bold(),
        vtt_path.display()
    );
    let cues = parse_vtt_file(&vtt_path)?;
    if cues.is_empty() {
        return Err(anyhow!("No cues parsed from WebVTT file: {:?}", vtt_path));
    }

    let total_duration = cues.last().map(|c| c.end_sec).unwrap_or(0.0);
    println!(
        "{} Parsed {} cues. Estimated duration: {}",
        "[*]".cyan().bold(),
        cues.len(),
        seconds_to_timestamp(total_duration, false).green()
    );

    // 1. Detect mechanical cuts
    let mut mechanical_cuts = detect_mechanical_cuts(&cues, min_silence, true);

    // 2. Filler words
    let audio_analyzer = AudioAnalyzer::default();
    let filler_cuts = audio_analyzer.detect_filler_words(&cues);
    if !filler_cuts.is_empty() {
        println!(
            "{} Detected {} conversational filler tics (um, uh, you know)",
            "[*]".cyan().bold(),
            filler_cuts.len()
        );
        mechanical_cuts.extend(filler_cuts);
    }

    // 3. Acoustic silence detection
    if video_path.exists() && acoustic {
        println!(
            "{} Scanning audio waveform with FFmpeg silencedetect...",
            "[*]".cyan().bold()
        );
        match audio_analyzer
            .detect_acoustic_silences(&video_path, min_silence, -30.0)
            .await
        {
            Ok(acoustic_silences) => {
                println!(
                    "{} Reconciling {} acoustic silences with transcript cues...",
                    "[*]".cyan().bold(),
                    acoustic_silences.len()
                );
                mechanical_cuts = audio_analyzer.reconcile_cuts(&mechanical_cuts, &acoustic_silences, 0.75);
            }
            Err(e) => {
                println!(
                    "{} Warning: Acoustic silence detection skipped ({})",
                    "[!]".yellow().bold(),
                    e
                );
            }
        }
    }

    println!(
        "{} Total detected candidate cuts: {}",
        "[*]".cyan().bold(),
        mechanical_cuts.len()
    );

    let editorial_text = generate_editorial_transcript_text(&cues, true);

    println!(
        "{} Querying Gemini Semantic Editorial Analyzer for Episode {} (Mode: {})...",
        "[*]".cyan().bold(),
        episode_id,
        editorial_mode.yellow()
    );

    let mut analyzer = GeminiAnalyzer::default();
    if let Some(m) = model_arg {
        analyzer.model_name = m;
    }

    let analysis = analyzer
        .analyze_transcript(
            episode_id,
            &editorial_text,
            &series_name,
            &title,
            &editorial_mode,
            Some(&mechanical_cuts),
            force,
        )
        .await?;

    let tech_count = analysis
        .cuts
        .iter()
        .filter(|c| format!("{:?}", c.category).to_uppercase() == "TECHNICAL")
        .count();
    let sem_count = analysis
        .cuts
        .iter()
        .filter(|c| format!("{:?}", c.category).to_uppercase() == "SEMANTIC")
        .count();

    println!(
        "{} Identified {} proposed cuts:",
        "[+]".green().bold(),
        analysis.cuts.len()
    );
    println!("    • Technical cuts: {}", tech_count);
    println!("    • Semantic cuts:  {}", sem_count);
    println!(
        "{} Generated {} YouTube chapters.",
        "[+]".green().bold(),
        analysis.chapters.len()
    );

    // Initialize review state
    let store = StateStore::default();
    let mut state = EpisodeReviewState {
        episode_id,
        title,
        series_name,
        video_file: video_path.to_string_lossy().to_string(),
        vtt_file: vtt_path.to_string_lossy().to_string(),
        total_duration_sec: total_duration,
        padding_sec,
        skip_asset_generation: skip_assets,
        cuts: analysis.cuts,
        chapters: analysis.chapters,
        speakers: analysis.speakers,
        shorts: Vec::new(),
        short_crop: None,
        finishing: Default::default(),
        summary: analysis.summary,
        is_finalized: false,
        updated_at: String::new(),
    };

    let saved_path = store.save_state(&mut state)?;
    println!(
        "{} Review state saved to: {}",
        "[✓]".green().bold(),
        saved_path.display()
    );
    println!("\nNext steps:");
    println!(
        "  • Export timelines directly via CLI:       {} build --episode {}",
        "gfg-cli".bold(),
        episode_id
    );
    println!(
        "  • Create a self-contained zip bundle:     {} build --episode {} --bundle",
        "gfg-cli".bold(),
        episode_id
    );
    println!(
        "  • Direct render rough-cut MP4:            {} render --episode {}",
        "gfg-cli".bold(),
        episode_id
    );

    Ok(())
}

fn cmd_build(
    episode: usize,
    format_arg: &str,
    output_dir_arg: Option<String>,
    padding_arg: Option<f64>,
    punch_in: bool,
    skip_assets_arg: Option<bool>,
    _bundle: bool,
    bundle_mode: &str,
    fps: f64,
) -> Result<()> {
    let store = StateStore::default();
    let mut state = store
        .load_state(episode)?
        .ok_or_else(|| anyhow!("Review state for Episode {} not found. Run analyze first.", episode))?;

    let config_mgr = ConfigManager::default();
    let ep_config = config_mgr.get_episode_config(episode)?;
    let series_config = config_mgr.load_series_config().unwrap_or_default();

    let out_dir = PathBuf::from(
        output_dir_arg
            .or_else(|| ep_config.as_ref().map(|c| c.output_dir.clone()))
            .unwrap_or_else(|| "output".to_string()),
    );
    fs::create_dir_all(&out_dir)?;

    if let Some(sa) = skip_assets_arg {
        state.skip_asset_generation = sa;
    }
    if let Some(pad) = padding_arg {
        state.padding_sec = pad;
    }

    let mut lower_thirds_data: Vec<(SpeakerIntro, String)> = Vec::new();
    if !state.skip_asset_generation {
        println!(
            "{} Generating dynamic lower-third SVG/PNG assets...",
            "[*]".cyan().bold()
        );
        let template_path = if !series_config.default_template_svg.is_empty() {
            Some(PathBuf::from(&series_config.default_template_svg))
        } else {
            None
        };
        let asset_gen = AssetGenerator::new(template_path);

        let speakers = if !state.speakers.is_empty() {
            state.speakers.clone()
        } else if let Some(ref ep) = ep_config {
            if !ep.primary_speaker.is_empty() {
                vec![SpeakerIntro {
                    speaker_name: ep.primary_speaker.clone(),
                    speaker_title: ep.primary_speaker_title.clone(),
                    timestamp_sec: 10.0,
                    duration_sec: 6.0,
                }]
            } else {
                vec![]
            }
        } else {
            vec![]
        };

        for sp in &speakers {
            let sanitized: String = sp
                .speaker_name
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect::<String>()
                .to_lowercase();
            let png_out = out_dir
                .join("assets")
                .join(format!("ep{:02}_lt_{}.png", episode, sanitized));

            let s_name = ep_config
                .as_ref()
                .map(|c| c.series_name.as_str())
                .unwrap_or("Webinar Series");
            let ep_title = ep_config
                .as_ref()
                .map(|c| c.title.as_str())
                .unwrap_or(&state.title);

            asset_gen.render_lower_third(
                &sp.speaker_name,
                &sp.speaker_title,
                &png_out,
                s_name,
                ep_title,
            )?;
            println!("    [+] Created asset: {}", png_out.display());
            let abs_path = fs::canonicalize(&png_out).unwrap_or(png_out);
            lower_thirds_data.push((sp.clone(), abs_path.to_string_lossy().to_string()));
        }
    } else {
        println!(
            "{} Asset generation SKIPPED as requested.",
            "[!]".yellow().bold()
        );
    }

    let chosen_format = format_arg.to_lowercase();
    let formats: Vec<&str> = match chosen_format.as_str() {
        "kdenlive" => vec!["kdenlive"],
        "otio" => vec!["otio"],
        "fcpxml" => vec!["fcpxml"],
        "both" => vec!["kdenlive", "otio"],
        "all" => vec!["kdenlive", "fcpxml", "otio"],
        _ => vec!["kdenlive", "otio"],
    };

    let project_title = format!(
        "Episode {:02} - {}",
        episode,
        ep_config.as_ref().map(|c| c.title.as_str()).unwrap_or(&state.title)
    );
    let project_slug = format!("episode_{:02}", episode);

    let v_path = resolve_path(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path)
        .unwrap_or(v_path)
        .to_string_lossy()
        .to_string();

    println!(
        "\n{} Synthesizing and packaging project archive ({} bundle)...",
        "[*]".cyan().bold(),
        bundle_mode
    );

    let packager = ProjectPackager::new(fps);
    let lower_thirds_ref = if lower_thirds_data.is_empty() {
        None
    } else {
        Some(lower_thirds_data.as_slice())
    };

    let res = packager.create_bundle(
        &state,
        &out_dir,
        Some(&project_title),
        Some(&project_slug),
        Some(&resolved_media),
        lower_thirds_ref,
        &formats,
        punch_in,
        bundle_mode,
    )?;

    if let Some(dest_video) = res.dest_video {
        state.video_file = dest_video;
        let _ = store.save_state(&mut state);
    }

    let mb_size = res.zip_size_bytes as f64 / (1024.0 * 1024.0);
    println!(
        "{} Self-contained project package created: {} ({:.1} MB)",
        "[✓]".green().bold(),
        res.zip_path.display(),
        mb_size
    );
    println!("    Folder: {}", res.bundle_dir.display());
    for (fmt, path) in &res.generated_files {
        println!("      - {}: {}", fmt, path.display());
    }

    let metrics = store.calculate_metrics(&state);
    println!(
        "\n[SUMMARY] Original Duration: {}",
        seconds_to_timestamp(metrics.total_duration_sec, false)
    );
    println!(
        "          Trimmed Time:      -{}",
        seconds_to_timestamp(metrics.effective_cut_sec, false).red()
    );
    println!(
        "          Final Runtime:     {}",
        seconds_to_timestamp(metrics.final_duration_sec, false).green().bold()
    );
    println!(
        "          Approved Cuts:     {} / {}",
        metrics.approved_cuts, metrics.total_cuts
    );

    Ok(())
}

async fn cmd_render(
    episode: usize,
    output_dir_arg: Option<String>,
    quality: &str,
    padding_arg: Option<f64>,
    skip_assets_arg: Option<bool>,
) -> Result<()> {
    let store = StateStore::default();
    let state = store
        .load_state(episode)?
        .ok_or_else(|| anyhow!("Review state for Episode {} not found. Run analyze first.", episode))?;

    let config_mgr = ConfigManager::default();
    let ep_config = config_mgr.get_episode_config(episode)?;
    let series_config = config_mgr.load_series_config().unwrap_or_default();

    let out_dir = PathBuf::from(
        output_dir_arg
            .or_else(|| ep_config.as_ref().map(|c| c.output_dir.clone()))
            .unwrap_or_else(|| "output".to_string()),
    );
    fs::create_dir_all(&out_dir)?;

    let skip_assets = skip_assets_arg.unwrap_or(state.skip_asset_generation);
    let mut lower_thirds_data: Vec<(SpeakerIntro, String)> = Vec::new();

    if !skip_assets {
        println!(
            "{} Generating dynamic lower-third branding PNGs...",
            "[*]".cyan().bold()
        );
        let template_path = if !series_config.default_template_svg.is_empty() {
            Some(PathBuf::from(&series_config.default_template_svg))
        } else {
            None
        };
        let asset_gen = AssetGenerator::new(template_path);

        let speakers = if !state.speakers.is_empty() {
            state.speakers.clone()
        } else if let Some(ref ep) = ep_config {
            if !ep.primary_speaker.is_empty() {
                vec![SpeakerIntro {
                    speaker_name: ep.primary_speaker.clone(),
                    speaker_title: ep.primary_speaker_title.clone(),
                    timestamp_sec: 10.0,
                    duration_sec: 6.0,
                }]
            } else {
                vec![]
            }
        } else {
            vec![]
        };

        for sp in &speakers {
            let sanitized: String = sp
                .speaker_name
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '_' })
                .collect::<String>()
                .to_lowercase();
            let png_out = out_dir
                .join("assets")
                .join(format!("ep{:02}_lt_{}.png", episode, sanitized));

            let s_name = ep_config
                .as_ref()
                .map(|c| c.series_name.as_str())
                .unwrap_or("Webinar Series");
            let ep_title = ep_config
                .as_ref()
                .map(|c| c.title.as_str())
                .unwrap_or(&state.title);

            asset_gen.render_lower_third(
                &sp.speaker_name,
                &sp.speaker_title,
                &png_out,
                s_name,
                ep_title,
            )?;
            let abs_path = fs::canonicalize(&png_out).unwrap_or(png_out);
            lower_thirds_data.push((sp.clone(), abs_path.to_string_lossy().to_string()));
        }
    }

    let v_path = resolve_path(&state.video_file);
    let resolved_media = fs::canonicalize(&v_path).unwrap_or(v_path);

    let renderer = FFmpegRenderer::default();
    let out_mp4 = out_dir.join(format!("episode_{:02}_rough_cut.mp4", episode));
    let pad = padding_arg.unwrap_or(state.padding_sec);

    let lower_thirds_ref = if lower_thirds_data.is_empty() {
        None
    } else {
        Some(lower_thirds_data.as_slice())
    };

    println!(
        "{} Rendering rough cut MP4 via FFmpeg with 10ms micro-crossfades...",
        "[*]".cyan().bold()
    );
    let rendered = renderer
        .render_rough_cut(
            &resolved_media,
            state.total_duration_sec,
            &state.cuts,
            pad,
            lower_thirds_ref,
            Some(&out_mp4),
            quality,
            10.0,
        )
        .await?;

    println!(
        "{} Rough-cut MP4 rendered successfully: {}",
        "[✓]".green().bold(),
        rendered.display()
    );

    Ok(())
}

async fn cmd_batch_analyze(
    model: Option<String>,
    editorial_mode: &str,
    min_silence: f64,
    force: bool,
) -> Result<()> {
    let config_mgr = ConfigManager::default();
    let series = config_mgr.load_series_config().unwrap_or_default();
    println!(
        "{} Starting batch analysis across {} configured episodes...",
        "[*]".cyan().bold(),
        series.episodes.len()
    );

    for ep in &series.episodes {
        let vtt_p = resolve_path(&ep.vtt_file);
        if vtt_p.exists() {
            println!("\n==========================================");
            println!("  Analyzing Episode {}: {}", ep.episode_id, ep.title);
            println!("==========================================");
            let res = cmd_analyze(
                None,
                None,
                Some(ep.episode_id),
                None,
                None,
                None,
                None,
                ep.output_dir.clone(),
                ep.default_padding_sec,
                ep.skip_asset_generation,
                model.clone(),
                editorial_mode.to_string(),
                min_silence,
                true,
                force,
            )
            .await;
            if let Err(e) = res {
                println!(
                    "{} Episode {} analysis failed: {}",
                    "[!]".red().bold(),
                    ep.episode_id,
                    e
                );
            }
        } else {
            println!(
                "{} Skipping Episode {}: Transcript {:?} not found",
                "[-]".yellow(),
                ep.episode_id,
                ep.vtt_file
            );
        }
    }

    Ok(())
}

fn cmd_batch_build(
    format_arg: &str,
    output_dir_arg: Option<String>,
    padding_arg: Option<f64>,
    punch_in: bool,
    skip_assets_arg: Option<bool>,
    bundle: bool,
    bundle_mode: &str,
    fps: f64,
) -> Result<()> {
    let store = StateStore::default();
    let config_mgr = ConfigManager::default();
    let series = config_mgr.load_series_config().unwrap_or_default();
    println!(
        "{} Starting batch timeline generation...",
        "[*]".cyan().bold()
    );

    for ep in &series.episodes {
        if let Ok(Some(_)) = store.load_state(ep.episode_id) {
            println!("\n==========================================");
            println!("  Building Timeline for Episode {}", ep.episode_id);
            println!("==========================================");
            let res = cmd_build(
                ep.episode_id,
                format_arg,
                output_dir_arg.clone(),
                padding_arg,
                punch_in,
                skip_assets_arg,
                bundle,
                bundle_mode,
                fps,
            );
            if let Err(e) = res {
                println!(
                    "{} Episode {} build failed: {}",
                    "[!]".red().bold(),
                    ep.episode_id,
                    e
                );
            }
        } else {
            println!(
                "{} Skipping Episode {}: No review state found.",
                "[-]".yellow(),
                ep.episode_id
            );
        }
    }

    Ok(())
}

fn cmd_status(episode: usize) -> Result<()> {
    let store = StateStore::default();
    let state = store
        .load_state(episode)?
        .ok_or_else(|| anyhow!("No review state found for Episode {}.", episode))?;

    let metrics = store.calculate_metrics(&state);
    println!("=== Episode {} Review State ===", episode);
    println!("Video Source:      {}", state.video_file);
    println!(
        "Total Duration:    {}",
        seconds_to_timestamp(metrics.total_duration_sec, false)
    );
    println!(
        "Effective Cut:     {}",
        seconds_to_timestamp(metrics.effective_cut_sec, false).red()
    );
    println!(
        "Final Duration:    {}",
        seconds_to_timestamp(metrics.final_duration_sec, false).green().bold()
    );
    println!(
        "Padding Buffer:    {:.0} ms",
        metrics.padding_sec * 1000.0
    );
    println!("Skip Assets:       {}", metrics.skip_asset_generation);
    println!("Finalized:         {}", metrics.is_finalized);
    println!(
        "Cuts (Approved):   {} / {}",
        metrics.approved_cuts, metrics.total_cuts
    );

    Ok(())
}

fn cmd_sessions() -> Result<()> {
    let store = StateStore::default();
    let cache_dir = Path::new("cache/episodes");
    if !cache_dir.exists() {
        println!("No sessions found in cache/episodes/.");
        return Ok(());
    }

    let mut state_files: Vec<PathBuf> = fs::read_dir(cache_dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("ep_") && n.ends_with("_review_state.json"))
                .unwrap_or(false)
        })
        .collect();

    state_files.sort();

    if state_files.is_empty() {
        println!("No review states found in cache/episodes/.");
        return Ok(());
    }

    println!(
        "\n{:<6} | {:<30} | {:<10} | {:<10} | {}",
        "Ep #", "Title", "Duration", "Cuts", "Status"
    );
    println!("{}", "-".repeat(75));

    for sf in state_files {
        let stem = sf.file_stem().unwrap_or_default().to_string_lossy();
        let parts: Vec<&str> = stem.split('_').collect();
        if parts.len() >= 2 {
            if let Ok(ep_id) = parts[1].parse::<usize>() {
                if let Ok(Some(state)) = store.load_state(ep_id) {
                    let metrics = store.calculate_metrics(&state);
                    let mut title = state.title.clone();
                    if title.len() > 28 {
                        title = format!("{}...", &title[..25]);
                    }
                    let dur = seconds_to_timestamp(metrics.final_duration_sec, false);
                    let cuts = format!("{}/{}", metrics.approved_cuts, metrics.total_cuts);
                    let status = if state.is_finalized {
                        "Finalized".green()
                    } else {
                        "In Review".yellow()
                    };
                    println!(
                        "{:<6} | {:<30} | {:<10} | {:<10} | {}",
                        ep_id, title, dur, cuts, status
                    );
                }
            }
        }
    }
    println!();

    Ok(())
}
