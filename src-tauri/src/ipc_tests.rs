//! Drives commands through Tauri's IPC, the way the window does.
//!
//! `on_message` plays the part of the main thread: a command that runs on it
//! answers before `on_message` returns, from that same thread, and would
//! freeze the window for as long as it takes.

use crate::batch::desktop::{EncoderSource, JobGate};
use crate::batch::FfmpegCapabilities;
use crate::capabilities::{CapabilitySource, CapabilityStore, Detection, FfmpegIdentity};
use crate::state::SharedState;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse, InvokeResponseBody};
use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{App, AppHandle, Listener, Manager, WebviewWindow, WebviewWindowBuilder};

/// Generous: it only decides how long a broken build takes to fail.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Answer {
    thread: ThreadId,
    pub result: Result<Value, Value>,
}

/// An ffmpeg whose detection counts itself and can be held halfway.
#[derive(Default)]
pub struct FakeFfmpeg {
    detections: Arc<AtomicUsize>,
    hold: Option<(Sender<()>, Mutex<Receiver<()>>)>,
}

impl CapabilitySource for FakeFfmpeg {
    fn identify(&self) -> Result<FfmpegIdentity, String> {
        Ok(FfmpegIdentity {
            path: "ffmpeg".into(),
            size: 1,
            modified_ms: 1,
            version: "ffmpeg version test".into(),
        })
    }

    fn detect(&self) -> Result<Detection, String> {
        self.detections.fetch_add(1, Ordering::SeqCst);
        if let Some((started, release)) = &self.hold {
            started.send(()).unwrap();
            let _ = release.lock().unwrap().recv_timeout(ANSWER_TIMEOUT);
        }
        Ok(Detection {
            capabilities: FfmpegCapabilities {
                available: true,
                ..FfmpegCapabilities::default()
            },
            conclusive: true,
        })
    }
}

pub struct TestApp {
    pub app: App<MockRuntime>,
    window: WebviewWindow<MockRuntime>,
}

impl TestApp {
    fn new(data_dir: &Path, ffmpeg: FakeFfmpeg) -> Self {
        let app = Self::unopened(data_dir, ffmpeg, EncoderSource::installed);
        app.app.state::<JobGate>().open();
        app
    }

    /// Before the interrupted jobs are back.
    pub fn unopened(
        data_dir: &Path,
        ffmpeg: FakeFfmpeg,
        encoder: impl FnOnce(&AppHandle<MockRuntime>) -> EncoderSource,
    ) -> Self {
        let app = mock_builder()
            .invoke_handler(crate::command_handler!())
            .build(mock_context(noop_assets()))
            .unwrap();
        let capabilities =
            CapabilityStore::new(data_dir.join("capabilities.json"), Box::new(ffmpeg));
        let encoder = encoder(app.handle());
        crate::manage_state(
            app.handle(),
            data_dir.to_path_buf(),
            data_dir.join("cache"),
            capabilities,
            encoder,
        );
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        Self { app, window }
    }

