"""
Headless CLI Interface for the Automated Webinar Video Pipeline.
Provides non-interactive and scriptable operations with zero GUI dependencies.
"""

import argparse
import sys
from pathlib import Path

from core.models import EpisodeReviewState, EpisodeConfig
from core.config_manager import ConfigManager
from core.vtt_parser import VTTParser, parse_timestamp_to_seconds, seconds_to_timestamp
from core.gemini_analyzer import GeminiAnalyzer
from core.state_store import StateStore
from core.timeline_builder import TimelineBuilder
from core.kdenlive_builder import KdenliveBuilder
from core.asset_generator import AssetGenerator
from core.ffmpeg_renderer import FFmpegRenderer
from core.fcpxml_builder import FCPXMLBuilder
from core.audio_analyzer import AudioAnalyzer
from core.project_packager import ProjectPackager


def cmd_analyze(args):
    """Parses VTT, invokes Gemini editorial analyzer, and initializes Review State."""
    config_mgr = ConfigManager()

    vtt_arg = getattr(args, "vtt", None)
    video_arg = getattr(args, "video", None)

    if vtt_arg or video_arg:
        if not vtt_arg or not video_arg:
            print("Error: Both --video and --vtt must be specified when analyzing custom media.", file=sys.stderr)
            sys.exit(1)

        vtt_path = Path(vtt_arg)
        if not vtt_path.exists() and (Path("input") / vtt_path.name).exists():
            vtt_path = Path("input") / vtt_path.name

        if not vtt_path.exists():
            print(f"Error: VTT transcript not found at: {vtt_arg}", file=sys.stderr)
            sys.exit(1)

        video_path = Path(video_arg)
        if not video_path.exists() and (Path("input") / video_path.name).exists():
            video_path = Path("input") / video_path.name

        if not video_path.exists():
            print(f"Error: Video file not found at: {video_arg}", file=sys.stderr)
            sys.exit(1)

        episode_id = args.episode if args.episode is not None else 1
        title = getattr(args, "title", None) or video_path.stem.replace("_", " ").title()
        series_name = getattr(args, "series", None) or "Webinar Series"
        primary_speaker = getattr(args, "speaker", None) or ""
        primary_speaker_title = getattr(args, "speaker_title", None) or ""
        padding_sec = getattr(args, "padding", None) or 0.25
        skip_assets = getattr(args, "skip_assets", False) or False

        ep_config = EpisodeConfig(
            episode_id=episode_id,
            title=title,
            series_name=series_name,
            primary_speaker=primary_speaker,
            primary_speaker_title=primary_speaker_title,
            video_file=str(video_path),
            vtt_file=str(vtt_path),
            output_dir=getattr(args, "output_dir", None) or "output",
            default_padding_sec=padding_sec,
            skip_asset_generation=skip_assets
        )
        config_mgr.upsert_episode_config(ep_config)
    else:
        if args.episode is None:
            print("Error: Either provide --video and --vtt, or specify --episode to use config/episodes.json", file=sys.stderr)
            sys.exit(1)

        ep_config = config_mgr.get_episode_config(args.episode)
        if not ep_config:
            print(f"Error: Episode {args.episode} not found in config/episodes.json", file=sys.stderr)
            sys.exit(1)

        vtt_path = Path(ep_config.vtt_file)
        if not vtt_path.exists() and (Path("input") / vtt_path.name).exists():
            vtt_path = Path("input") / vtt_path.name

        if not vtt_path.exists():
            print(f"Error: VTT transcript not found at: {vtt_path}", file=sys.stderr)
            sys.exit(1)

        video_path = Path(ep_config.video_file)
        if not video_path.exists() and (Path("input") / video_path.name).exists():
            video_path = Path("input") / video_path.name

        episode_id = args.episode
        title = ep_config.title
        series_name = ep_config.series_name
        padding_sec = ep_config.default_padding_sec
        skip_assets = ep_config.skip_asset_generation

    print(f"[*] Ingesting VTT transcript: {vtt_path}")
    parser = VTTParser(str(vtt_path))
    cues = parser.parse()

    if not cues:
        print("Error: No cues parsed from WebVTT file.", file=sys.stderr)
        sys.exit(1)

    total_duration = cues[-1].end_sec
    print(f"[*] Parsed {len(cues)} cues. Estimated duration: {seconds_to_timestamp(total_duration)}")

    # 1. Detect mechanical cuts (silence pauses and stutters)
    mechanical_cuts = parser.detect_mechanical_cuts(cues, min_silence_sec=args.min_silence)
    
    # 2. Verbal filler-word isolation
    audio_analyzer = AudioAnalyzer()
    filler_cuts = audio_analyzer.detect_filler_words(cues)
    if filler_cuts:
        print(f"[*] Detected {len(filler_cuts)} conversational filler tics (um, uh, you know)")
        mechanical_cuts.extend(filler_cuts)

    # 3. Waveform-level acoustic silence detection
    if video_path.exists() and getattr(args, "acoustic", True):
        try:
            print(f"[*] Scanning audio waveform with FFmpeg silencedetect...")
            acoustic_silences = audio_analyzer.detect_acoustic_silences(str(video_path), min_silence_sec=args.min_silence)
            print(f"[*] Reconciling {len(acoustic_silences)} acoustic silences with transcript cues...")
            mechanical_cuts = audio_analyzer.reconcile_cuts(mechanical_cuts, acoustic_silences)
        except Exception as err:
            print(f"[!] Warning: Acoustic silence detection skipped ({err})")

    print(f"[*] Total detected candidate cuts: {len(mechanical_cuts)}")

    editorial_text = parser.generate_editorial_transcript_text(cues, annotate_pauses=True)

    print(f"[*] Querying Gemini Semantic Editorial Analyzer for Episode {episode_id} (Mode: {args.editorial_mode})...")
    analyzer = GeminiAnalyzer(model_name=args.model)
    analysis = analyzer.analyze_transcript(
        episode_id=episode_id,
        formatted_transcript=editorial_text,
        series_title=series_name,
        episode_title=title,
        editorial_mode=args.editorial_mode,
        mechanical_cuts=mechanical_cuts,
        force_refresh=args.force
    )

    print(f"[+] Identified {len(analysis.cuts)} proposed cuts:")
    tech_count = sum(1 for c in analysis.cuts if c.category.value == "TECHNICAL")
    sem_count = sum(1 for c in analysis.cuts if c.category.value == "SEMANTIC")
    print(f"    • Technical cuts: {tech_count}")
    print(f"    • Semantic cuts:  {sem_count}")
    print(f"[+] Generated {len(analysis.chapters)} YouTube chapters.")

    # Initialize review state
    store = StateStore()
    state = EpisodeReviewState(
        episode_id=episode_id,
        title=title,
        series_name=series_name,
        video_file=str(video_path),
        vtt_file=str(vtt_path),
        total_duration_sec=total_duration,
        padding_sec=padding_sec,
        skip_asset_generation=skip_assets,
        cuts=analysis.cuts,
        chapters=analysis.chapters,
        speakers=analysis.speakers,
        summary=analysis.summary,
        is_finalized=False
    )

    state_path = store.save_state(state)
    print(f"[✓] Review state saved to: {state_path}")
    print(f"\nNext steps:")
    print(f"  • Preview & tweak cuts interactively in GUI:  python run_gui.py --episode {episode_id}")
    print(f"  • Or export timelines directly via CLI:       python cli.py build --episode {episode_id}")
    print(f"  • Or create a self-contained zip for team:   python cli.py build --episode {episode_id} --bundle")


