use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use gio::prelude::*;
use parking_lot::{Condvar, Mutex};
use san_core::{
    ActionError, ActionId, ActionOutcome, ItemId, ItemKey, ListItem, MAX_RESULTS, Provider,
    ProviderId,
    search::{Candidate, Search},
};
use serde::Deserialize;
use thiserror::Error;
use tracing::warn;

const PROVIDER_ID: &str = "active";
const FOCUS_ACTION: &str = "focus";
const NIRI_SOCKET_ENV: &str = "NIRI_SOCKET";
const IPC_TIMEOUT: Duration = Duration::from_millis(100);
const REFRESH_INTERVAL: Duration = Duration::from_millis(500);
const MAX_REPLY_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Error)]
enum ActiveError {
    #[error("niri IPC socket is not available")]
    Unavailable,
    #[error("niri IPC I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("invalid niri IPC reply: {0}")]
    Json(#[from] serde_json::Error),
    #[error("niri rejected request: {0}")]
    Protocol(String),
}

#[derive(Clone, Debug, Deserialize)]
struct Window {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    focus_timestamp: Option<FocusTimestamp>,
}

impl Window {
    fn display_title(&self) -> String {
        self.title
            .as_deref()
            .filter(|title| !title.trim().is_empty())
            .or_else(|| {
                self.app_id
                    .as_deref()
                    .filter(|app_id| !app_id.trim().is_empty())
            })
            .map_or_else(|| format!("Window {}", self.id), str::to_owned)
    }

    fn description(&self) -> Option<String> {
        self.app_id
            .clone()
            .filter(|app_id| !app_id.trim().is_empty())
    }

    fn search_text(&self, title: &str) -> String {
        match self.description() {
            Some(app_id) if title != app_id => format!("{title} {app_id}"),
            _ => title.to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
struct FocusTimestamp {
    secs: u64,
    nanos: u32,
}

#[derive(Debug, Deserialize)]
enum Reply {
    Ok(Response),
    Err(String),
}

#[derive(Debug, Deserialize)]
enum Response {
    Windows(Vec<Window>),
}

#[derive(Debug, Deserialize)]
enum FocusReply {
    Ok(FocusResponse),
    Err(String),
}

#[derive(Debug, Deserialize)]
enum FocusResponse {
    Handled,
}

struct Snapshot {
    windows: Vec<Window>,
}

impl Snapshot {
    fn from_windows(mut windows: Vec<Window>) -> Self {
        windows.sort_by(|a, b| {
            b.focus_timestamp
                .cmp(&a.focus_timestamp)
                .then_with(|| a.id.cmp(&b.id))
        });
        Self { windows }
    }
}

#[derive(Clone)]
struct SharedSnapshot {
    inner: Arc<Mutex<Arc<Snapshot>>>,
}

impl SharedSnapshot {
    fn new(snapshot: Snapshot) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Arc::new(snapshot))),
        }
    }

    fn current(&self) -> Arc<Snapshot> {
        Arc::clone(&self.inner.lock())
    }

    fn replace(&self, snapshot: Snapshot) {
        *self.inner.lock() = Arc::new(snapshot);
    }
}

pub struct Active {
    snapshot: SharedSnapshot,
    search: Search,
    _worker: Option<Worker>,
}

impl Active {
    pub fn load() -> Self {
        let mut active = Self::from_windows(fetch_windows().unwrap_or_default());
        if socket_path().is_ok() {
            active._worker = Worker::spawn(active.snapshot.clone());
        }
        active
    }

    fn from_windows(windows: Vec<Window>) -> Self {
        Self {
            snapshot: SharedSnapshot::new(Snapshot::from_windows(windows)),
            search: Search::new(),
            _worker: None,
        }
    }

    fn as_list_item(&self, window: &Window) -> ListItem {
        ListItem {
            key: ItemKey {
                provider: ProviderId::new(PROVIDER_ID),
                item: ItemId::new(window.id.to_string()),
            },
            title: window.display_title(),
            description: window.description(),
            icon: Some(gio::ThemedIcon::new("window-symbolic").upcast()),
            action: ActionId::new(FOCUS_ACTION),
        }
    }
}

