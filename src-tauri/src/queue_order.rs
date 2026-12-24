//! The order of an album that is shown before every date is known.
//!
//! Until the files have been read they are sorted by the date they were
//! modified. When the real dates arrive the user may be reviewing already, and
//! a plain sort would put files nobody has seen behind them. So the stretch
//! already seen stays together, with the current file where it is on screen.

use crate::media::sort_items;
use crate::models::{MediaItem, SortMode};

/// The stretch of the queue seen since an album was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    first: usize,
    last: usize,
    /// Everything before the file the review was resumed at was seen another
    /// day, in the real order.
    resumed: bool,
}

impl Seen {
    pub fn new(start: usize, resumed: bool) -> Self {
        Self {
            first: start,
            last: start,
            resumed,
        }
    }

    pub fn visit(&mut self, index: usize) {
        self.first = self.first.min(index);
        self.last = self.last.max(index);
    }
}

/// Sorts `items`, whose dates are now known, and returns where the current one
/// ends up.
pub fn settle(items: &mut Vec<MediaItem>, current: usize, seen: &Seen, mode: SortMode) -> usize {
    if items.is_empty() {
        return 0;
    }
    let current = current.min(items.len() - 1);
    let first = seen.first.min(current);
    let last = seen.last.clamp(current, items.len() - 1);

    let anchor = items[first].id.clone();
    let stretch: Vec<_> = items.drain(first..=last).collect();
    // Finds the place of the first one seen among the rest.
    let mut rest = std::mem::take(items);
    rest.push(stretch[0].clone());
    sort_items(&mut rest, mode);
    let place = rest.iter().position(|item| item.id == anchor).unwrap_or(0);
    rest.remove(place);

    let place = if seen.resumed { place } else { 0 };
    rest.splice(place..place, stretch);
    *items = rest;
    place + (current - first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MediaKind;

    /// Files named after their real date, in the order they are shown.
    fn queue(names: &str) -> Vec<MediaItem> {
        names
            .chars()
            .map(|name| MediaItem {
                id: name.into(),
                paths: vec![name.into()],
                file_name: name.into(),
                extension: "jpg".into(),
                exif_date: Some(name.into()),
                modified_at: None,
                size_bytes: 1,
                is_video: false,
                kind: MediaKind::Single,
                width: None,
                height: None,
                duration_ms: None,
            })
            .collect()
    }

    #[track_caller]
    fn check(shown: &str, current: char, seen: &Seen, expected: &str) {
        let mut items = queue(shown);
        let index = shown.find(current).unwrap();
        let index = settle(&mut items, index, seen, SortMode::ExifDate);
        let order: String = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, expected);
        assert_eq!(items[index].id, current.to_string());
    }

    #[test]
    fn a_new_album_keeps_the_file_on_screen_and_sorts_the_rest_after_it() {
        check("caebd", 'c', &Seen::new(0, false), "cabde");
    }

    #[test]
    fn what_was_already_seen_does_not_come_back_and_nothing_is_missed() {
        let mut seen = Seen::new(0, false);
        seen.visit(1);
        seen.visit(2);
        check("ecadb", 'a', &seen, "ecabd");
    }

    #[test]
    fn going_back_keeps_the_files_seen_ahead() {
        let mut seen = Seen::new(0, false);
        seen.visit(2);
        seen.visit(1);
        check("ecadb", 'c', &seen, "ecabd");
    }

    #[test]
    fn a_resumed_album_recovers_its_place() {
        check("caebd", 'c', &Seen::new(0, true), "abcde");
    }

    #[test]
    fn a_resumed_album_does_not_skip_what_was_in_between() {
        // Resumed at b, then moved to e, which really is the last one.
        let mut seen = Seen::new(1, true);
        seen.visit(2);
        check("abedc", 'e', &seen, "abecd");
    }

    #[test]
    fn a_shorter_queue_than_expected_is_not_a_problem() {
        let mut seen = Seen::new(3, false);
        seen.visit(9);
        check("ba", 'a', &seen, "ab");
        assert_eq!(settle(&mut Vec::new(), 4, &seen, SortMode::ExifDate), 0);
    }
}
