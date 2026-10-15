"""
Gemini Multimodal & Semantic Editorial Analyzer.
Integrates google-genai SDK with structured output enforcement and deterministic caching.
"""

import os
import json
import hashlib
from pathlib import Path
from typing import Optional, List
from dotenv import load_dotenv
from pydantic import BaseModel, Field

from core.models import EditorialAnalysis, CutSegment, YouTubeChapter, SpeakerIntro, CutCategory
from core.vtt_parser import parse_timestamp_to_seconds, seconds_to_timestamp

load_dotenv()


class GeminiCutItem(BaseModel):
    start: str = Field(description="Start timecode formatted as HH:MM:SS.mmm or HH:MM:SS")
    end: str = Field(description="End timecode formatted as HH:MM:SS.mmm or HH:MM:SS")
    category: str = Field(description="Must be TECHNICAL or SEMANTIC")
    reason: str = Field(description="Clear, concise rationale for why this should be cut")
    context_snippet: str = Field(default="", description="Quote or context of the dialogue being trimmed")


class GeminiChapterItem(BaseModel):
    timecode: str = Field(description="Timecode formatted as HH:MM:SS")
    title: str = Field(description="Descriptive, engaging YouTube chapter title")


class GeminiSpeakerItem(BaseModel):
    name: str = Field(description="Name of the speaker")
    title: str = Field(default="", description="Role, title, or company of the speaker if mentioned")
    intro_timecode: str = Field(description="Timestamp formatted as HH:MM:SS when introduced or speaking starts")


class GeminiEditorialResponse(BaseModel):
    summary: str = Field(description="Executive summary of the episode content")
    cuts: List[GeminiCutItem] = Field(description="List of proposed editorial cuts")
    chapters: List[GeminiChapterItem] = Field(description="YouTube chapters starting at 00:00:00")
    speakers: List[GeminiSpeakerItem] = Field(default_factory=list, description="Detected speaker introductions")


