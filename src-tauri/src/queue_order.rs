//! The order of an album that is shown before every date is known.
//!
//! Until the files have been read they are sorted by the date they were
//! modified. When the real dates arrive the user may be reviewing already, and
//! a plain sort would put files nobody has seen behind them. So what was seen
//! meanwhile stays together, and everything else goes after it.
//!
//! The session remembers it: the album has to open in the same order again.

use crate::media::{compare_items, is_video_extension, sort_items};
use crate::models::{MediaItem, SortMode};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

/// What sets the queue apart from a plain sort by date. By default, nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueOrder {
    /// Everything before this file was seen another day. Without it, only
    /// `seen` was.
    #[serde(default)]
    pub resumed_at: Option<ResumedAt>,
    /// Files seen while the dates were being read, in the order of the queue.
    #[serde(default)]
    pub seen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumedAt {
    pub path: String,
    /// Kept for when the file is no longer in the queue.
    pub date: Option<String>,
    /// Up to 0.2.0 videos went by the date they were modified. What was
    /// already seen has to be worked out in that order.
    #[serde(default)]
    pub old_video_dates: bool,
}

impl ResumedAt {
    pub fn new(item: &MediaItem, old_video_dates: bool) -> Self {
        let mut resumed = Self {
            path: item.id.clone(),
            date: None,
            old_video_dates,
        };
        resumed.date = resumed.date_of(item).cloned();
        resumed
    }

    fn date_of<'a>(&self, item: &'a MediaItem) -> Option<&'a String> {
        let known = item.exif_date.as_ref();
        known
            .filter(|_| !(self.old_video_dates && item.is_video))
            .or(item.modified_at.as_ref())
    }

    /// Whether `item` was already behind when the review was resumed.
    fn had_passed(&self, item: &MediaItem) -> bool {
        let name = Path::new(&self.path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let place = (self.date.as_ref(), name, self.path.as_str());
        (
            self.date_of(item),
            item.file_name.as_str(),
            item.id.as_str(),
        )
            .cmp(&place)
            == Ordering::Less
    }
}

fn is_video(path: &str) -> bool {
    let extension = Path::new(path).extension();
    extension
        .and_then(|extension| extension.to_str())
        .is_some_and(is_video_extension)
}

impl QueueOrder {
    /// From here on the queue is shown without knowing every date.
    pub fn start_provisional(&mut self, current: Option<&MediaItem>, resumed: bool) {
        let Some(current) = current else {
            return;
        };
        if resumed && *self == Self::default() {
            self.resumed_at = Some(ResumedAt::new(current, false));
        }
        self.see(&current.id);
    }

    pub fn see(&mut self, id: &str) {
        if !self.seen.iter().any(|seen| seen == id) {
            self.seen.push(id.to_string());
        }
    }

    pub fn rename(&mut self, old: &str, new: &str) {
        let resumed = self.resumed_at.iter_mut().map(|resumed| &mut resumed.path);
        for path in self.seen.iter_mut().chain(resumed) {
            if path == old {
                *path = new.to_string();
            }
        }
    }

    /// Sorts `items` as far as their dates are known.
    pub fn arrange(&mut self, items: &mut Vec<MediaItem>, mode: SortMode) {
        sort_items(items, mode);
        if mode != SortMode::ExifDate || *self == Self::default() {
            return;
        }
        if let Some(resumed) = &mut self.resumed_at {
            if let Some(item) = items.iter().find(|item| item.id == resumed.path) {
                resumed.date = resumed.date_of(item).cloned();
            }
        }
        let places: HashMap<&str, usize> =
            (self.seen.iter().map(String::as_str)).zip(0..).collect();
        let (mut seen, rest): (Vec<_>, Vec<_>) = std::mem::take(items)
            .into_iter()
            .partition(|item| places.contains_key(item.id.as_str()));
        seen.sort_by_key(|item| places[item.id.as_str()]);
        let (behind, ahead): (Vec<_>, Vec<_>) = rest.into_iter().partition(|item| {
            let resumed = self.resumed_at.as_ref();
            resumed.is_some_and(|resumed| resumed.had_passed(item))
        });
        items.extend(behind.into_iter().chain(seen).chain(ahead));
    }

    /// [`Self::arrange`] once every date is known. `items` comes in the order
    /// of the screen, and what was seen keeps it.
    pub fn settle(&mut self, items: &mut Vec<MediaItem>, mode: SortMode) {
        let places: HashMap<&str, usize> = (items.iter().map(|item| item.id.as_str()))
            .zip(0..)
            .collect();
        self.seen
            .sort_by_key(|id| places.get(id.as_str()).copied().unwrap_or(usize::MAX));
        self.arrange(items, mode);
        self.forget_if_plain(items, mode);
    }

