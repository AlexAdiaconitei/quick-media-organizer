//! Which parts of a video stay. Pure: times in, times out.

use super::{CutError, KeepRange};

/// Shorter pieces than this are indistinguishable from a slip of the marker.
pub const MIN_PIECE_MS: u64 = 50;

/// Keyframe times come rounded to the millisecond.
const ROUNDING_MS: u64 = 1;

/// Checks the ranges against the video and clamps the last one to its end.
/// They must be in order and must not overlap.
pub fn normalize(keep: &[KeepRange], duration_ms: u64) -> Result<Vec<KeepRange>, CutError> {
    let in_order = |pair: &[KeepRange]| pair[0].end_ms.min(duration_ms) <= pair[1].start_ms;
    if !keep.windows(2).all(in_order) {
        return Err(CutError::InvalidRanges);
    }
    check_clips(keep, duration_ms)
}

/// Same, for ranges that can be in any order and overlap.
pub fn check_clips(keep: &[KeepRange], duration_ms: u64) -> Result<Vec<KeepRange>, CutError> {
    if keep.is_empty() {
        return Err(CutError::InvalidRanges);
    }
    let check = |range: &KeepRange| {
        let end_ms = range.end_ms.min(duration_ms);
        if end_ms < range.start_ms.saturating_add(MIN_PIECE_MS) {
            return Err(CutError::TooShort);
        }
        Ok(KeepRange {
            end_ms,
            ..range.clone()
        })
    };
    keep.iter().map(check).collect()
}

/// Joins each clip with the next one when that goes on where it ends: there
/// is nothing to cut between them.
pub fn merge_continued(clips: Vec<KeepRange>) -> Vec<KeepRange> {
    let mut merged: Vec<KeepRange> = Vec::with_capacity(clips.len());
    for clip in clips {
        match merged.last_mut() {
            Some(last) if last.end_ms == clip.start_ms => last.end_ms = clip.end_ms,
            _ => merged.push(clip),
        }
    }
    merged
}

/// What `keep` leaves out, as `(start, end)`. Slivers too short to notice do
/// not count.
pub fn complement(keep: &[KeepRange], duration_ms: u64) -> Vec<(u64, u64)> {
    let starts = keep.iter().map(|range| range.start_ms).chain([duration_ms]);
    let ends = [0].into_iter().chain(keep.iter().map(|range| range.end_ms));
    ends.zip(starts)
        .filter(|(from, to)| to.saturating_sub(*from) >= MIN_PIECE_MS)
        .collect()
}

/// Joins the ranges that a stream copy cannot separate. A piece starts at the
/// keyframe before it, and when that keyframe belongs to the piece before, the
/// gap between them cannot be removed: starting there would play it twice.
/// Returns whether that happened to any gap.
pub fn merge_inseparable(ranges: Vec<KeepRange>) -> (Vec<KeepRange>, bool) {
    let mut merged: Vec<KeepRange> = Vec::with_capacity(ranges.len());
    let mut lost_a_gap = false;
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start_ms <= last.end_ms + ROUNDING_MS => {
                lost_a_gap |= range.start_ms + ROUNDING_MS < last.end_ms;
                last.end_ms = range.end_ms;
            }
            _ => merged.push(range),
        }
    }
    (merged, lost_a_gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(times: &[(u64, u64)]) -> Vec<KeepRange> {
        times
            .iter()
            .map(|&(start_ms, end_ms)| KeepRange {
                start_ms,
                end_ms,
                name: None,
            })
            .collect()
    }

    #[test]
    fn a_range_past_the_end_stops_at_the_end() {
        let kept = normalize(&ranges(&[(0, 1000), (2000, 99_000)]), 10_000).unwrap();
        assert_eq!(kept, ranges(&[(0, 1000), (2000, 10_000)]));
    }

    #[test]
    fn ranges_that_make_no_sense_are_rejected() {
        let check = |times: &[(u64, u64)]| normalize(&ranges(times), 10_000).unwrap_err();
        assert!(matches!(check(&[]), CutError::InvalidRanges));
        assert!(matches!(
            check(&[(5000, 6000), (0, 1000)]),
            CutError::InvalidRanges
        ));
        assert!(matches!(
            check(&[(0, 3000), (2000, 4000)]),
            CutError::InvalidRanges
        ));
        assert!(matches!(check(&[(3000, 2000)]), CutError::TooShort));
        assert!(matches!(check(&[(3000, 3020)]), CutError::TooShort));
        assert!(matches!(check(&[(20_000, 30_000)]), CutError::TooShort));
        assert!(matches!(check(&[(u64::MAX, u64::MAX)]), CutError::TooShort));
    }

    #[test]
    fn clips_can_be_in_any_order_and_overlap() {
        let clips = ranges(&[(5000, 99_000), (0, 6000), (2000, 3000)]);
        let checked = check_clips(&clips, 10_000).unwrap();
        assert_eq!(checked, ranges(&[(5000, 10_000), (0, 6000), (2000, 3000)]));
        assert_eq!(check_clips(&[], 10_000), Err(CutError::InvalidRanges));
        assert_eq!(
            check_clips(&ranges(&[(0, 6000), (3000, 3020)]), 10_000),
            Err(CutError::TooShort)
        );
    }

    #[test]
    fn only_clips_that_go_on_one_after_another_become_one() {
        let clips = ranges(&[(5000, 6000), (6000, 7000), (0, 5000), (4000, 9000)]);
        let merged = ranges(&[(5000, 7000), (0, 5000), (4000, 9000)]);
        assert_eq!(merge_continued(clips), merged);
    }

    #[test]
    fn the_complement_is_everything_removed() {
        assert_eq!(
            complement(&ranges(&[(1000, 2000), (5000, 9000)]), 10_000),
            [(0, 1000), (2000, 5000), (9000, 10_000)]
        );
        assert_eq!(complement(&ranges(&[(0, 10_000)]), 10_000), []);
        assert_eq!(complement(&ranges(&[(20, 9980)]), 10_000), []);
    }

    #[test]
    fn a_gap_without_its_own_keyframe_is_not_played_twice() {
        let (merged, lost) = merge_inseparable(ranges(&[(0, 12_000), (10_000, 20_000)]));
        assert_eq!(merged, ranges(&[(0, 20_000)]));
        assert!(lost);

        let (merged, lost) = merge_inseparable(ranges(&[(0, 5000), (10_000, 20_000)]));
        assert_eq!(merged.len(), 2);
        assert!(!lost);
    }

    #[test]
    fn touching_ranges_become_one_without_a_warning() {
        let (merged, lost) = merge_inseparable(ranges(&[(0, 5000), (5000, 9000)]));
        assert_eq!(merged, ranges(&[(0, 9000)]));
        assert!(!lost);
    }
}