    pub fn send(&self, command: &str, args: Value) -> Receiver<Answer> {
        let (sender, receiver) = channel();
        let url = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        self.window.as_ref().clone().on_message(
            InvokeRequest {
                cmd: command.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
            Box::new(move |_, _, response, _, _| {
                let result = match response {
                    InvokeResponse::Ok(InvokeResponseBody::Json(text)) => {
                        Ok(serde_json::from_str(&text).unwrap())
                    }
                    InvokeResponse::Ok(InvokeResponseBody::Raw(_)) => Ok(Value::Null),
                    InvokeResponse::Err(error) => Err(error.0),
                };
                let _ = sender.send(Answer {
                    thread: std::thread::current().id(),
                    result,
                });
            }),
        );
        receiver
    }

    pub fn call(&self, command: &str, args: Value) -> Answer {
        self.send(command, args)
            .recv_timeout(ANSWER_TIMEOUT)
            .unwrap_or_else(|_| panic!("{command} never answered"))
    }
}

fn album(dir: &Path) -> std::path::PathBuf {
    let album = dir.join("album");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(album.join("a.jpg"), b"not really a photo").unwrap();
    std::fs::write(album.join("b.jpg"), b"not really a photo").unwrap();
    album
}

#[test]
fn commands_that_touch_disk_or_spawn_processes_leave_the_main_thread() {
    let dir = tempfile::tempdir().unwrap();
    let app = TestApp::new(&dir.path().join("data"), FakeFfmpeg::default());
    let album = album(dir.path());
    let missing = dir.path().join("missing.mkv");
    let settings = serde_json::to_value(crate::batch::BatchSettings::default()).unwrap();

    let commands = [
        ("get_bootstrap", json!({})),
        ("list_workspaces", json!({})),
        ("add_workspace", json!({ "path": album })),
        // Answered with an error, which is enough to see where they run.
        ("open_workspace", json!({ "id": "none" })),
        ("update_workspace", json!({ "id": "none", "pinned": true })),
        ("remove_workspace", json!({ "id": "none" })),
        ("relocate_workspace", json!({ "id": "none", "path": album })),
        ("close_workspace", json!({})),
        ("open_folder", json!({ "path": album })),
        ("get_app_settings", json!({})),
        ("complete_first_run", json!({})),
        ("set_locale", json!({ "locale": "es" })),
        (
            "set_ui_preferences",
            json!({
                "layoutMode": "sidebar",
                "showMetadata": true,
                "videoWithSound": false,
                "showShortcuts": false,
            }),
        ),
        ("get_state", json!({})),
        ("list_queue_items", json!({})),
        ("cancel_batch_job", json!({ "jobId": "none" })),
        ("retry_batch_job", json!({ "jobId": "none" })),
        ("set_armed_folder", json!({ "folder": null })),
        ("toggle_favorite_folder", json!({ "folder": "trip" })),
        ("skip_current", json!({ "delta": 1 })),
        ("go_to_file", json!({ "path": missing })),
        ("rename_current", json!({ "name": "renamed" })),
        ("undo_last", json!({})),
        (
            "move_current_to_folder",
            json!({ "folder": "trip", "name": null }),
        ),
        ("trash_current", json!({})),
        ("dismiss_session_complete", json!({})),
        ("restart_queue", json!({})),
        ("get_storage_overview", json!({})),
        ("clear_cache", json!({})),
        ("delete_orphan_backups", json!({ "paths": [missing] })),
        ("recover_originals", json!({ "paths": [missing] })),
        ("check_ffmpeg", json!({})),
        (
            "resolve_video_preview",
            json!({ "id": "a", "path": missing, "hevc": true }),
        ),
        (
            "fall_back_video_preview",
            json!({ "id": "a", "failed": "native", "hevc": false }),
        ),
        ("focus_video_preview", json!({ "id": "a", "seconds": 1.0 })),
        ("cancel_video_preview", json!({ "id": "a" })),
        ("request_filmstrip", json!({ "id": "a" })),
        ("get_waveform", json!({ "id": "a" })),
        ("close_video_preview", json!({ "id": "a" })),
        ("set_preview_cache_limit", json!({ "gigabytes": 10 })),
        ("diagnose_media_file", json!({ "path": missing })),
        (
            "trim_current_video",
            json!({ "trimStart": 0.0, "trimEnd": 1.0 }),
        ),
        ("probe_video_duration", json!({ "path": missing })),
        ("probe_media", json!({ "path": missing })),
        ("keyframe_before", json!({ "path": missing, "atMs": 0 })),
        ("open_video_edit", json!({ "path": missing })),
        (
            "save_video_edit",
            json!({ "path": missing, "version": "0-0", "edit": null }),
        ),
        ("get_ffmpeg_capabilities", json!({})),
        ("redetect_ffmpeg_capabilities", json!({})),
        (
            "scan_folder_media",
            json!({ "path": album, "recursive": true, "excludeDirs": [], "excludeDirNames": [] }),
        ),
        (
            "describe_media_paths",
            json!({ "paths": [album.join("a.jpg")] }),
        ),
        (
            "check_cut_names",
            json!({ "path": missing, "folder": null, "exact": false, "names": ["a"] }),
        ),
        (
            "get_backup_folders",
            json!({ "kind": "cut", "paths": [missing] }),
        ),
        ("get_batch_presets", json!({})),
        ("delete_batch_preset", json!({ "id": "none" })),
        ("get_last_batch_settings", json!({})),
        // Rejected before any path of the real app is touched.
        (
            "start_batch_job",
            json!({ "paths": [], "settings": settings }),
        ),
        (
            "estimate_batch_size",
            json!({ "paths": [], "settings": settings }),
        ),
        ("finalize_batch_job", json!({ "jobId": "none" })),
        ("list_jobs", json!({})),
        (
            "start_cut_job",
            json!({ "request": {
                "source": album.join("a.jpg"),
                "keep": [],
                "output": "joined",
                "precision": { "mode": "keyframe" },
                "destination": { "mode": "sibling" },
            } }),
        ),
        (
            "report_error",
            json!({ "source": "test", "message": "test" }),
        ),
        ("get_error_log", json!({})),
        ("get_error_log_path", json!({})),
        ("clear_error_log", json!({})),
    ];
    let main_thread = std::thread::current().id();
    let blocking: Vec<&str> = commands
        .into_iter()
        .filter(|(command, args)| app.call(command, args.clone()).thread == main_thread)
        .map(|(command, _)| command)
        .collect();
    assert!(blocking.is_empty(), "ran on the main thread: {blocking:?}");
}

#[test]
fn other_commands_answer_while_a_slow_one_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (started, has_started) = channel();
    let (release, released) = channel();
    let app = TestApp::new(
        &dir.path().join("data"),
        FakeFfmpeg {
            hold: Some((started, Mutex::new(released))),
            ..FakeFfmpeg::default()
        },
    );

