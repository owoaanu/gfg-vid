pub mod fcpxml;
pub mod kdenlive;
pub mod otio;

use crate::models::CutSegment;

/// Applies boundary padding to approved cuts, merges overlapping intervals,
/// and inverts cuts into contiguous 'keep' intervals spanning 0.0 to total_duration_sec.
pub fn calculate_keep_ranges(
    cuts: &[CutSegment],
    total_duration_sec: f64,
    padding_sec: f64,
    min_clip_duration_sec: f64,
) -> Vec<(f64, f64)> {
    let mut padded_cuts: Vec<(f64, f64)> = Vec::new();

    for cut in cuts {
        if !cut.approved {
            continue;
        }
        // Padding delays cut start and pulls back cut end
        let c_start = (cut.start_sec + padding_sec).max(0.0);
        let c_end = (cut.end_sec - padding_sec).min(total_duration_sec);
        if c_end > c_start {
            padded_cuts.push((c_start, c_end));
        }
    }

    if padded_cuts.is_empty() {
        return vec![(0.0, total_duration_sec)];
    }

    // Sort cuts chronologically by start time
    padded_cuts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // Merge overlapping or contiguous cuts
    let mut merged_cuts: Vec<(f64, f64)> = Vec::new();
    let (mut current_start, mut current_end) = padded_cuts[0];

    for (next_start, next_end) in padded_cuts.into_iter().skip(1) {
        if next_start <= current_end {
            current_end = current_end.max(next_end);
        } else {
            merged_cuts.push((current_start, current_end));
            current_start = next_start;
            current_end = next_end;
        }
    }
    merged_cuts.push((current_start, current_end));

    // Invert cuts to keeps
    let mut keeps: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0;

    for (cut_start, cut_end) in merged_cuts {
        if cut_start > cursor {
            let seg_duration = cut_start - cursor;
            if seg_duration >= min_clip_duration_sec {
                keeps.push((
                    (cursor * 1000.0).round() / 1000.0,
                    (cut_start * 1000.0).round() / 1000.0,
                ));
            }
        }
        cursor = cursor.max(cut_end);
    }

    if cursor < total_duration_sec {
        let seg_duration = total_duration_sec - cursor;
        if seg_duration >= min_clip_duration_sec {
            keeps.push((
                (cursor * 1000.0).round() / 1000.0,
                (total_duration_sec * 1000.0).round() / 1000.0,
            ));
        }
    }

    keeps
}

/// Maps a timestamp from the original raw video source into the timeline's cumulative playback time.
/// Returns None if the source timestamp falls within an edited-out cut segment.
pub fn map_source_time_to_timeline(source_time_sec: f64, keeps: &[(f64, f64)]) -> Option<f64> {
    let mut timeline_accum = 0.0;
    for &(keep_start, keep_end) in keeps {
        if source_time_sec < keep_start {
            return None;
        }
        if source_time_sec >= keep_start && source_time_sec <= keep_end {
            let offset_within_segment = source_time_sec - keep_start;
            return Some(((timeline_accum + offset_within_segment) * 1000.0).round() / 1000.0);
        }
        timeline_accum += keep_end - keep_start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::CutCategory;

    #[test]
    fn test_calculate_keep_ranges_no_cuts() {
        let keeps = calculate_keep_ranges(&[], 100.0, 0.25, 0.15);
        assert_eq!(keeps, vec![(0.0, 100.0)]);
    }

    #[test]
    fn test_calculate_keep_ranges_with_padding() {
        let cuts = vec![CutSegment {
            id: 1,
            start_sec: 10.0,
            end_sec: 20.0,
            duration_sec: 10.0,
            category: CutCategory::Technical,
            reason: "Dead air".into(),
            transcript_snippet: "".into(),
            approved: true,
        }];

        // Padding = 0.25 -> cut starts at 10.25 and ends at 19.75
        // Keeps: [0.0, 10.25] and [19.75, 100.0]
        let keeps = calculate_keep_ranges(&cuts, 100.0, 0.25, 0.15);
        assert_eq!(keeps, vec![(0.0, 10.25), (19.75, 100.0)]);
    }

    #[test]
    fn test_map_source_time_to_timeline() {
        let keeps = vec![(0.0, 10.0), (20.0, 50.0)];
        assert_eq!(map_source_time_to_timeline(5.0, &keeps), Some(5.0));
        assert_eq!(map_source_time_to_timeline(15.0, &keeps), None); // In cut
        assert_eq!(map_source_time_to_timeline(25.0, &keeps), Some(15.0)); // 10.0 + 5.0
    }
}