def cmd_build(args):
    """Builds OpenTimelineIO timeline and assets directly from review state."""
    store = StateStore()
    state = store.load_state(args.episode)
    if not state:
        print(f"Error: Review state for Episode {args.episode} not found. Run `cli.py analyze --episode {args.episode}` first.", file=sys.stderr)
        sys.exit(1)

    config_mgr = ConfigManager()
    ep_config = config_mgr.get_episode_config(args.episode)
    series_config = config_mgr.load_series_config()

    output_dir = Path(args.output_dir or (ep_config.output_dir if ep_config else "output"))
    output_dir.mkdir(parents=True, exist_ok=True)

    # Check override flags
    if args.skip_assets is not None:
        state.skip_asset_generation = args.skip_assets
    if args.padding is not None:
        state.padding_sec = args.padding

    lower_thirds_data = []
    if not state.skip_asset_generation:
        print("[*] Generating dynamic lower-third SVG/PNG assets...")
        asset_gen = AssetGenerator(template_path=series_config.default_template_svg)
        speakers = state.speakers or []

        if not speakers and ep_config and ep_config.primary_speaker:
            from core.models import SpeakerIntro
            speakers = [
                SpeakerIntro(
                    speaker_name=ep_config.primary_speaker,
                    speaker_title=ep_config.primary_speaker_title,
                    timestamp_sec=10.0,
                    duration_sec=6.0
                )
            ]

        for sp in speakers:
            sanitized = "".join(c if c.isalnum() else "_" for c in sp.speaker_name).lower()
            png_out = output_dir / "assets" / f"ep{args.episode:02d}_lt_{sanitized}.png"
            asset_gen.render_lower_third(
                speaker_name=sp.speaker_name,
                speaker_title=sp.speaker_title,
                output_png_path=str(png_out),
                series_name=ep_config.series_name if ep_config else "Webinar Series",
                episode_title=ep_config.title if ep_config else f"Episode {args.episode}"
            )
            print(f"    [+] Created asset: {png_out}")
            lower_thirds_data.append((sp, str(png_out.resolve())))
    else:
        print("[!] Asset generation SKIPPED as requested.")

    chosen_format = getattr(args, "format", "all").lower().strip()
    project_title = f"Episode {args.episode:02d} - {ep_config.title if ep_config else 'Webinar'}"
    resolved_media = str(Path(state.video_file).resolve())

    bundle_mode = getattr(args, "bundle_mode", "full")
    print(f"\n[*] Synthesizing and packaging self-contained project archive ({bundle_mode} bundle)...")
    packager = ProjectPackager(fps=args.fps)
    formats = [chosen_format] if chosen_format not in ["both", "all"] else (["kdenlive", "otio"] if chosen_format == "both" else ["kdenlive", "fcpxml", "otio"])
    res = packager.create_bundle(
        state=state,
        output_dir=output_dir,
        project_title=project_title,
        project_slug=f"episode_{args.episode:02d}",
        video_source_path=resolved_media,
        lower_thirds=lower_thirds_data if not state.skip_asset_generation else None,
        formats=formats,
        punch_in=not args.no_punch_in,
        bundle_mode=bundle_mode
    )

    if res.get("dest_video"):
        state.video_file = res["dest_video"]
        store.save_state(state)

    mb_size = res["zip_size_bytes"] / (1024 * 1024)
    print(f"[✓] Self-contained project package created: {res['zip_path']} ({mb_size:.1f} MB)")
    print(f"    Folder: {res['bundle_dir']}")
    for fmt, pth in res["generated_files"].items():
        print(f"      - {fmt}: {pth}")
    print(f"    Share this single .zip with teammates: all media and assets use relative paths!")

    metrics = store.calculate_metrics(state)
    print(f"\n[SUMMARY] Original Duration: {seconds_to_timestamp(metrics['total_duration_sec'])}")
    print(f"          Trimmed Time:      -{seconds_to_timestamp(metrics['effective_cut_sec'])}")
    print(f"          Final Runtime:     {seconds_to_timestamp(metrics['final_duration_sec'])}")
    print(f"          Approved Cuts:     {metrics['approved_cuts']} / {metrics['total_cuts']}")