impl Provider for Active {
    fn id(&self) -> ProviderId {
        ProviderId::new(PROVIDER_ID)
    }

    fn search(&self, query: &str) -> Vec<ListItem> {
        let snapshot = self.snapshot.current();
        if query.trim().is_empty() {
            return snapshot
                .windows
                .iter()
                .take(MAX_RESULTS)
                .map(|window| self.as_list_item(window))
                .collect();
        }

        let candidates: Vec<Candidate> = snapshot
            .windows
            .iter()
            .map(|window| {
                let title = window.display_title();
                Candidate::new(
                    window.id.to_string(),
                    title.clone(),
                    window.search_text(&title),
                )
            })
            .collect();
        self.search
            .search_top(query, candidates.iter(), MAX_RESULTS)
            .into_iter()
            .filter_map(|index| snapshot.windows.get(index))
            .map(|window| self.as_list_item(window))
            .collect()
    }

    fn activate(&self, item: &ItemId, action: &ActionId) -> Result<ActionOutcome, ActionError> {
        if action.as_str() != FOCUS_ACTION {
            return Err(ActionError::UnknownAction {
                item: item.as_str().to_owned(),
                action: action.as_str().to_owned(),
            });
        }

        let id = item
            .as_str()
            .parse::<u64>()
            .map_err(|_| ActionError::UnknownItem {
                item: item.as_str().to_owned(),
            })?;
        if !self
            .snapshot
            .current()
            .windows
            .iter()
            .any(|window| window.id == id)
        {
            return Err(ActionError::UnknownItem {
                item: item.as_str().to_owned(),
            });
        }

        focus_window(id).map_err(ActionError::provider)?;
        Ok(ActionOutcome::Dismiss)
    }
}