class GeminiAnalyzer:
    def __init__(
        self,
        api_key: Optional[str] = None,
        model_name: Optional[str] = None,
        cache_dir: str = "cache/episodes"
    ):
        self.api_key = api_key or os.getenv("GEMINI_API_KEY")
        self.model_name = model_name or os.getenv("GEMINI_MODEL") or "gemini-2.5-flash"
        self.cache_dir = Path(cache_dir)
        self.cache_dir.mkdir(parents=True, exist_ok=True)

    def get_cache_path(self, episode_id: int) -> Path:
        return self.cache_dir / f"ep_{episode_id:02d}_analysis.json"

    def analyze_transcript(
        self,
        episode_id: int,
        formatted_transcript: str,
        series_title: str = "Webinar Series",
        episode_title: str = "",
        editorial_mode: str = "standard",
        mechanical_cuts: Optional[List[dict]] = None,
        force_refresh: bool = False
    ) -> EditorialAnalysis:
        """
        Analyzes the transcript using Gemini with structured output validation.
        Supports 'standard' and 'descript_aggressive' (tight pruning of hesitations, stutters, and fluff).
        Merges mechanical silence/stutter cuts with semantic intelligence.
        """
        cache_path = self.get_cache_path(episode_id)
        current_hash = hashlib.sha256(f"{formatted_transcript}_{editorial_mode}".encode("utf-8")).hexdigest()

        if cache_path.exists() and not force_refresh:
            try:
                with open(cache_path, "r", encoding="utf-8") as f:
                    cached_data = json.load(f)
                cached_hash = cached_data.get("transcript_hash")
                if cached_hash == current_hash:
                    print(f"[*] Found cached analysis matching this transcript hash (pass --force to re-query).")
                    return EditorialAnalysis.model_validate(cached_data["analysis"])
                else:
                    print(f"[*] Transcript or editorial mode changed! Invalidating cache and querying Gemini...")
            except Exception as err:
                print(f"[!] Cache read failed ({err}), calling Gemini API...")

        if not self.api_key:
            raise ValueError(
                "GEMINI_API_KEY is not set. Please set GEMINI_API_KEY in your environment or in a .env file."
            )

        print(f"[*] Calling Gemini API (Model: {self.model_name}, Mode: {editorial_mode})... Please wait a moment.")

        from google import genai
        from google.genai import types

        client = genai.Client(api_key=self.api_key)

        aggressive_instructions = ""
        if editorial_mode == "descript_aggressive":
            aggressive_instructions = """
   - AGGRESSIVE DESCRIPT-STYLE PRUNING:
     * Be exceptionally thorough and tight. Identify all filler hesitations, 'um', 'uh', 'you know', 'now let me see'.
     * Trim rhetorical restarts where the speaker restarts a sentence or stumbles over words.
     * Trim dead air, slide navigation delays, and conversational pauses where the speaker searches for words.
     * Cut administrative invites (e.g. asking people to snap slides, checking chat, waiting for lobby attendees).
     * Aim to make the presentation punchy, broadcast-ready, and fast-paced like an edited YouTube masterclass.
            """

        prompt = f"""
You are a principal video editor and broadcast producer preparing an enterprise-grade YouTube episode.
Series: "{series_title}"
Episode: "{episode_title}"
Editing Style: {editorial_mode.upper()}

Analyze the following timestamped Google Meet transcript with high editorial precision.

Your objectives:
1. Identify all segments that should be CUT out of the final video:
   - TECHNICAL cuts:
     * Dead air and prolonged silence gaps (> 1.5 seconds).
     * Audio glitches, speaker being muted, stutters, throat-clearing, or false starts.
     * Screen sharing fumbles (e.g. "Can you see my screen?", "Wait, wrong window").
   - SEMANTIC cuts:
     * Tangents completely off-topic from the core webinar subject.
     * Repetitive circular explanations, verbal padding, or filler phrases.
     * Administrative pre-webinar small talk.
{aggressive_instructions}

2. Generate YouTube Chapters:
   - Provide clean, engaging chapter markers covering key conceptual shifts.
   - The first chapter MUST start at 00:00:00.

3. Detect Speaker Introductions:
   - Identify when the primary presenter and any co-hosts/guests introduce themselves or begin speaking.
   - Note the timestamp for scheduling their lower-third graphic.

4. Provide an executive summary of the episode content.

Transcript:
{formatted_transcript}
"""

        response = client.models.generate_content(
            model=self.model_name,
            contents=prompt,
            config=types.GenerateContentConfig(
                response_mime_type="application/json",
                response_schema=GeminiEditorialResponse,
                temperature=0.2,
                automatic_function_calling=types.AutomaticFunctionCallingConfig(disable=True),
            ),
        )

        raw_parsed = GeminiEditorialResponse.model_validate_json(response.text)

        # Convert to standard internal models
        cuts: List[CutSegment] = []
        for idx, c in enumerate(raw_parsed.cuts, start=1):
            try:
                start_sec = parse_timestamp_to_seconds(c.start)
                end_sec = parse_timestamp_to_seconds(c.end)
                duration_sec = round(max(0.0, end_sec - start_sec), 3)

                category = (
                    CutCategory.TECHNICAL
                    if c.category.upper() == "TECHNICAL"
                    else CutCategory.SEMANTIC
                )

                cuts.append(
                    CutSegment(
                        id=idx,
                        start_sec=start_sec,
                        end_sec=end_sec,
                        duration_sec=duration_sec,
                        category=category,
                        reason=c.reason,
                        transcript_snippet=c.context_snippet,
                        approved=True
                    )
                )
            except Exception:
                continue

        # Merge mechanical cuts (silence gaps & stutters) if not already enclosed
        if mechanical_cuts:
            for mech in mechanical_cuts:
                m_start = mech["start_sec"]
                m_end = mech["end_sec"]
                is_covered = any(
                    (c.start_sec <= m_start and c.end_sec >= m_end) or
                    (abs(c.start_sec - m_start) < 1.0 and abs(c.end_sec - m_end) < 1.0)
                    for c in cuts
                )
                if not is_covered:
                    cuts.append(
                        CutSegment(
                            id=len(cuts) + 1,
                            start_sec=m_start,
                            end_sec=m_end,
                            duration_sec=mech["duration_sec"],
                            category=CutCategory.TECHNICAL,
                            reason=mech["reason"],
                            transcript_snippet=mech.get("transcript_snippet", ""),
                            approved=True
                        )
                    )

        # Sort cuts chronologically and re-index
        cuts.sort(key=lambda x: x.start_sec)
        for i, c in enumerate(cuts, start=1):
            c.id = i

        chapters: List[YouTubeChapter] = []
        for ch in raw_parsed.chapters:
            try:
                ch_sec = parse_timestamp_to_seconds(ch.timecode)
                time_str = seconds_to_timestamp(ch_sec, include_ms=False)
                chapters.append(
                    YouTubeChapter(
                        time_str=time_str,
                        seconds=ch_sec,
                        title=ch.title
                    )
                )
            except Exception:
                continue

        speakers: List[SpeakerIntro] = []
        for sp in raw_parsed.speakers:
            try:
                sp_sec = parse_timestamp_to_seconds(sp.intro_timecode)
                speakers.append(
                    SpeakerIntro(
                        speaker_name=sp.name,
                        speaker_title=sp.title,
                        timestamp_sec=sp_sec,
                        duration_sec=6.0
                    )
                )
            except Exception:
                continue

        analysis = EditorialAnalysis(
            cuts=cuts,
            chapters=chapters,
            summary=raw_parsed.summary,
            speakers=speakers
        )

        # Save to cache with content hash
        cache_payload = {
            "transcript_hash": current_hash,
            "analysis": analysis.model_dump()
        }
        with open(cache_path, "w", encoding="utf-8") as f:
            json.dump(cache_payload, f, indent=2)

        return analysis