def cmd_render(args):
    """Directly renders rough cut MP4 via FFmpeg with 10ms audio pop-prevention crossfades."""
    store = StateStore()
    state = store.load_state(args.episode)
    if not state:
        print(f"Error: Review state for Episode {args.episode} not found. Run `cli.py analyze --episode {args.episode}` first.", file=sys.stderr)
        sys.exit(1)

    config_mgr = ConfigManager()
    ep_config = config_mgr.get_episode_config(args.episode)
    series_config = config_mgr.load_series_config()

    output_dir = Path(args.output_dir or (ep_config.output_dir if ep_config else "output"))
    output_dir.mkdir(parents=True, exist_ok=True)

    lower_thirds_data = []
    if not state.skip_asset_generation and not args.skip_assets:
        print("[*] Generating dynamic lower-third branding PNGs...")
        asset_gen = AssetGenerator(template_path=series_config.default_template_svg)
        speakers = state.speakers or []
        if not speakers and ep_config and ep_config.primary_speaker:
            from core.models import SpeakerIntro
            speakers = [
                SpeakerIntro(
                    speaker_name=ep_config.primary_speaker,
                    speaker_title=ep_config.primary_speaker_title,
                    timestamp_sec=10.0,
                    duration_sec=6.0
                )
            ]
        for sp in speakers:
            sanitized = "".join(c if c.isalnum() else "_" for c in sp.speaker_name).lower()
            png_out = output_dir / "assets" / f"ep{args.episode:02d}_lt_{sanitized}.png"
            asset_gen.render_lower_third(
                speaker_name=sp.speaker_name,
                speaker_title=sp.speaker_title,
                output_png_path=str(png_out),
                series_name=ep_config.series_name if ep_config else "Webinar Series",
                episode_title=ep_config.title if ep_config else f"Episode {args.episode}"
            )
            lower_thirds_data.append((sp, str(png_out.resolve())))

    resolved_media = str(Path(state.video_file).resolve())
    if not Path(resolved_media).exists() and (Path("input") / Path(state.video_file).name).exists():
        resolved_media = str((Path("input") / Path(state.video_file).name).resolve())

    renderer = FFmpegRenderer()
    out_mp4 = output_dir / f"episode_{args.episode:02d}_rough_cut.mp4"
    rendered = renderer.render_rough_cut(
        media_path=resolved_media,
        total_duration_sec=state.total_duration_sec,
        cuts=state.cuts,
        padding_sec=state.padding_sec if args.padding is None else args.padding,
        lower_thirds=lower_thirds_data if not state.skip_asset_generation else None,
        output_path=str(out_mp4),
        quality=args.quality
    )
    print(f"[✓] Rough-cut MP4 rendered successfully with 10ms audio pop protection: {rendered}")


