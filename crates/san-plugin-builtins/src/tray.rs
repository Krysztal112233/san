use std::{
    collections::{HashMap, HashSet},
    fs,
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use gio::{self, glib, prelude::*};
use parking_lot::{Condvar, Mutex};
use san_core::{
    ActionError, ActionId, ActionOutcome, ItemId, ItemKey, ListItem, MAX_RESULTS, Provider,
    ProviderId, ProviderManifest,
    search::{Candidate, Search},
};
use serde::Deserialize;
use thiserror::Error;
use tracing::{debug, warn};

use crate::niri::{self, NiriError};

const PROVIDER_ID: &str = "tray";
const ACTIVATE_ACTION: &str = "activate";
const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_INTERFACE: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PROPERTY: &str = "RegisteredStatusNotifierItems";
const DBUS_SERVICE: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const DBUS_INTERFACE: &str = "org.freedesktop.DBus";
const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";
const ITEM_INTERFACES: [&str; 2] = [
    "org.kde.StatusNotifierItem",
    "org.freedesktop.StatusNotifierItem",
];
const FALLBACK_ICON: &str = "application-x-executable";
const REFRESH_INTERVAL: Duration = Duration::from_millis(500);
const REFRESH_TIMEOUT_MS: i32 = 500;
const ACTIVATE_TIMEOUT_MS: i32 = 3_000;
const BRING_ATTEMPTS: usize = 20;
const BRING_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Error)]
enum TrayError {
    #[error("StatusNotifierWatcher is not available")]
    Unavailable,
    #[error("tray D-Bus error: {0}")]
    Dbus(#[from] glib::Error),
    #[error("malformed tray D-Bus reply")]
    Protocol,
    #[error("failed to activate tray item: {0}")]
    Activate(#[source] glib::Error),
}

#[derive(Clone, Debug)]
struct Registration {
    bus_name: String,
    object_path: String,
    key: String,
}

#[derive(Clone, Debug)]
struct TrayItem {
    key: String,
    bus_name: String,
    object_path: String,
    title: String,
    description: Option<String>,
    icon_name: String,
    search_text: String,
    owner_pid: Option<u32>,
    owner_cgroup: Option<String>,
}

impl TrayItem {
    fn as_list_item(&self) -> ListItem {
        ListItem {
            key: ItemKey {
                provider: ProviderId::new(PROVIDER_ID),
                item: ItemId::new(self.key.clone()),
            },
            title: self.title.clone(),
            description: self.description.clone(),
            icon: Some(gio::ThemedIcon::new(&self.icon_name).upcast()),
            action: ActionId::new(ACTIVATE_ACTION),
        }
    }
}

struct Snapshot {
    items: Vec<TrayItem>,
}

impl Snapshot {
    fn from_items(mut items: Vec<TrayItem>) -> Self {
        items.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.key.cmp(&b.key))
        });
        Self { items }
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

pub struct Tray {
    snapshot: SharedSnapshot,
    search: Search,
    _worker: Option<Worker>,
}

impl Tray {
    pub fn load() -> Self {
        let mut tray = Self::from_items(Vec::new());
        tray._worker = Worker::spawn(tray.snapshot.clone());
        tray
    }

