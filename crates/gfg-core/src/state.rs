use anyhow::{anyhow, Result};
use chrono::Utc;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::models::{CutCategory, CutSegment, EpisodeReviewState, ReviewMetrics};

#[derive(Debug, Clone)]
pub struct StateStore {
    pub base_dir: PathBuf,
}

impl Default for StateStore {
    fn default() -> Self {
        Self {
            base_dir: crate::paths::episodes_cache_dir(),
        }
    }
}

impl StateStore {
    pub fn new<P: AsRef<Path>>(base_dir: P) -> Self {
        Self {
            base_dir: base_dir.as_ref().to_path_buf(),
        }
    }

    pub fn get_state_path(&self, episode_id: usize) -> PathBuf {
        self.base_dir.join(format!("ep_{:02}_review_state.json", episode_id))
    }

    pub fn save_state(&self, state: &mut EpisodeReviewState) -> Result<PathBuf> {
        let target_path = self.get_state_path(state.episode_id);
        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)?;
        }

        state.updated_at = Utc::now().to_rfc3339();
        let json_data = serde_json::to_string_pretty(&state)?;

        // Atomic write: write to temp file in same directory then rename
        let temp_path = target_path.with_extension("tmp");
        {
            let mut file = File::create(&temp_path)?;
            file.write_all(json_data.as_bytes())?;
            file.flush()?;
        }
        fs::rename(&temp_path, &target_path)?;

        Ok(target_path)
    }

    pub fn load_state(&self, episode_id: usize) -> Result<Option<EpisodeReviewState>> {
        let path = self.get_state_path(episode_id);
        if !path.exists() {
            return Ok(None);
        }

        let content = fs::read_to_string(path)?;
        let state: EpisodeReviewState = serde_json::from_str(&content)?;
        Ok(Some(state))
    }

    pub fn toggle_cut_approval(
        &self,
        state: &mut EpisodeReviewState,
        cut_id: usize,
        approved: Option<bool>,
    ) -> Result<bool> {
        for cut in &mut state.cuts {
            if cut.id == cut_id {
                cut.approved = approved.unwrap_or(!cut.approved);
                let new_status = cut.approved;
                self.save_state(state)?;
                return Ok(new_status);
            }
        }
        Err(anyhow!("Cut with ID {} not found in episode {}", cut_id, state.episode_id))
    }

    pub fn bulk_set_approval(
        &self,
        state: &mut EpisodeReviewState,
        category: Option<CutCategory>,
        approved: bool,
    ) -> Result<()> {
        for cut in &mut state.cuts {
            if category.is_none() || Some(cut.category) == category {
                cut.approved = approved;
            }
        }
        self.save_state(state)?;
        Ok(())
    }

    pub fn add_custom_cut(
        &self,
        state: &mut EpisodeReviewState,
        start_sec: f64,
        end_sec: f64,
        category: CutCategory,
        reason: String,
        transcript_snippet: String,
        approved: bool,
    ) -> Result<CutSegment> {
        if start_sec >= end_sec {
            return Err(anyhow!("start_sec ({}) must be strictly less than end_sec ({})", start_sec, end_sec));
        }
        if start_sec < 0.0 {
            return Err(anyhow!("start_sec ({:.2}) cannot be negative", start_sec));
        }
        if end_sec > state.total_duration_sec {
            state.total_duration_sec = end_sec;
        }

        let next_id = state.cuts.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let duration_sec = ((end_sec - start_sec) * 1000.0).round() / 1000.0;

        let cut = CutSegment {
            id: next_id,
            start_sec,
            end_sec,
            duration_sec,
            category,
            reason,
            transcript_snippet,
            approved,
        };

        state.cuts.push(cut.clone());
        state.cuts.sort_by(|a, b| a.start_sec.partial_cmp(&b.start_sec).unwrap_or(std::cmp::Ordering::Equal));

        self.save_state(state)?;
        Ok(cut)
    }

    pub fn delete_cut(&self, state: &mut EpisodeReviewState, cut_id: usize) -> Result<()> {
        let initial_len = state.cuts.len();
        state.cuts.retain(|c| c.id != cut_id);

        if state.cuts.len() == initial_len {
            return Err(anyhow!("Cut with ID {} not found in episode {}", cut_id, state.episode_id));
        }

        self.save_state(state)?;
        Ok(())
    }

    pub fn update_settings(
        &self,
        state: &mut EpisodeReviewState,
        padding_sec: Option<f64>,
        skip_assets: Option<bool>,
    ) -> Result<()> {
        if let Some(p) = padding_sec {
            state.padding_sec = p.max(0.0);
        }
        if let Some(sa) = skip_assets {
            state.skip_asset_generation = sa;
        }
        self.save_state(state)?;
        Ok(())
    }

    pub fn calculate_metrics(&self, state: &EpisodeReviewState) -> ReviewMetrics {
        let pad = state.padding_sec;
        let mut effective_cut_sec = 0.0;
        let mut approved_count = 0;
        let mut tech_count = 0;
        let mut sem_count = 0;
        let mut custom_count = 0;

        for cut in &state.cuts {
            match cut.category {
                CutCategory::Technical => tech_count += 1,
                CutCategory::Custom => custom_count += 1,
                CutCategory::Semantic => sem_count += 1,
            }

            if cut.approved {
                approved_count += 1;
                let c_start = cut.start_sec + pad;
                let c_end = cut.end_sec - pad;
                if c_end > c_start {
                    effective_cut_sec += c_end - c_start;
                }
            }
        }

        let final_duration_sec = (state.total_duration_sec - effective_cut_sec).max(0.0);

        ReviewMetrics {
            total_duration_sec: (state.total_duration_sec * 100.0).round() / 100.0,
            effective_cut_sec: (effective_cut_sec * 100.0).round() / 100.0,
            final_duration_sec: (final_duration_sec * 100.0).round() / 100.0,
            total_cuts: state.cuts.len(),
            approved_cuts: approved_count,
            technical_cuts: tech_count,
            semantic_cuts: sem_count,
            custom_cuts: custom_count,
            padding_sec: state.padding_sec,
            skip_asset_generation: state.skip_asset_generation,
            is_finalized: state.is_finalized,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_state_store_lifecycle() {
        let tmp = tempdir().unwrap();
        let store = StateStore::new(tmp.path());

        let mut state = EpisodeReviewState {
            episode_id: 1,
            title: "Test Ep".into(),
            series_name: "Series".into(),
            video_file: "video.mp4".into(),
            vtt_file: "transcript.vtt".into(),
            total_duration_sec: 120.0,
            padding_sec: 0.25,
            skip_asset_generation: false,
            cuts: vec![CutSegment {
                id: 1,
                start_sec: 10.0,
                end_sec: 20.0,
                duration_sec: 10.0,
                category: CutCategory::Technical,
                reason: "Silence".into(),
                transcript_snippet: "".into(),
                approved: true,
            }],
            chapters: vec![],
            speakers: vec![],
            shorts: vec![],
            short_crop: None,
            finishing: Default::default(),
            summary: "Summary".into(),
            is_finalized: false,
            updated_at: "".into(),
        };

        store.save_state(&mut state).unwrap();

        let loaded = store.load_state(1).unwrap().expect("State should exist");
        assert_eq!(loaded.title, "Test Ep");
        assert_eq!(loaded.cuts.len(), 1);
        assert!(loaded.cuts[0].approved);

        // Toggle cut
        store.toggle_cut_approval(&mut state, 1, Some(false)).unwrap();
        assert!(!state.cuts[0].approved);

        // Add cut
        let new_cut = store
            .add_custom_cut(
                &mut state,
                30.0,
                40.0,
                CutCategory::Custom,
                "User cut".into(),
                "".into(),
                true,
            )
            .unwrap();
        assert_eq!(new_cut.id, 2);
        assert_eq!(state.cuts.len(), 2);

        // Delete cut
        store.delete_cut(&mut state, 1).unwrap();
        assert_eq!(state.cuts.len(), 1);
        assert_eq!(state.cuts[0].id, 2);
    }
}