def cmd_batch_analyze(args):
    """Batches analysis across all available episodes in input/ folder."""
    config_mgr = ConfigManager()
    series = config_mgr.load_series_config()
    print(f"[*] Starting batch analysis across {len(series.episodes)} configured episodes...")
    for ep in series.episodes:
        vtt_p = Path(ep.vtt_file)
        if not vtt_p.exists() and (Path("input") / vtt_p.name).exists():
            vtt_p = Path("input") / vtt_p.name
        if vtt_p.exists():
            print(f"\n==========================================")
            print(f"  Analyzing Episode {ep.episode_id}: {ep.title}")
            print(f"==========================================")
            args.episode = ep.episode_id
            try:
                cmd_analyze(args)
            except Exception as err:
                print(f"[!] Episode {ep.episode_id} analysis failed: {err}")
        else:
            print(f"[-] Skipping Episode {ep.episode_id}: Transcript {ep.vtt_file} not found in input/")


def cmd_batch_build(args):
    """Batches build across all episodes with existing review states."""
    store = StateStore()
    config_mgr = ConfigManager()
    series = config_mgr.load_series_config()
    print(f"[*] Starting batch timeline generation...")
    for ep in series.episodes:
        state = store.load_state(ep.episode_id)
        if state:
            print(f"\n==========================================")
            print(f"  Building Timeline for Episode {ep.episode_id}")
            print(f"==========================================")
            args.episode = ep.episode_id
            try:
                cmd_build(args)
            except Exception as err:
                print(f"[!] Episode {ep.episode_id} build failed: {err}")
        else:
            print(f"[-] Skipping Episode {ep.episode_id}: No review state found.")