    let slow = app.send("get_ffmpeg_capabilities", json!({}));
    has_started.recv_timeout(ANSWER_TIMEOUT).unwrap();

    let opened = app.call("open_folder", json!({ "path": album(dir.path()) }));
    assert_eq!(opened.result.unwrap()["total"], 2);
    let skipped = app.call("skip_current", json!({ "delta": 1 }));
    assert_eq!(skipped.result.unwrap()["current_index"], 1);

    assert!(
        slow.try_recv().is_err(),
        "the slow command is still running"
    );
    release.send(()).unwrap();
    let answer = slow.recv_timeout(ANSWER_TIMEOUT).unwrap();
    assert_eq!(answer.result.unwrap()["available"], true);
}

/// What the window asks for on its own when it starts (`+page.svelte` and the
/// closed `BatchPanel`).
#[test]
fn a_normal_start_never_probes_the_encoders() {
    let dir = tempfile::tempdir().unwrap();
    let detections = Arc::new(AtomicUsize::new(0));
    let app = TestApp::new(
        &dir.path().join("data"),
        FakeFfmpeg {
            detections: Arc::clone(&detections),
            hold: None,
        },
    );

    for command in [
        "get_app_settings",
        "get_state",
        "get_error_log_path",
        "check_ffmpeg",
        "get_batch_presets",
        "get_last_batch_settings",
        "list_jobs",
    ] {
        app.call(command, json!({})).result.unwrap();
    }
    app.call("open_folder", json!({ "path": album(dir.path()) }))
        .result
        .unwrap();
    assert_eq!(detections.load(Ordering::SeqCst), 0);

    app.call("get_ffmpeg_capabilities", json!({}))
        .result
        .unwrap();
    assert_eq!(detections.load(Ordering::SeqCst), 1);
}

#[test]
fn errors_still_reach_the_window_and_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let app = TestApp::new(&dir.path().join("data"), FakeFfmpeg::default());

    let failed = app.call("rename_current", json!({ "name": "x" }));
    assert_eq!(failed.result.unwrap_err(), "No folder open");

    let log = app.call("get_error_log", json!({})).result.unwrap();
    assert_eq!(log[0]["message"], "No folder open");
    assert_eq!(log[0]["context"]["command"], "rename_current");
}

/// Quick changes must land in the order they were made even if the state was
/// busy when they arrived.
#[test]
fn changes_made_while_the_state_is_busy_keep_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let app = TestApp::new(&dir.path().join("data"), FakeFfmpeg::default());
    let state = app.app.state::<SharedState>();

    let busy = state.lock().unwrap();
    let pending: Vec<_> = (0..20)
        .map(|index| {
            let answer = app.send("set_locale", json!({ "locale": index.to_string() }));
            // Commands start on a thread pool: let this one join the queue, as
            // the time between two key presses does.
            std::thread::sleep(Duration::from_millis(10));
            answer
        })
        .collect();
    drop(busy);
    for answer in pending {
        answer.recv_timeout(ANSWER_TIMEOUT).unwrap().result.unwrap();
    }

    assert_eq!(state.lock().unwrap().app_settings.locale, "19");
}

