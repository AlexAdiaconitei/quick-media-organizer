//! What the user has to know about their data although no command failed: a
//! save that did not work, a file that had to be set aside.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// `key` indexes the UI's message table, as in `ActionResult`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub key: String,
    #[serde(default)]
    pub args: HashMap<String, String>,
}

impl Notice {
    pub fn new(key: &str, args: &[(&str, String)]) -> Self {
        Self {
            key: key.to_string(),
            args: args
                .iter()
                .map(|(name, value)| (name.to_string(), value.clone()))
                .collect(),
        }
    }
}

type Sink = Box<dyn Fn(&Notice) + Send>;

/// Notices wait here until the window asks for them the first time. From then
/// on each one goes straight to it.
#[derive(Default)]
pub struct Notices(Mutex<Inbox>);

#[derive(Default)]
struct Inbox {
    waiting: Vec<Notice>,
    sink: Option<Sink>,
    window_listens: bool,
}

impl Notices {
    pub fn connect(&self, sink: impl Fn(&Notice) + Send + 'static) {
        self.inbox().sink = Some(Box::new(sink));
    }

    pub fn add(&self, key: &str, args: &[(&str, String)]) {
        let notice = Notice::new(key, args);
        let mut inbox = self.inbox();
        match &inbox.sink {
            Some(send) if inbox.window_listens => send(&notice),
            _ => inbox.waiting.push(notice),
        }
    }

    pub fn take(&self) -> Vec<Notice> {
        let mut inbox = self.inbox();
        inbox.window_listens = true;
        std::mem::take(&mut inbox.waiting)
    }

    fn inbox(&self) -> std::sync::MutexGuard<'_, Inbox> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