def cmd_status(args):
    """Displays current review and metrics status for an episode."""
    store = StateStore()
    state = store.load_state(args.episode)
    if not state:
        print(f"No review state found for Episode {args.episode}.", file=sys.stderr)
        sys.exit(1)

    metrics = store.calculate_metrics(state)
    print(f"=== Episode {args.episode} Review State ===")
    print(f"Video Source:      {state.video_file}")
    print(f"Total Duration:    {seconds_to_timestamp(metrics['total_duration_sec'])}")
    print(f"Effective Cut:     {seconds_to_timestamp(metrics['effective_cut_sec'])}")
    print(f"Final Duration:    {seconds_to_timestamp(metrics['final_duration_sec'])}")
    print(f"Padding Buffer:    {metrics['padding_sec'] * 1000:.0f} ms")
    print(f"Skip Assets:       {metrics['skip_asset_generation']}")
    print(f"Finalized:         {metrics['is_finalized']}")
    print(f"Cuts (Approved):   {metrics['approved_cuts']} / {metrics['total_cuts']}")


def cmd_list_sessions(args):
    """Lists all stored review states and their metrics."""
    store = StateStore()
    cache_dir = Path("cache/episodes")
    if not cache_dir.exists():
        print("No sessions found in cache/episodes/.", file=sys.stderr)
        return

    state_files = sorted(cache_dir.glob("ep_*_review_state.json"))
    if not state_files:
        print("No review states found in cache/episodes/.", file=sys.stderr)
        return

    print(f"\n{'Ep #':<6} | {'Title':<30} | {'Duration':<10} | {'Cuts':<10} | {'Status'}")
    print("-" * 75)
    for sf in state_files:
        try:
            name_parts = sf.stem.split("_")
            ep_id = int(name_parts[1])
            state = store.load_state(ep_id)
            if state:
                metrics = store.calculate_metrics(state)
                title = (state.title or f"Episode {ep_id}")[:28]
                dur = seconds_to_timestamp(metrics["final_duration_sec"])
                cuts = f"{metrics['approved_cuts']}/{metrics['total_cuts']}"
                status = "Finalized" if state.is_finalized else "In Review"
                print(f"{ep_id:<6} | {title:<30} | {dur:<10} | {cuts:<10} | {status}")
        except Exception:
            continue
    print()