/// H12: previews used to live next to the settings, in the roaming profile.
#[test]
fn previews_are_built_in_the_cache_folder() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let app = TestApp::new(&data, FakeFfmpeg::default());
    let clip = dir.path().join("clip.mkv");
    let generated = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args([
            "testsrc=size=64x64:rate=5:duration=1",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&clip)
        .status();
    if !generated.is_ok_and(|status| status.success()) {
        eprintln!("skipping: ffmpeg not installed");
        return;
    }

    let (sender, updates) = channel();
    app.app.listen_any("video-preview", move |event| {
        let _ = sender.send(serde_json::from_str::<Value>(event.payload()).unwrap());
    });
    let answer = app.call(
        "resolve_video_preview",
        json!({ "id": "a", "path": clip, "hevc": true }),
    );
    assert_eq!(answer.result.unwrap()["mode"], "native");
    let failed = json!({ "id": "a", "failed": "native", "hevc": false });
    app.call("fall_back_video_preview", failed).result.unwrap();
    let copied = loop {
        let update = updates.recv_timeout(ANSWER_TIMEOUT).unwrap();
        assert_eq!(update["id"], "a");
        if update["state"] == "copied" {
            break update;
        }
    };
    let built = Path::new(copied["path"].as_str().unwrap());
    assert!(built.starts_with(data.join("cache").join("previews")));
    assert!(built.is_file());
}

#[test]
fn only_the_old_previews_are_deleted_from_the_data_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("video-previews")).unwrap();
    std::fs::write(dir.path().join("video-previews/old.mp4"), b"x").unwrap();
    std::fs::write(dir.path().join("settings.json"), b"{}").unwrap();

    crate::app_paths::delete_old_previews(dir.path());

    assert!(!dir.path().join("video-previews").exists());
    assert!(dir.path().join("settings.json").is_file());
}

/// The files are already replaced: finishing the job without its undo entry
/// would leave backups that nobody knows about.
#[test]
fn a_batch_keeps_its_checkpoint_until_its_undo_is_saved() {
    use crate::batch::checkpoint::{BatchCheckpoint, CheckpointStore};
    use crate::batch::queue::{Job, JobQueue};
    use crate::batch::{runner::new_job_status, BatchReplacement};
    use crate::storage::json::faults::{inject, Fault};

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let app = TestApp::new(&data, FakeFfmpeg::default());
    let album = album(dir.path());
    let opened = app.call("open_folder", json!({ "path": album }));
    let id = opened.result.unwrap()["workspace_id"].clone();
    app.call("close_workspace", json!({})).result.unwrap();

    let path = |name: &str| album.join(name).to_string_lossy().to_string();
    std::fs::write(path("a.bak"), "original").unwrap();
    let store = app.app.state::<CheckpointStore>();
    let finish = |name: &str, workspace: &Value| {
        let mut job = new_job_status(name.into(), vec![], None, true);
        job.running = false;
        job.workspace_id = serde_json::from_value(workspace.clone()).unwrap();
        job.replacements.push(BatchReplacement {
            backup_path: path("a.bak"),
            original_path: path("a.jpg"),
            converted_path: path("a.jpg"),
            converted_file: None,
            note: None,
        });
        let checkpoint = BatchCheckpoint::new(job.clone(), Default::default(), &[]);
        store.save(&checkpoint).unwrap();
        let job = Job::new(job, Default::default());
        app.app.state::<JobQueue>().add_finished(job);
    };
    let finalize = |name: &str| {
        app.call("finalize_batch_job", json!({ "jobId": name }))
            .result
    };

    finish("first", &id);
    let session = data.join("workspaces").join(id.as_str().unwrap());
    let fault = inject(&session.join("session.json"), Fault::Fails);
    finalize("first").unwrap_err();
    assert!(!store.load(&Default::default())[0].job.finalized);
    let jobs = app.call("list_jobs", json!({})).result.unwrap();
    assert_eq!(jobs[0]["finalized"], false);
    drop(fault);

    assert_eq!(finalize("first").unwrap()["notice"], Value::Null);
    assert!(store.load(&Default::default()).is_empty());
    let opened = app.call("open_workspace", json!({ "id": id }));
    opened.result.unwrap();
    let state = app.app.state::<SharedState>();
    assert_eq!(state.lock().unwrap().undo_stack.len(), 1);

    finish("second", &Value::Null);
    let notice = finalize("second").unwrap()["notice"].clone();
    assert_eq!(notice["key"], "storage.batchNotUndoable");
    assert_eq!(notice["args"]["path"], album.to_string_lossy().as_ref());
    assert!(store.load(&Default::default()).is_empty());
    assert_eq!(state.lock().unwrap().undo_stack.len(), 1);
}