struct Worker {
    stop: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn(shared: SharedSnapshot) -> Option<Self> {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let thread_stop = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("san-active-refresh".to_owned())
            .spawn(move || refresh_loop(shared, thread_stop));

        match handle {
            Ok(handle) => Some(Self {
                stop,
                handle: Some(handle),
            }),
            Err(error) => {
                warn!(error = %error, "failed to spawn niri window refresh thread");
                None
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        {
            let mut stopped = self.stop.0.lock();
            *stopped = true;
            self.stop.1.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn refresh_loop(shared: SharedSnapshot, stop: Arc<(Mutex<bool>, Condvar)>) {
    let mut failing = false;
    loop {
        {
            let mut stopped = stop.0.lock();
            stop.1
                .wait_while_for(&mut stopped, |stopped| !*stopped, REFRESH_INTERVAL);
            if *stopped {
                break;
            }
        }

        match fetch_windows() {
            Ok(windows) => {
                failing = false;
                shared.replace(Snapshot::from_windows(windows));
            }
            Err(ActiveError::Unavailable) => {
                failing = false;
            }
            Err(error) => {
                if !failing {
                    warn!(error = %error, "failed to refresh niri windows");
                    failing = true;
                }
            }
        }
    }
}

fn socket_path() -> Result<PathBuf, ActiveError> {
    let path = env::var_os(NIRI_SOCKET_ENV).ok_or(ActiveError::Unavailable)?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(ActiveError::Unavailable);
    }
    Ok(path)
}

fn connect() -> Result<UnixStream, ActiveError> {
    let stream = UnixStream::connect(socket_path()?)?;
    stream.set_read_timeout(Some(IPC_TIMEOUT))?;
    stream.set_write_timeout(Some(IPC_TIMEOUT))?;
    Ok(stream)
}

fn send_request(request: &str) -> Result<String, ActiveError> {
    let mut stream = connect()?;
    stream.write_all(request.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut line = String::new();
    let bytes = BufReader::new(stream)
        .take(MAX_REPLY_BYTES)
        .read_line(&mut line)?;
    if bytes == 0 {
        return Err(ActiveError::Io(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "niri IPC closed the connection",
        )));
    }
    Ok(line)
}

fn fetch_windows() -> Result<Vec<Window>, ActiveError> {
    parse_windows_reply(&send_request("\"Windows\"")?)
}

fn focus_window(id: u64) -> Result<(), ActiveError> {
    let request = format!("{{\"Action\":{{\"FocusWindow\":{{\"id\":{id}}}}}}}");
    parse_focus_reply(&send_request(&request)?)
}

fn parse_windows_reply(reply: &str) -> Result<Vec<Window>, ActiveError> {
    match serde_json::from_str(reply)? {
        Reply::Ok(Response::Windows(windows)) => Ok(windows),
        Reply::Err(error) => Err(ActiveError::Protocol(error)),
    }
}

fn parse_focus_reply(reply: &str) -> Result<(), ActiveError> {
    match serde_json::from_str(reply)? {
        FocusReply::Ok(FocusResponse::Handled) => Ok(()),
        FocusReply::Err(error) => Err(ActiveError::Protocol(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_window(
        id: u64,
        title: Option<&str>,
        app_id: Option<&str>,
        focus_timestamp: Option<(u64, u32)>,
    ) -> Window {
        Window {
            id,
            title: title.map(str::to_owned),
            app_id: app_id.map(str::to_owned),
            focus_timestamp: focus_timestamp.map(|(secs, nanos)| FocusTimestamp { secs, nanos }),
        }
    }

    #[test]
    fn parses_windows_reply_with_missing_and_unknown_fields() {
        let reply = r#"{"Ok":{"Windows":[{"id":2,"title":"Alice Editor","app_id":"active-alice","focus_timestamp":{"secs":10,"nanos":5},"unknown":true},{"id":3,"title":null,"app_id":null}]}}"#;
        let windows = parse_windows_reply(reply).unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, 2);
        assert!(windows[1].title.is_none());
        assert!(windows[1].app_id.is_none());

        let error = parse_windows_reply(r#"{"Err":"bad"}"#).unwrap_err();
        assert!(matches!(error, ActiveError::Protocol(message) if message == "bad"));
    }

    #[test]
    fn empty_query_orders_by_focus_timestamp_then_id() {
        let active = Active::from_windows(vec![
            make_window(1, Some("Old"), Some("app"), Some((10, 0))),
            make_window(2, Some("Newest"), Some("app"), Some((30, 0))),
            make_window(3, Some("Never"), None, None),
            make_window(4, Some("Tie"), None, Some((10, 0))),
        ]);

        let items = active.search("");
        let ids: Vec<_> = items.iter().map(|item| item.key.item.as_str()).collect();
        assert_eq!(ids, ["2", "1", "4", "3"]);
    }

    #[test]
    fn search_ranks_title_and_uses_fallbacks() {
        let active = Active::from_windows(vec![
            make_window(1, Some("Alice Editor"), Some("active-alice"), Some((10, 0))),
            make_window(2, None, Some("browser"), Some((20, 0))),
            make_window(3, None, None, None),
        ]);

        let items = active.search("alice");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Alice Editor");
        assert_eq!(items[0].description.as_deref(), Some("active-alice"));

        let browser = active.search("browser");
        assert_eq!(browser[0].title, "browser");

        let untitled = active.search("Window 3");
        assert_eq!(untitled[0].title, "Window 3");
    }

    #[test]
    fn activate_rejects_unknown_action_and_item() {
        let active = Active::from_windows(vec![make_window(1, Some("Alice"), None, None)]);

        let error = active
            .activate(&ItemId::new("1"), &ActionId::new("other"))
            .unwrap_err();
        assert!(matches!(error, ActionError::UnknownAction { .. }));

        let error = active
            .activate(&ItemId::new("999"), &ActionId::new("focus"))
            .unwrap_err();
        assert!(matches!(error, ActionError::UnknownItem { .. }));

        let error = active
            .activate(&ItemId::new("not-a-number"), &ActionId::new("focus"))
            .unwrap_err();
        assert!(matches!(error, ActionError::UnknownItem { .. }));
    }

    #[test]
    fn parses_handled_focus_reply() {
        assert!(parse_focus_reply(r#"{"Ok":"Handled"}"#).is_ok());

        let error = parse_focus_reply(r#"{"Err":"bad"}"#).unwrap_err();
        assert!(matches!(error, ActiveError::Protocol(message) if message == "bad"));
    }
}
