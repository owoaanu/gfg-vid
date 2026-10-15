"""
Pydantic data models and contracts for the video processing pipeline.
"""

from enum import Enum
from typing import List, Optional
from pydantic import BaseModel, Field


class CutCategory(str, Enum):
    TECHNICAL = "TECHNICAL"  # Dead air, audio glitch, screen fumble, restart
    SEMANTIC = "SEMANTIC"    # Fluff, tangent, repetitive explanation, intro chatter
    CUSTOM = "CUSTOM"        # User-defined interactive timeline cut


class CutSegment(BaseModel):
    id: int = Field(description="Unique numeric identifier for the cut")
    start_sec: float = Field(description="Start time of the cut in seconds")
    end_sec: float = Field(description="End time of the cut in seconds")
    duration_sec: float = Field(description="Duration of the cut in seconds")
    category: CutCategory = Field(description="Classification of the cut")
    reason: str = Field(description="Concise rationale for why this cut was suggested")
    transcript_snippet: str = Field(default="", description="Relevant context text from the transcript")
    approved: bool = Field(
        default=True,
        description="Whether this cut should be applied (True = CUT out of video, False = KEEP in video)"
    )


class YouTubeChapter(BaseModel):
    time_str: str = Field(description="Timestamp in HH:MM:SS format")
    seconds: float = Field(description="Timestamp in seconds from video start")
    title: str = Field(description="Engaging, clear chapter title")


class SpeakerIntro(BaseModel):
    speaker_name: str = Field(description="Full name of speaker")
    speaker_title: str = Field(default="", description="Role or organization title")
    timestamp_sec: float = Field(description="Timestamp in seconds when the speaker is introduced or starts")
    duration_sec: float = Field(default=6.0, description="On-screen duration for the lower third overlay")


class EditorialAnalysis(BaseModel):
    cuts: List[CutSegment] = Field(default_factory=list, description="List of proposed editorial cuts")
    chapters: List[YouTubeChapter] = Field(default_factory=list, description="YouTube chapters")
    summary: str = Field(default="", description="Summary of the episode content")
    speakers: List[SpeakerIntro] = Field(default_factory=list, description="Detected speaker introductions")


class EpisodeConfig(BaseModel):
    episode_id: int = Field(description="Episode number")
    title: str = Field(description="Title of the episode")
    series_name: str = Field(default="Webinar Series", description="Name of the webinar series")
    primary_speaker: str = Field(default="", description="Name of primary presenter")
    primary_speaker_title: str = Field(default="", description="Title of primary presenter")
    video_file: str = Field(description="Filename or path to the master MP4 file")
    vtt_file: str = Field(description="Filename or path to the WebVTT transcript file")
    output_dir: str = Field(default="output", description="Output destination directory")
    default_padding_sec: float = Field(default=0.25, description="Default lead/trail padding in seconds")
    skip_asset_generation: bool = Field(default=False, description="Whether to skip lower-third asset rendering")


class SeriesConfig(BaseModel):
    series_name: str = Field(default="Webinar Series")
    default_template_svg: str = Field(default="templates/lower_third_template.svg")
    episodes: List[EpisodeConfig] = Field(default_factory=list)


class EpisodeReviewState(BaseModel):
    """
    Portable, serialized state representing an episode's analysis and human review decisions.
    Can be loaded, modified, and saved across CLI and GUI wrappers.
    """
    episode_id: int
    title: Optional[str] = ""
    series_name: Optional[str] = "Webinar Series"
    video_file: str
    vtt_file: str
    total_duration_sec: float
    padding_sec: float = 0.25
    skip_asset_generation: bool = False
    cuts: List[CutSegment] = Field(default_factory=list)
    chapters: List[YouTubeChapter] = Field(default_factory=list)
    speakers: List[SpeakerIntro] = Field(default_factory=list)
    summary: str = ""
    is_finalized: bool = False
    updated_at: str = ""