    fn from_items(items: Vec<TrayItem>) -> Self {
        Self {
            snapshot: SharedSnapshot::new(Snapshot::from_items(items)),
            search: Search::new(),
            _worker: None,
        }
    }
}

impl Provider for Tray {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::new(PROVIDER_ID),
            name: "Tray".to_owned(),
            icon: gio::ThemedIcon::new("focus-legacy-systray-symbolic").upcast(),
        }
    }

    fn search(&self, query: &str) -> Vec<ListItem> {
        let snapshot = self.snapshot.current();
        if query.trim().is_empty() {
            return snapshot
                .items
                .iter()
                .take(MAX_RESULTS)
                .map(TrayItem::as_list_item)
                .collect();
        }

        let candidates: Vec<Candidate> = snapshot
            .items
            .iter()
            .map(|item| {
                Candidate::new(
                    item.key.clone(),
                    item.title.clone(),
                    item.search_text.clone(),
                )
            })
            .collect();
        self.search
            .search_top(query, candidates.iter(), MAX_RESULTS)
            .into_iter()
            .filter_map(|index| snapshot.items.get(index))
            .map(TrayItem::as_list_item)
            .collect()
    }

    fn activate(&self, item: &ItemId, action: &ActionId) -> Result<ActionOutcome, ActionError> {
        if action.as_str() != ACTIVATE_ACTION {
            return Err(ActionError::UnknownAction {
                item: item.as_str().to_owned(),
                action: action.as_str().to_owned(),
            });
        }

        let entry = self
            .snapshot
            .current()
            .items
            .iter()
            .find(|entry| entry.key == item.as_str())
            .cloned()
            .ok_or_else(|| ActionError::UnknownItem {
                item: item.as_str().to_owned(),
            })?;

        activate_item(&entry).map_err(ActionError::provider)?;
        spawn_bring_window(entry.owner_pid, entry.owner_cgroup);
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
            .name("san-tray-refresh".to_owned())
            .spawn(move || refresh_loop(shared, thread_stop));

        match handle {
            Ok(handle) => Some(Self {
                stop,
                handle: Some(handle),
            }),
            Err(error) => {
                warn!(error = %error, "failed to spawn tray refresh thread");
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
    let mut connection: Option<gio::DBusConnection> = None;
    let mut failing = false;
    loop {
        if connection.is_none() {
            match session_bus() {
                Ok(bus) => connection = Some(bus),
                Err(error) => {
                    if !failing {
                        debug!(error = %error, "tray session D-Bus unavailable");
                        failing = true;
                    }
                }
            }
        }

        if let Some(bus) = &connection {
            match fetch_items(bus) {
                Ok(items) => {
                    failing = false;
                    shared.replace(Snapshot::from_items(items));
                }
                Err(TrayError::Unavailable) => {
                    failing = false;
                    shared.replace(Snapshot::from_items(Vec::new()));
                }
                Err(error) => {
                    if !failing {
                        warn!(error = %error, "failed to refresh tray items");
                        failing = true;
                    }
                }
            }
            if bus.is_closed() {
                connection = None;
            }
        }

        let mut stopped = stop.0.lock();
        stop.1
            .wait_while_for(&mut stopped, |stopped| !*stopped, REFRESH_INTERVAL);
        if *stopped {
            break;
        }
    }
}

fn session_bus() -> Result<gio::DBusConnection, glib::Error> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
}

fn fetch_items(connection: &gio::DBusConnection) -> Result<Vec<TrayItem>, TrayError> {
    let watcher = get_property(
        connection,
        WATCHER_SERVICE,
        WATCHER_PATH,
        WATCHER_INTERFACE,
        WATCHER_PROPERTY,
    )
    .map_err(|error| match error {
        TrayError::Dbus(_) => TrayError::Unavailable,
        other => other,
    })?;
    let registrations = watcher.get::<Vec<String>>().ok_or(TrayError::Protocol)?;

    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for registration in registrations {
        let Some(registration) = parse_registration(&registration) else {
            continue;
        };
        if !seen.insert(registration.key.clone()) {
            continue;
        }
        match fetch_item(connection, &registration) {
            Ok(item) => items.push(item),
            Err(error) => debug!(
                bus_name = %registration.bus_name,
                error = %error,
                "skipping tray item"
            ),
        }
    }
    Ok(items)
}

fn parse_registration(value: &str) -> Option<Registration> {
    let (bus_name, path) = value.split_once('/')?;
    let bus_name = bus_name.trim();
    if bus_name.is_empty() || path.is_empty() {
        return None;
    }
    let object_path = format!("/{path}");
    let key = format!("{bus_name}{object_path}");
    Some(Registration {
        bus_name: bus_name.to_owned(),
        object_path,
        key,
    })
}

fn get_property(
    connection: &gio::DBusConnection,
    service: &str,
    path: &str,
    interface: &str,
    property: &str,
) -> Result<glib::Variant, TrayError> {
    let parameters = (interface, property).to_variant();
    let reply = connection
        .call_sync(
            Some(service),
            path,
            PROPERTIES_INTERFACE,
            "Get",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            REFRESH_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(TrayError::Dbus)?;
    reply
        .try_child_value(0)
        .and_then(|child| child.as_variant())
        .ok_or(TrayError::Protocol)
}

fn get_all_properties(
    connection: &gio::DBusConnection,
    service: &str,
    path: &str,
    interface: &str,
) -> Result<HashMap<String, glib::Variant>, TrayError> {
    let parameters = (interface,).to_variant();
    let reply = connection
        .call_sync(
            Some(service),
            path,
            PROPERTIES_INTERFACE,
            "GetAll",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            REFRESH_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .map_err(TrayError::Dbus)?;
    reply
        .try_child_value(0)
        .and_then(|child| child.get::<HashMap<String, glib::Variant>>())
        .ok_or(TrayError::Protocol)
}

fn fetch_item(
    connection: &gio::DBusConnection,
    registration: &Registration,
) -> Result<TrayItem, TrayError> {
    let properties = item_properties(connection, registration)?;
    let id = string_property(&properties, "Id");
    let title = string_property(&properties, "Title");
    let status = string_property(&properties, "Status");
    let category = string_property(&properties, "Category");
    let icon_name =
        string_property(&properties, "IconName").unwrap_or_else(|| FALLBACK_ICON.to_owned());
    let owner_pid = owner_pid(connection, &registration.bus_name);
    let owner_cgroup = owner_pid.and_then(process_cgroup);
    let app = owner_cgroup.as_deref().and_then(cgroup_app_name);

    let display_title = app
        .clone()
        .or(id.clone())
        .unwrap_or_else(|| registration.bus_name.clone());
    let description = tray_description(
        title.as_deref(),
        id.as_deref(),
        app.as_deref(),
        status.as_deref(),
    );
    let search_text = [
        display_title.as_str(),
        title.as_deref().unwrap_or_default(),
        id.as_deref().unwrap_or_default(),
        status.as_deref().unwrap_or_default(),
        category.as_deref().unwrap_or_default(),
        app.as_deref().unwrap_or_default(),
    ]
    .join(" ");

    Ok(TrayItem {
        key: registration.key.clone(),
        bus_name: registration.bus_name.clone(),
        object_path: registration.object_path.clone(),
        title: display_title,
        description,
        icon_name,
        search_text,
        owner_pid,
        owner_cgroup,
    })
}

fn item_properties(
    connection: &gio::DBusConnection,
    registration: &Registration,
) -> Result<HashMap<String, glib::Variant>, TrayError> {
    let mut last_error = None;
    for interface in ITEM_INTERFACES {
        match get_all_properties(
            connection,
            &registration.bus_name,
            &registration.object_path,
            interface,
        ) {
            Ok(properties) => return Ok(properties),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or(TrayError::Protocol))
}

fn string_property(properties: &HashMap<String, glib::Variant>, name: &str) -> Option<String> {
    properties
        .get(name)
        .and_then(|value| value.get::<String>())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn owner_pid(connection: &gio::DBusConnection, bus_name: &str) -> Option<u32> {
    let parameters = (bus_name,).to_variant();
    connection
        .call_sync(
            Some(DBUS_SERVICE),
            DBUS_PATH,
            DBUS_INTERFACE,
            "GetConnectionUnixProcessID",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            REFRESH_TIMEOUT_MS,
            gio::Cancellable::NONE,
        )
        .ok()
        .and_then(|reply| reply.try_child_value(0))
        .and_then(|child| child.get::<u32>())
}

fn process_cgroup(pid: u32) -> Option<String> {
    let content = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    content
        .lines()
        .next()
        .and_then(|line| line.splitn(3, ':').nth(2))
        .map(str::trim)
        .filter(|cgroup| !cgroup.is_empty())
        .map(str::to_owned)
}

fn cgroup_app_name(cgroup: &str) -> Option<String> {
    let unit = cgroup.rsplit('/').next()?;
    if let Some(rest) = unit.strip_prefix("app-flatpak-") {
        let rest = rest.strip_suffix(".scope")?;
        let app = match rest.rsplit_once('-') {
            Some((prefix, suffix))
                if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) =>
            {
                prefix
            }
            _ => rest,
        };
        return (!app.is_empty()).then(|| app.to_owned());
    }

    let rest = unit.strip_prefix("app-")?;
    let app = if let Some(app) = rest.strip_suffix("@autostart.service") {
        app
    } else {
        rest.strip_suffix(".service")?
    };
    (!app.is_empty()).then(|| app.to_owned())
}

fn tray_description(
    title: Option<&str>,
    id: Option<&str>,
    app: Option<&str>,
    status: Option<&str>,
) -> Option<String> {
    let title = title.filter(|title| Some(*title) != id && Some(*title) != app);
    let status = status.filter(|status| *status != "Active");
    match (title, status) {
        (Some(title), Some(status)) => Some(format!("{title} · {status}")),
        (Some(title), None) => Some(title.to_owned()),
        (None, Some(status)) => Some(status.to_owned()),
        (None, None) => None,
    }
}

fn activate_item(item: &TrayItem) -> Result<(), TrayError> {
    let connection = session_bus().map_err(TrayError::Activate)?;
    let parameters = (0i32, 0i32).to_variant();
    let mut last_error = None;
    for interface in ITEM_INTERFACES {
        match connection.call_sync(
            Some(&item.bus_name),
            &item.object_path,
            interface,
            "Activate",
            Some(&parameters),
            None,
            gio::DBusCallFlags::NONE,
            ACTIVATE_TIMEOUT_MS,
            gio::Cancellable::NONE,
        ) {
            Ok(_) => return Ok(()),
            Err(error) => last_error = Some(error),
        }
    }
    Err(TrayError::Activate(last_error.expect(
        "at least one StatusNotifierItem interface is checked",
    )))
}

fn spawn_bring_window(owner_pid: Option<u32>, owner_cgroup: Option<String>) {
    if owner_pid.is_none() && owner_cgroup.is_none() {
        return;
    }
    let spawned = thread::Builder::new()
        .name("san-tray-bring".to_owned())
        .spawn(move || {
            if let Err(error) = bring_window(owner_pid, owner_cgroup.as_deref()) {
                debug!(error = %error, "failed to bring tray application window");
            }
        });
    if let Err(error) = spawned {
        warn!(error = %error, "failed to spawn tray window bring thread");
    }
}

#[derive(Debug, Error)]
enum BringError {
    #[error(transparent)]
    Niri(#[from] NiriError),
    #[error("invalid niri IPC reply: {0}")]
    Json(#[from] serde_json::Error),
    #[error("niri rejected request: {0}")]
    Protocol(String),
}

#[derive(Clone, Debug, Deserialize)]
struct NiriWindow {
    id: u64,
    #[serde(default)]
    workspace_id: Option<u64>,
    #[serde(default)]
    pid: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct NiriWorkspace {
    id: u64,
    #[serde(default)]
    is_focused: bool,
}

#[derive(Debug, Deserialize)]
enum Reply {
    Ok(Response),
    Err(String),
}

#[derive(Debug, Deserialize)]
enum Response {
    Windows(Vec<NiriWindow>),
    Workspaces(Vec<NiriWorkspace>),
}

fn bring_window(owner_pid: Option<u32>, owner_cgroup: Option<&str>) -> Result<(), BringError> {
    let mut matches = Vec::new();
    for _ in 0..BRING_ATTEMPTS {
        thread::sleep(BRING_INTERVAL);
        matches = matching_windows(owner_pid, owner_cgroup)?;
        if !matches.is_empty() {
            break;
        }
    }
    if matches.is_empty() {
        return Ok(());
    }

    let Some(focused_workspace) = focused_workspace_id()? else {
        return Ok(());
    };
    let target = matches
        .iter()
        .find(|window| window.workspace_id == Some(focused_workspace))
        .or_else(|| matches.first())
        .expect("matches is non-empty");
    if target.workspace_id != Some(focused_workspace) {
        let _ = move_window_to_workspace(target.id, focused_workspace);
    }
    focus_window(target.id)?;
    Ok(())
}

fn niri_windows() -> Result<Vec<NiriWindow>, BringError> {
    parse_windows_reply(&niri::send_request("\"Windows\"")?)
}

fn focused_workspace_id() -> Result<Option<u64>, BringError> {
    let workspaces = parse_workspaces_reply(&niri::send_request("\"Workspaces\"")?)?;
    Ok(workspaces
        .into_iter()
        .find(|workspace| workspace.is_focused)
        .map(|workspace| workspace.id))
}

fn matching_windows(
    owner_pid: Option<u32>,
    owner_cgroup: Option<&str>,
) -> Result<Vec<NiriWindow>, BringError> {
    let windows = niri_windows()?;
    Ok(windows
        .into_iter()
        .filter(|window| {
            owner_pid.is_some_and(|pid| window.pid == Some(pid))
                || owner_cgroup.is_some_and(|cgroup| {
                    window
                        .pid
                        .and_then(process_cgroup)
                        .as_deref()
                        .is_some_and(|window_cgroup| window_cgroup == cgroup)
                })
        })
        .collect())
}

fn move_window_to_workspace(window_id: u64, workspace_id: u64) -> Result<(), BringError> {
    let request = format!(
        "{{\"Action\":{{\"MoveWindowToWorkspace\":{{\"window_id\":{window_id},\"reference\":{{\"Id\":{workspace_id}}},\"focus\":true}}}}}}"
    );
    parse_action_reply(&niri::send_request(&request)?)
}

fn focus_window(id: u64) -> Result<(), BringError> {
    let request = format!("{{\"Action\":{{\"FocusWindow\":{{\"id\":{id}}}}}}}");
    parse_action_reply(&niri::send_request(&request)?)
}

fn parse_windows_reply(reply: &str) -> Result<Vec<NiriWindow>, BringError> {
    match serde_json::from_str(reply)? {
        Reply::Ok(Response::Windows(windows)) => Ok(windows),
        Reply::Ok(Response::Workspaces(_)) => Err(BringError::Protocol(
            "expected niri windows reply".to_owned(),
        )),
        Reply::Err(error) => Err(BringError::Protocol(error)),
    }
}

fn parse_workspaces_reply(reply: &str) -> Result<Vec<NiriWorkspace>, BringError> {
    match serde_json::from_str(reply)? {
        Reply::Ok(Response::Workspaces(workspaces)) => Ok(workspaces),
        Reply::Ok(Response::Windows(_)) => Err(BringError::Protocol(
            "expected niri workspaces reply".to_owned(),
        )),
        Reply::Err(error) => Err(BringError::Protocol(error)),
    }
}

fn parse_action_reply(reply: &str) -> Result<(), BringError> {
    #[derive(Debug, Deserialize)]
    enum ActionReply {
        Ok(ActionResponse),
        Err(String),
    }

    #[derive(Debug, Deserialize)]
    enum ActionResponse {
        Handled,
    }

    match serde_json::from_str(reply)? {
        ActionReply::Ok(ActionResponse::Handled) => Ok(()),
        ActionReply::Err(error) => Err(BringError::Protocol(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_item(key: &str, title: &str, search_text: &str) -> TrayItem {
        TrayItem {
            key: key.to_owned(),
            bus_name: ":1.42".to_owned(),
            object_path: "/StatusNotifierItem".to_owned(),
            title: title.to_owned(),
            description: None,
            icon_name: FALLBACK_ICON.to_owned(),
            search_text: search_text.to_owned(),
            owner_pid: None,
            owner_cgroup: None,
        }
    }

    #[test]
    fn parses_registrations_with_service_and_object_path() {
        let registration = parse_registration(":1.42/StatusNotifierItem").unwrap();
        assert_eq!(registration.bus_name, ":1.42");
        assert_eq!(registration.object_path, "/StatusNotifierItem");
        assert_eq!(registration.key, ":1.42/StatusNotifierItem");

        let nested =
            parse_registration("org.example.App/org/ayatana/NotificationItem/app").unwrap();
        assert_eq!(nested.bus_name, "org.example.App");
        assert_eq!(nested.object_path, "/org/ayatana/NotificationItem/app");

        assert!(parse_registration("missing-slash").is_none());
        assert!(parse_registration("/StatusNotifierItem").is_none());
        assert!(parse_registration(":1.42/").is_none());
    }

    #[test]
    fn resolves_application_names_from_cgroups() {
        assert_eq!(
            cgroup_app_name("/user.slice/app-flatpak-org.telegram.desktop-1234.scope").as_deref(),
            Some("org.telegram.desktop")
        );
        assert_eq!(
            cgroup_app_name("/user.slice/app-blueman@autostart.service").as_deref(),
            Some("blueman")
        );
        assert_eq!(
            cgroup_app_name("/user.slice/app-org.example.App.service").as_deref(),
            Some("org.example.App")
        );
        assert!(cgroup_app_name("/user.slice/session.slice").is_none());
    }

    #[test]
    fn formats_descriptions_without_redundant_fields() {
        assert_eq!(
            tray_description(
                Some("Mock Tray"),
                Some("mock"),
                Some("mock-app"),
                Some("Active")
            ),
            Some("Mock Tray".to_owned())
        );
        assert_eq!(
            tray_description(Some("mock"), Some("mock"), Some("mock"), Some("Passive")),
            Some("Passive".to_owned())
        );
        assert_eq!(
            tray_description(Some("Title"), Some("mock"), None, Some("NeedsAttention")),
            Some("Title · NeedsAttention".to_owned())
        );
        assert_eq!(
            tray_description(Some("mock"), Some("mock"), Some("mock"), Some("Active")),
            None
        );
    }

    #[test]
    fn empty_query_lists_items_matching_tray_order() {
        let tray = Tray::from_items(vec![
            test_item(":1.2/b", "Zeta", "Zeta"),
            test_item(":1.1/a", "alpha", "alpha"),
            test_item(":1.3/c", "Beta", "Beta"),
        ]);

        let items = tray.search("");
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["alpha", "Beta", "Zeta"]);
    }

    #[test]
    fn search_ranks_titles_and_fallbacks() {
        let tray = Tray::from_items(vec![
            test_item(
                ":1.1/a",
                "Telegram",
                "Telegram Telegram telegram-id Active Communications org.telegram.desktop",
            ),
            test_item(
                ":1.2/b",
                "mock-app",
                "mock-app Mock Tray Item mock-app NeedsAttention ApplicationStatus",
            ),
        ]);

        let telegram = tray.search("telegram");
        assert_eq!(telegram.len(), 1);
        assert_eq!(telegram[0].title, "Telegram");
        assert_eq!(telegram[0].key.item.as_str(), ":1.1/a");

        let by_status = tray.search("NeedsAttention");
        assert_eq!(by_status.len(), 1);
        assert_eq!(by_status[0].title, "mock-app");
    }

    #[test]
    fn activate_rejects_unknown_action_and_item() {
        let tray = Tray::from_items(vec![test_item(":1.1/a", "Tray Item", "Tray Item")]);

        let error = tray
            .activate(&ItemId::new(":1.1/a"), &ActionId::new("other"))
            .unwrap_err();
        assert!(matches!(error, ActionError::UnknownAction { .. }));

        let error = tray
            .activate(&ItemId::new(":9.9/missing"), &ActionId::new("activate"))
            .unwrap_err();
        assert!(matches!(error, ActionError::UnknownItem { .. }));
    }

    #[test]
    fn parses_niri_replies_for_bring_window() {
        let windows = parse_windows_reply(
            r#"{"Ok":{"Windows":[{"id":7,"workspace_id":2,"pid":1234},{"id":8,"workspace_id":null,"pid":null}]}}"#,
        )
        .unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, 7);
        assert_eq!(windows[0].workspace_id, Some(2));
        assert_eq!(windows[0].pid, Some(1234));
        assert!(windows[1].workspace_id.is_none());

        let workspaces = parse_workspaces_reply(
            r#"{"Ok":{"Workspaces":[{"id":1,"is_focused":false},{"id":2,"is_focused":true}]}}"#,
        )
        .unwrap();
        assert_eq!(workspaces.len(), 2);
        assert!(workspaces[1].is_focused);

        assert!(parse_action_reply(r#"{"Ok":"Handled"}"#).is_ok());
        assert!(matches!(
            parse_action_reply(r#"{"Err":"bad"}"#).unwrap_err(),
            BringError::Protocol(message) if message == "bad"
        ));
    }
}