def main():
    parser = argparse.ArgumentParser(description="Headless CLI for Automated Webinar Video Pipeline")
    subparsers = parser.add_subparsers(dest="command", required=True)

    # analyze
    p_analyze = subparsers.add_parser("analyze", help="Parse VTT, analyze with Gemini, and create review state")
    p_analyze.add_argument("--video", type=str, default=None, help="Path to raw video MP4 file")
    p_analyze.add_argument("--vtt", type=str, default=None, help="Path to WebVTT transcript file")
    p_analyze.add_argument("--episode", type=int, default=None, help="Episode number (optional, defaults to 1)")
    p_analyze.add_argument("--title", type=str, default=None, help="Episode/project title (defaults to filename)")
    p_analyze.add_argument("--series", type=str, default=None, help="Webinar series name")
    p_analyze.add_argument("--speaker", type=str, default=None, help="Primary presenter full name")
    p_analyze.add_argument("--speaker-title", type=str, default=None, help="Presenter role / title")
    p_analyze.add_argument("--output-dir", type=str, default="output", help="Output destination folder")
    p_analyze.add_argument("--padding", type=float, default=0.25, help="Speech boundary padding buffer in seconds")
    p_analyze.add_argument("--skip-assets", action="store_true", help="Skip lower-third graphic asset generation")
    p_analyze.add_argument("--model", type=str, default=None, help="Gemini model name")
    p_analyze.add_argument("--editorial-mode", type=str, choices=["standard", "descript_aggressive"], default="standard", help="Editorial pruning style")
    p_analyze.add_argument("--min-silence", type=float, default=1.5, help="Minimum silence gap in seconds (default: 1.5s)")
    p_analyze.add_argument("--no-acoustic", dest="acoustic", action="store_false", default=True, help="Disable FFmpeg silencedetect acoustic analysis")
    p_analyze.add_argument("--force", action="store_true", help="Bypass cache and force Gemini API call")
    p_analyze.set_defaults(func=cmd_analyze)

    # build
    p_build = subparsers.add_parser("build", help="Build Kdenlive project / OTIO timeline and branding assets from review state")
    p_build.add_argument("--episode", type=int, required=True, help="Episode number")
    p_build.add_argument("--format", type=str, choices=["kdenlive", "otio", "fcpxml", "both", "all"], default="both", help="Timeline output format (default: both)")
    p_build.add_argument("--output-dir", type=str, default=None, help="Output destination folder")
    p_build.add_argument("--padding", type=float, default=None, help="Override speech padding buffer in seconds")
    p_build.add_argument("--no-punch-in", action="store_true", help="Disable Descript-style alternating 110% zoom punch-in markers")
    p_build.add_argument("--skip-assets", action=argparse.BooleanOptionalAction, default=None, help="Include or skip lower thirds")
    p_build.add_argument("--bundle", "--package", dest="bundle", action="store_true", help="Create self-contained portable .zip project bundle with relative paths")
    p_build.add_argument("--bundle-mode", choices=["full", "lightweight"], default="full", help="Bundle mode: full (includes video file) or lightweight (timelines and assets only)")
    p_build.add_argument("--fps", type=float, default=30.0, help="Timeline frame rate")
    p_build.set_defaults(func=cmd_build)

    # render
    p_render = subparsers.add_parser("render", help="Directly render rough cut MP4 via FFmpeg with 10ms audio crossfades")
    p_render.add_argument("--episode", type=int, required=True, help="Episode number")
    p_render.add_argument("--output-dir", type=str, default=None, help="Output destination folder")
    p_render.add_argument("--quality", type=str, choices=["draft", "high"], default="draft", help="Encoding quality (draft=ultrafast, high=crf 19)")
    p_render.add_argument("--padding", type=float, default=None, help="Override speech padding buffer in seconds")
    p_render.add_argument("--skip-assets", action=argparse.BooleanOptionalAction, default=None, help="Include or skip lower thirds")
    p_render.set_defaults(func=cmd_render)

    # batch-analyze
    p_ba = subparsers.add_parser("batch-analyze", help="Analyze all configured episodes whose transcripts exist in input/")
    p_ba.add_argument("--model", type=str, default=None)
    p_ba.add_argument("--editorial-mode", type=str, choices=["standard", "descript_aggressive"], default="standard")
    p_ba.add_argument("--min-silence", type=float, default=1.5)
    p_ba.add_argument("--force", action="store_true")
    p_ba.set_defaults(func=cmd_batch_analyze)

    # batch-build
    p_bb = subparsers.add_parser("batch-build", help="Build timelines for all episodes with saved review states")
    p_bb.add_argument("--format", type=str, choices=["kdenlive", "otio", "fcpxml", "both", "all"], default="all")
    p_bb.add_argument("--output-dir", type=str, default=None)
    p_bb.add_argument("--padding", type=float, default=None)
    p_bb.add_argument("--no-punch-in", action="store_true")
    p_bb.add_argument("--skip-assets", action=argparse.BooleanOptionalAction, default=None)
    p_bb.add_argument("--bundle", "--package", dest="bundle", action="store_true", help="Package into self-contained .zip bundles")
    p_bb.add_argument("--bundle-mode", choices=["full", "lightweight"], default="full")
    p_bb.add_argument("--fps", type=float, default=30.0)
    p_bb.set_defaults(func=cmd_batch_build)

    # status
    p_status = subparsers.add_parser("status", help="Display metrics status for an episode")
    p_status.add_argument("--episode", type=int, required=True, help="Episode number")
    p_status.set_defaults(func=cmd_status)

    # sessions
    p_sessions = subparsers.add_parser("sessions", help="List all reviewed episodes/sessions in cache")
    p_sessions.set_defaults(func=cmd_list_sessions)

    args = parser.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