    /// Most of the time the queue ends up as any other.
    pub fn forget_if_plain(&mut self, items: &[MediaItem], mode: SortMode) {
        let is_plain = items
            .windows(2)
            .all(|pair| compare_items(&pair[0], &pair[1], mode) != Ordering::Greater);
        if is_plain {
            *self = Self::default();
        }
    }

    /// The file the review was resumed at can be gone by the time its date is
    /// known.
    pub fn learn_date(&mut self, date_of: impl Fn(&str) -> Option<String>) {
        if let Some(resumed) = &mut self.resumed_at {
            let was_by_modified = resumed.old_video_dates && is_video(&resumed.path);
            if let Some(date) = date_of(&resumed.path).filter(|_| !was_by_modified) {
                resumed.date = Some(date);
            }
        }
    }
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

    fn order(items: &[MediaItem]) -> String {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    /// `seen` starts with the first file on screen. The album then opens again
    /// from what was saved.
    #[track_caller]
    fn check(shown: &str, seen: &str, resumed: bool, expected: &str) {
        let mut items = queue(shown);
        let mut queue_order = QueueOrder::default();
        for (index, id) in seen.chars().enumerate() {
            let item = &queue(&id.to_string())[0];
            if index == 0 {
                queue_order.start_provisional(Some(item), resumed);
            }
            queue_order.see(&item.id);
        }
        queue_order.settle(&mut items, SortMode::ExifDate);
        assert_eq!(order(&items), expected);

        let mut reopened = queue("edcba");
        queue_order.arrange(&mut reopened, SortMode::ExifDate);
        assert_eq!(order(&reopened), expected, "opened again");
    }

    #[test]
    fn a_new_album_keeps_the_file_on_screen_and_sorts_the_rest_after_it() {
        check("caebd", "c", false, "cabde");
    }

    #[test]
    fn what_was_already_seen_does_not_come_back_and_nothing_is_missed() {
        check("ecadb", "eca", false, "ecabd");
    }

    #[test]
    fn going_back_keeps_the_files_seen_ahead() {
        check("ecadb", "aec", false, "ecabd");
    }

    /// An undo can jump to the other end of the queue.
    #[test]
    fn files_between_two_seen_ones_are_still_offered() {
        check("ecadb", "eb", false, "ebacd");
    }

    #[test]
    fn a_resumed_album_recovers_its_place() {
        check("caebd", "c", true, "abcde");
    }

    #[test]
    fn a_resumed_album_does_not_skip_what_was_in_between() {
        // Resumed at b, then moved to e, which really is the last one.
        check("abedc", "be", true, "abecd");
    }

    #[test]
    fn an_order_like_any_other_is_forgotten() {
        let mut items = queue("abc");
        let mut queue_order = QueueOrder::default();
        queue_order.start_provisional(Some(&items[1]), true);
        queue_order.settle(&mut items, SortMode::ExifDate);
        assert_eq!(queue_order, QueueOrder::default());
    }

    #[test]
    fn a_resumed_file_that_is_gone_still_marks_the_place() {
        let mut items = queue("abedc");
        let mut queue_order = QueueOrder::default();
        queue_order.start_provisional(Some(&items[1]), true);
        items.remove(1);
        queue_order.see("e");
        queue_order.settle(&mut items, SortMode::ExifDate);
        assert_eq!(order(&items), "aecd");
    }

    /// Sessions up to 0.2.0 had `v` last, by the date it was copied.
    #[test]
    fn a_video_that_moves_back_in_time_is_still_offered() {
        let mut items = queue("abcd");
        items[0].is_video = true;
        items[0].modified_at = Some("z".into());
        let mut queue_order = QueueOrder {
            resumed_at: Some(ResumedAt::new(&items[2], true)),
            seen: vec!["c".into()],
        };
        queue_order.settle(&mut items, SortMode::ExifDate);
        assert_eq!(order(&items), "bcad");
    }

    #[test]
    fn other_sorts_are_never_touched() {
        let mut items = queue("cab");
        let mut queue_order = QueueOrder {
            resumed_at: None,
            seen: vec!["c".into()],
        };
        queue_order.arrange(&mut items, SortMode::FileName);
        assert_eq!(order(&items), "abc");
    }
}
