//! How far a job is, how fast it goes and how long it has left.

use super::{BatchItemState, BatchItemStatus, BatchJobStatus};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Before this, the time left would jump around too much to be of use.
const SETTLING: Duration = Duration::from_secs(1);

/// Follows one run of a job. A resumed job starts a new one: the time that the
/// app was closed does not count, nor what was done before.
pub struct Pace {
    started: Instant,
    /// How much of the job each item is.
    weights: Vec<f64>,
    already_done: f64,
    /// Seconds of video in each item, as they become known.
    seconds: Mutex<Vec<f64>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Measure {
    progress: f64,
    speed: Option<f64>,
    seconds_left: Option<f64>,
}

impl Pace {
    /// `weights` goes with `items`. Any unit will do.
    pub fn start(items: &[BatchItemStatus], weights: Vec<f64>) -> Self {
        Self {
            started: Instant::now(),
            already_done: progress(items, &weights),
            seconds: Mutex::new(vec![0.0; items.len()]),
            weights,
        }
    }

    pub fn set_seconds(&self, item: usize, seconds: f64) {
        let mut known = self.seconds.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = known.get_mut(item) {
            *slot = seconds;
        }
    }

    pub fn update(&self, job: &mut BatchJobStatus) {
        let measure = self.measure(&job.items, self.started.elapsed());
        job.progress = measure.progress as f32;
        job.speed = measure.speed.map(|speed| speed as f32);
        job.seconds_left = measure.seconds_left.map(|left| left.ceil() as u64);
    }

    fn measure(&self, items: &[BatchItemStatus], elapsed: Duration) -> Measure {
        let progress = progress(items, &self.weights);
        let advanced = progress - self.already_done;
        if elapsed < SETTLING || advanced <= 0.0 {
            return Measure {
                progress,
                speed: None,
                seconds_left: None,
            };
        }
        let elapsed = elapsed.as_secs_f64();
        let seconds = self.seconds.lock().unwrap_or_else(PoisonError::into_inner);
        let watched: f64 = seconds
            .iter()
            .zip(items)
            .map(|(seconds, item)| seconds * f64::from(item.progress))
            .sum();
        Measure {
            progress,
            speed: (watched > 0.0).then_some(watched / elapsed),
            seconds_left: Some((1.0 - progress).max(0.0) * elapsed / advanced),
        }
    }
}

/// From 0 to 1. Items that will not advance any more count as done.
fn progress(items: &[BatchItemStatus], weights: &[f64]) -> f64 {
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    let done: f64 = items
        .iter()
        .zip(weights)
        .map(|(item, weight)| match item.state {
            BatchItemState::Pending | BatchItemState::Running => {
                weight * f64::from(item.progress.clamp(0.0, 1.0))
            }
            _ => *weight,
        })
        .sum();
    (done / total).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::BatchMediaType;

    fn item(state: BatchItemState, progress: f32) -> BatchItemStatus {
        BatchItemStatus {
            state,
            progress,
            ..BatchItemStatus::new("clip.mp4", BatchMediaType::Video, 0)
        }
    }

    #[test]
    fn a_long_video_weighs_more_than_a_photo() {
        let mut items = [
            item(BatchItemState::Pending, 0.0),
            item(BatchItemState::Pending, 0.0),
        ];
        let pace = Pace::start(&items, vec![900.0, 100.0]);
        pace.set_seconds(0, 60.0);
        items[1] = item(BatchItemState::Done, 1.0);
        items[0] = item(BatchItemState::Running, 0.5);

        let measure = pace.measure(&items, Duration::from_secs(10));

        // 450 + 100 of 1000 in 10 s: 45 % is left. 30 s of video were seen.
        assert!((measure.progress - 0.55).abs() < 1e-6);
        assert!((measure.speed.unwrap() - 3.0).abs() < 1e-6);
        assert!((measure.seconds_left.unwrap() - 8.1818).abs() < 1e-3);
    }

    #[test]
    fn what_was_done_before_a_restart_does_not_make_it_look_faster() {
        let mut items = [
            item(BatchItemState::Done, 1.0),
            item(BatchItemState::Pending, 0.0),
        ];
        let pace = Pace::start(&items, vec![1.0, 1.0]);
        items[1] = item(BatchItemState::Running, 0.5);
        let measure = pace.measure(&items, Duration::from_secs(10));
        assert_eq!(measure.progress, 0.75);
        assert!((measure.seconds_left.unwrap() - 10.0).abs() < 1e-6);
    }

    #[test]
    fn nothing_is_promised_before_there_is_something_to_go_by() {
        let mut items = [item(BatchItemState::Running, 0.0)];
        let pace = Pace::start(&items, vec![1.0]);
        let waiting = pace.measure(&items, Duration::from_secs(10));
        assert_eq!((waiting.speed, waiting.seconds_left), (None, None));
        items[0].progress = 0.1;
        let early = pace.measure(&items, Duration::from_millis(200));
        assert_eq!(early.seconds_left, None);
    }
}
