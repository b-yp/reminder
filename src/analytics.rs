//! Aptabase 官方数据统计：单工作线程 + 复用连接池 + 批量上报 + 退出落盘下一次启动补发。
//!
//! - 通过 `Transport` trait 抽象发送层：生产环境使用复用 TLS/keep-alive 的 `HttpTransport`，
//!   单元测试注入内存 Mock，覆盖跨天去重、并发保护、指数退避与计数聚合等核心逻辑。
//! - 所有常规事件通过 `mpsc` 队列交给常驻后台工作线程批量发送（`POST /api/v0/events`）。
//! - 退出事件写入本地临时文件（毫秒级完成），不在 `on_app_quit` 上阻塞网络 I/O，下次启动时随首包补发。
//! - 离线时对每日心跳采用指数退避（5m → 10m → 20m → 40m → 60m），避免每分钟无效唤醒网络。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

/// Aptabase 官方项目 App Key（US 区域）
#[cfg(not(test))]
const APP_KEY: &str = "A-US-8721906327";
/// 对应 `A-US-*` 的官方批量接入端点（单批最多 25 条）
#[cfg(not(test))]
const EVENTS_ENDPOINT: &str = "https://us.aptabase.com/api/v0/events";
const MAX_BATCH_SIZE: usize = 25;
const SDK_VERSION: &str = concat!("reminder-aptabase@", env!("CARGO_PKG_VERSION"));

#[cfg(not(test))]
const NETWORK_TIMEOUT: Duration = Duration::from_secs(10);
/// 离线心跳初始退避（5 分钟），上限 1 小时
const HEARTBEAT_BASE_BACKOFF_SECS: u64 = 300;
const HEARTBEAT_MAX_BACKOFF_SECS: u64 = 3600;

/// 事件发送传输层抽象（便于生产复用连接池、测试注入 Mock）。
trait Transport: Send + Sync + 'static {
    fn send_batch(&self, events: &[EventPayload]) -> Result<(), String>;
}

#[cfg(not(test))]
struct HttpTransport {
    agent: OnceLock<ureq::Agent>,
}

#[cfg(not(test))]
impl HttpTransport {
    fn new() -> Self {
        Self {
            agent: OnceLock::new(),
        }
    }

    fn agent(&self) -> &ureq::Agent {
        self.agent.get_or_init(|| {
            let mut builder = ureq::Agent::config_builder()
                .timeout_connect(Some(NETWORK_TIMEOUT))
                .timeout_resolve(Some(NETWORK_TIMEOUT))
                .timeout_recv_response(Some(NETWORK_TIMEOUT))
                .timeout_per_read(Some(NETWORK_TIMEOUT))
                .http_status_as_error(false)
                .tls_config(
                    ureq::tls::TlsConfig::builder()
                        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                        .build(),
                );
            if let Some(proxy) = ureq::Proxy::try_from_env() {
                builder = builder.proxy(Some(proxy));
            }
            builder.build().into()
        })
    }
}

#[cfg(not(test))]
impl Transport for HttpTransport {
    fn send_batch(&self, events: &[EventPayload]) -> Result<(), String> {
        let body = serde_json::to_string(events).map_err(|e| format!("序列化失败：{e}"))?;
        let response = self
            .agent()
            .post(EVENTS_ENDPOINT)
            .header("User-Agent", concat!("reminder/", env!("CARGO_PKG_VERSION")))
            .header("Content-Type", "application/json")
            .header("App-Key", APP_KEY)
            .send(body.as_bytes())
            .map_err(|e| format!("请求失败：{e}"))?;

        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status}"));
        }
        Ok(())
    }
}

#[cfg(test)]
struct NoopTransport;

#[cfg(test)]
impl Transport for NoopTransport {
    fn send_batch(&self, _events: &[EventPayload]) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum PropValue {
    Str(String),
    Num(u64),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemProps {
    is_debug: bool,
    os_name: String,
    os_version: String,
    locale: String,
    app_version: String,
    sdk_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventPayload {
    timestamp: String,
    session_id: String,
    event_name: String,
    system_props: SystemProps,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    props: BTreeMap<String, PropValue>,
}

enum DayAck {
    None,
    Started(i64),
    Heartbeat(i64),
}

struct WorkerMsg {
    payload: EventPayload,
    ack: DayAck,
    flush_pending_exit: bool,
}

/// 应用启动时的配置与状态快照（用于 `app_started` 一次性上报，不额外增加请求）。
pub struct StartupSnapshot {
    pub today_day: i64,
    pub items_count: usize,
    pub is_mini: bool,
    pub autostart: bool,
    pub theme_mode: &'static str,
    pub hotkey_enabled: bool,
}

/// 统计客户端实例：封装会话状态、原子计数器与后台批量工作线程。
struct AnalyticsClient {
    transport: Arc<dyn Transport>,
    session_id: String,
    started_at: Instant,
    app_version: OnceLock<String>,
    pending_exit_path: Option<PathBuf>,
    pending_exit_lock: Mutex<()>,
    ignore_debug_guard: bool,

    enabled: AtomicBool,
    last_reported_day: AtomicI64,
    heartbeat_attempt_day: AtomicI64,
    heartbeat_fail_streak: AtomicU32,
    heartbeat_next_retry_unix: AtomicU64,
    heartbeat_in_flight: AtomicBool,

    total_ticks: AtomicU64,
    visible_ticks: AtomicU64,
    mini_ticks: AtomicU64,
    triggered_count: AtomicU64,
    due_popup_visibility_pending: AtomicBool,

    worker: OnceLock<Sender<WorkerMsg>>,
}

impl AnalyticsClient {
    fn new(
        transport: Arc<dyn Transport>,
        pending_exit_path: Option<PathBuf>,
        ignore_debug_guard: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            transport,
            session_id: generate_session_id(),
            started_at: Instant::now(),
            app_version: OnceLock::new(),
            pending_exit_path,
            pending_exit_lock: Mutex::new(()),
            ignore_debug_guard,
            enabled: AtomicBool::new(true),
            last_reported_day: AtomicI64::new(i64::MIN),
            heartbeat_attempt_day: AtomicI64::new(i64::MIN),
            heartbeat_fail_streak: AtomicU32::new(0),
            heartbeat_next_retry_unix: AtomicU64::new(0),
            heartbeat_in_flight: AtomicBool::new(false),
            total_ticks: AtomicU64::new(0),
            visible_ticks: AtomicU64::new(0),
            mini_ticks: AtomicU64::new(0),
            triggered_count: AtomicU64::new(0),
            due_popup_visibility_pending: AtomicBool::new(false),
            worker: OnceLock::new(),
        })
    }

    fn init(&self, app_version: &str) {
        let version = if app_version.is_empty() {
            env!("CARGO_PKG_VERSION").to_owned()
        } else {
            app_version.to_owned()
        };
        let _ = self.app_version.set(version);
    }

    fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
        if !enabled {
            let _guard = self.pending_exit_lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref path) = self.pending_exit_path {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn is_enabled(&self) -> bool {
        if !self.enabled.load(Ordering::Acquire) {
            return false;
        }
        if !self.ignore_debug_guard && cfg!(debug_assertions) {
            return std::env::var_os("REMINDER_ANALYTICS_IN_DEBUG").is_some_and(|v| v == "1");
        }
        true
    }

    fn record_triggered(&self) {
        if self.is_enabled() {
            self.triggered_count.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn mark_due_popup_visibility(&self) {
        self.due_popup_visibility_pending
            .store(true, Ordering::Release);
    }

    fn take_visibility_reason(&self) -> &'static str {
        if self
            .due_popup_visibility_pending
            .swap(false, Ordering::AcqRel)
        {
            "due_popup"
        } else {
            "user"
        }
    }

    fn record_tick(&self, is_visible: bool, is_mini: bool) {
        if !self.is_enabled() {
            return;
        }
        self.total_ticks.fetch_add(1, Ordering::Relaxed);
        if is_visible {
            self.visible_ticks.fetch_add(1, Ordering::Relaxed);
        }
        if is_mini {
            self.mini_ticks.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn track_started(self: &Arc<Self>, snapshot: StartupSnapshot) {
        if !self.is_enabled() {
            return;
        }
        let mut props = BTreeMap::new();
        props.insert(
            "items_count".to_owned(),
            PropValue::Num(snapshot.items_count as u64),
        );
        props.insert(
            "window_mode".to_owned(),
            PropValue::Str(window_mode_label(snapshot.is_mini).to_owned()),
        );
        props.insert(
            "autostart".to_owned(),
            PropValue::Str(bool_str(snapshot.autostart).to_owned()),
        );
        props.insert(
            "theme_mode".to_owned(),
            PropValue::Str(snapshot.theme_mode.to_owned()),
        );
        props.insert(
            "hotkey_enabled".to_owned(),
            PropValue::Str(bool_str(snapshot.hotkey_enabled).to_owned()),
        );

        let _ = self.worker_sender().send(WorkerMsg {
            payload: self.build_payload("app_started", props),
            ack: DayAck::Started(snapshot.today_day),
            flush_pending_exit: true,
        });
    }

    fn maybe_track_heartbeat(
        self: &Arc<Self>,
        today_day: i64,
        items_count: usize,
        is_visible: bool,
        is_mini: bool,
        now_unix: u64,
    ) {
        if !self.is_enabled() {
            return;
        }
        if self.last_reported_day.load(Ordering::Relaxed) == today_day {
            return;
        }
        if self
            .heartbeat_attempt_day
            .swap(today_day, Ordering::Relaxed)
            != today_day
        {
            self.heartbeat_fail_streak.store(0, Ordering::Relaxed);
            self.heartbeat_next_retry_unix.store(0, Ordering::Relaxed);
        }
        if now_unix < self.heartbeat_next_retry_unix.load(Ordering::Relaxed) {
            return;
        }
        if self
            .heartbeat_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let uptime_secs = self.started_at.elapsed().as_secs();
        let triggered_count = self.triggered_count.swap(0, Ordering::Relaxed);
        let mut props = BTreeMap::new();
        props.insert("uptime_secs".to_owned(), PropValue::Num(uptime_secs));
        props.insert("items_count".to_owned(), PropValue::Num(items_count as u64));
        props.insert("triggered_count".to_owned(), PropValue::Num(triggered_count));
        self.insert_window_props(&mut props, is_visible, is_mini);

        if self
            .worker_sender()
            .send(WorkerMsg {
                payload: self.build_payload("app_heartbeat", props),
                ack: DayAck::Heartbeat(today_day),
                flush_pending_exit: false,
            })
            .is_err()
        {
            self.heartbeat_in_flight.store(false, Ordering::Release);
        }
    }

    fn enqueue_event(self: &Arc<Self>, event_name: &'static str, props: BTreeMap<String, PropValue>) {
        if !self.is_enabled() {
            return;
        }
        let _ = self.worker_sender().send(WorkerMsg {
            payload: self.build_payload(event_name, props),
            ack: DayAck::None,
            flush_pending_exit: false,
        });
    }

    fn track_exited(&self, items_count: usize, is_visible: bool, is_mini: bool) {
        if !self.is_enabled() {
            return;
        }
        let duration_secs = self.started_at.elapsed().as_secs();
        let triggered_count = self.triggered_count.swap(0, Ordering::Relaxed);
        let mut props = BTreeMap::new();
        props.insert("duration_secs".to_owned(), PropValue::Num(duration_secs));
        props.insert("items_count".to_owned(), PropValue::Num(items_count as u64));
        props.insert("triggered_count".to_owned(), PropValue::Num(triggered_count));
        self.insert_window_props(&mut props, is_visible, is_mini);

        let payload = self.build_payload("app_exited", props);
        if let Err(err) = self.save_pending_exit(&payload) {
            eprintln!("[analytics] 保存待补发退出事件失败：{err}");
        }
    }

    fn build_payload(&self, event_name: &str, props: BTreeMap<String, PropValue>) -> EventPayload {
        let app_version = self
            .app_version
            .get()
            .map(String::as_str)
            .unwrap_or(env!("CARGO_PKG_VERSION"));
        EventPayload {
            timestamp: utc_timestamp_now(),
            session_id: self.session_id.clone(),
            event_name: event_name.to_owned(),
            system_props: SystemProps {
                is_debug: cfg!(debug_assertions),
                os_name: os_name().to_owned(),
                os_version: os_version().to_owned(),
                locale: locale().to_owned(),
                app_version: app_version.to_owned(),
                sdk_version: SDK_VERSION.to_owned(),
            },
            props,
        }
    }

    fn insert_window_props(
        &self,
        props: &mut BTreeMap<String, PropValue>,
        is_visible: bool,
        is_mini: bool,
    ) {
        let total = self.total_ticks.load(Ordering::Relaxed);
        let visible = self.visible_ticks.load(Ordering::Relaxed);
        let mini = self.mini_ticks.load(Ordering::Relaxed);

        props.insert(
            "window_visible".to_owned(),
            PropValue::Str(bool_str(is_visible).to_owned()),
        );
        props.insert(
            "window_mode".to_owned(),
            PropValue::Str(window_mode_label(is_mini).to_owned()),
        );
        props.insert("visible_pct".to_owned(), PropValue::Num(percent(visible, total)));
        props.insert("mini_mode_pct".to_owned(), PropValue::Num(percent(mini, total)));
    }

    fn worker_sender(self: &Arc<Self>) -> &Sender<WorkerMsg> {
        self.worker.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<WorkerMsg>();
            let client = Arc::clone(self);
            let _ = std::thread::Builder::new()
                .name("reminder-analytics".to_owned())
                .spawn(move || {
                    while let Ok(first) = rx.recv() {
                        let mut batch = Vec::with_capacity(MAX_BATCH_SIZE);
                        let mut acks = Vec::new();
                        if first.flush_pending_exit
                            && client.is_enabled()
                            && let Some(pending_exit) = client.take_pending_exit()
                        {
                            batch.push(pending_exit);
                        }
                        push_msg(&mut batch, &mut acks, first);
                        while batch.len() < MAX_BATCH_SIZE {
                            let Ok(next) = rx.try_recv() else {
                                break;
                            };
                            push_msg(&mut batch, &mut acks, next);
                        }

                        if !client.is_enabled() {
                            client.reset_skipped_acks(&acks);
                            continue;
                        }

                        let result = client.transport.send_batch(&batch);
                        if let Err(ref err) = result {
                            eprintln!("[analytics] 批量上报失败（{} 条）：{err}", batch.len());
                        }
                        client.handle_acks(&acks, result.is_ok(), unix_secs_now());
                    }
                });
            tx
        })
    }

    fn handle_acks(&self, acks: &[DayAck], succeeded: bool, now_unix: u64) {
        for ack in acks {
            match *ack {
                DayAck::None => {}
                DayAck::Started(day) => {
                    if succeeded {
                        self.last_reported_day.store(day, Ordering::Relaxed);
                    }
                }
                DayAck::Heartbeat(day) => {
                    if succeeded {
                        self.last_reported_day.store(day, Ordering::Relaxed);
                        self.heartbeat_fail_streak.store(0, Ordering::Relaxed);
                        self.heartbeat_next_retry_unix.store(0, Ordering::Relaxed);
                    } else {
                        let streak = self.heartbeat_fail_streak.fetch_add(1, Ordering::Relaxed) + 1;
                        let shift = streak.saturating_sub(1).min(4);
                        let backoff = (HEARTBEAT_BASE_BACKOFF_SECS << shift)
                            .min(HEARTBEAT_MAX_BACKOFF_SECS);
                        self.heartbeat_next_retry_unix
                            .store(now_unix + backoff, Ordering::Relaxed);
                    }
                    self.heartbeat_in_flight.store(false, Ordering::Release);
                }
            }
        }
    }

    fn reset_skipped_acks(&self, acks: &[DayAck]) {
        for ack in acks {
            if matches!(ack, DayAck::Heartbeat(_)) {
                self.heartbeat_in_flight.store(false, Ordering::Release);
            }
        }
    }

    fn save_pending_exit(&self, payload: &EventPayload) -> Result<(), String> {
        let _guard = self.pending_exit_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !self.is_enabled() {
            return Ok(());
        }
        let Some(ref path) = self.pending_exit_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    fn take_pending_exit(&self) -> Option<EventPayload> {
        let _guard = self.pending_exit_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !self.is_enabled() {
            return None;
        }
        let path = self.pending_exit_path.as_ref()?;
        let raw = std::fs::read_to_string(path).ok()?;
        let _ = std::fs::remove_file(path);
        serde_json::from_str::<EventPayload>(&raw).ok()
    }
}

fn push_msg(batch: &mut Vec<EventPayload>, acks: &mut Vec<DayAck>, msg: WorkerMsg) {
    batch.push(msg.payload);
    if !matches!(msg.ack, DayAck::None) {
        acks.push(msg.ack);
    }
}

static DEFAULT_CLIENT: OnceLock<Arc<AnalyticsClient>> = OnceLock::new();

fn default_client() -> &'static Arc<AnalyticsClient> {
    DEFAULT_CLIENT.get_or_init(|| {
        #[cfg(test)]
        {
            AnalyticsClient::new(Arc::new(NoopTransport), None, false)
        }
        #[cfg(not(test))]
        {
            AnalyticsClient::new(Arc::new(HttpTransport::new()), default_pending_exit_path(), false)
        }
    })
}

#[cfg(not(test))]
fn default_pending_exit_path() -> Option<PathBuf> {
    crate::storage::get_storage_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|dir| dir.join("pending_analytics_exit.json"))
}

/// 初始化统计会话（记录启动时刻与会话 ID）。重复调用安全，仅首次生效。
pub fn init(app_version: &str) {
    default_client().init(app_version);
}

/// 设置匿名统计开关；关闭时立即清除待补发的退出事件文件。
pub fn set_enabled(enabled: bool) {
    default_client().set_enabled(enabled);
}

/// 记录一次提醒到期触发（仅累加内存计数器，随心跳或退出聚合上报）。
pub fn record_triggered() {
    default_client().record_triggered();
}

/// 标记即将发生的窗口显隐切换是由到期自动弹窗引起的。
pub fn mark_due_popup_visibility() {
    default_client().mark_due_popup_visibility();
}

/// 消费一次到期弹窗引起的显隐切换标记，返回 `"due_popup"` 或 `"user"`。
pub fn take_visibility_reason() -> &'static str {
    default_client().take_visibility_reason()
}

/// 记录每秒窗口状态快照，用于计算展示时长占比与迷你形态占比（纯原子计数，无锁无分配）。
pub fn record_tick(is_visible: bool, is_mini: bool) {
    default_client().record_tick(is_visible, is_mini);
}

/// 上报应用启动事件（同时由后台工作线程补发上次退出遗留事件）。
pub fn track_started(snapshot: StartupSnapshot) {
    default_client().track_started(snapshot);
}

/// 跨天（或休眠唤醒进入新的一天、离线恢复后）补发一次日活心跳；
/// 离线失败时按 5m → 10m → 20m → 40m → 60m 指数退避，每天成功一次后不再发送。
pub fn maybe_track_heartbeat(
    today_day: i64,
    items_count: usize,
    is_visible: bool,
    is_mini: bool,
) {
    default_client().maybe_track_heartbeat(
        today_day,
        items_count,
        is_visible,
        is_mini,
        unix_secs_now(),
    );
}

/// 上报用户主动切换默认窗口 / 迷你胶囊形态。
pub fn track_window_mode_changed(to_mini: bool) {
    let mut props = BTreeMap::new();
    props.insert(
        "to".to_owned(),
        PropValue::Str(window_mode_label(to_mini).to_owned()),
    );
    default_client().enqueue_event("window_mode_changed", props);
}

/// 上报窗口显示 / 隐藏状态切换（区分用户主动操作 `user` 与到期自动弹窗 `due_popup`）。
pub fn track_window_visibility_changed(visible: bool, reason: &'static str) {
    let mut props = BTreeMap::new();
    props.insert(
        "to".to_owned(),
        PropValue::Str(if visible { "shown" } else { "hidden" }.to_owned()),
    );
    props.insert("reason".to_owned(), PropValue::Str(reason.to_owned()));
    default_client().enqueue_event("window_visibility_changed", props);
}

/// 上报用户从推荐预设添加提醒事件。
pub fn track_preset_reminder_added(
    preset_name: &str,
    kind: &'static str,
    icon: &str,
    items_count: usize,
) {
    let mut props = BTreeMap::new();
    props.insert("preset".to_owned(), PropValue::Str(preset_name.to_owned()));
    props.insert("kind".to_owned(), PropValue::Str(kind.to_owned()));
    props.insert("icon".to_owned(), PropValue::Str(icon.to_owned()));
    props.insert("items_count".to_owned(), PropValue::Num(items_count as u64));
    default_client().enqueue_event("preset_reminder_added", props);
}

/// 上报用户创建自定义提醒事件（不上传用户输入的提醒标题文本）。
pub fn track_custom_reminder_created(
    kind: &'static str,
    icon: &str,
    interval_mins: Option<u32>,
    daily_hour: Option<u8>,
    items_count: usize,
) {
    let mut props = BTreeMap::new();
    props.insert("kind".to_owned(), PropValue::Str(kind.to_owned()));
    props.insert("icon".to_owned(), PropValue::Str(icon.to_owned()));
    if let Some(mins) = interval_mins {
        props.insert("interval_mins".to_owned(), PropValue::Num(u64::from(mins)));
    }
    if let Some(hour) = daily_hour {
        props.insert("daily_hour".to_owned(), PropValue::Num(u64::from(hour)));
    }
    props.insert("items_count".to_owned(), PropValue::Num(items_count as u64));
    default_client().enqueue_event("custom_reminder_created", props);
}

/// 上报用户完成打卡事件。
pub fn track_reminder_checked_in(
    kind: &'static str,
    icon: &str,
    was_expired: bool,
    surface: &'static str,
) {
    let mut props = BTreeMap::new();
    props.insert("kind".to_owned(), PropValue::Str(kind.to_owned()));
    props.insert("icon".to_owned(), PropValue::Str(icon.to_owned()));
    props.insert(
        "was_expired".to_owned(),
        PropValue::Str(bool_str(was_expired).to_owned()),
    );
    props.insert("surface".to_owned(), PropValue::Str(surface.to_owned()));
    default_client().enqueue_event("reminder_checked_in", props);
}

/// 上报用户延后提醒事件。
pub fn track_reminder_snoozed(kind: &'static str, icon: &str, snooze_mins: u32) {
    let mut props = BTreeMap::new();
    props.insert("kind".to_owned(), PropValue::Str(kind.to_owned()));
    props.insert("icon".to_owned(), PropValue::Str(icon.to_owned()));
    props.insert("snooze_mins".to_owned(), PropValue::Num(u64::from(snooze_mins)));
    default_client().enqueue_event("reminder_snoozed", props);
}

/// 记录应用退出事件到本地队列文件（0 阻塞退出，不发同步网络请求，下次启动时补发）。
pub fn track_exited(items_count: usize, is_visible: bool, is_mini: bool) {
    default_client().track_exited(items_count, is_visible, is_mini);
}

fn bool_str(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn window_mode_label(is_mini: bool) -> &'static str {
    if is_mini { "mini" } else { "default" }
}

fn percent(part: u64, total: u64) -> u64 {
    (part * 100).checked_div(total).unwrap_or(0)
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn utc_timestamp_now() -> String {
    let dt: DateTime<Utc> = SystemTime::now().into();
    dt.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// 生成 Aptabase 约定的 sessionId：`{epochSeconds}{8位随机数}`
fn generate_session_id() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    // 混合纳秒与进程 ID 生成 8 位后缀，避免引入额外 rand 依赖
    let mix = dur
        .subsec_nanos()
        .wrapping_mul(1_664_525)
        .wrapping_add(std::process::id())
        % 100_000_000;
    format!("{secs}{mix:08}")
}

fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else if cfg!(target_os = "ios") {
        "iOS"
    } else if cfg!(target_os = "android") {
        "Android"
    } else {
        std::env::consts::OS
    }
}

fn os_version() -> &'static str {
    static OS_VERSION: OnceLock<String> = OnceLock::new();
    OS_VERSION.get_or_init(detect_os_version)
}

fn locale() -> &'static str {
    static LOCALE: OnceLock<String> = OnceLock::new();
    LOCALE.get_or_init(detect_locale)
}

#[cfg(target_os = "windows")]
fn detect_os_version() -> String {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let subkey = to_wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let mut key: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return String::new();
    }

    let value_name = to_wide("CurrentBuildNumber");
    let mut kind: u32 = 0;
    let mut bytes: u32 = 0;
    let query_len = unsafe {
        RegQueryValueExW(
            key,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut kind,
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    let build = if query_len == ERROR_SUCCESS && kind == REG_SZ && bytes >= 2 {
        let mut buf = vec![0u16; (bytes as usize) / 2];
        let mut size = bytes;
        let ok = unsafe {
            RegQueryValueExW(
                key,
                value_name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buf.as_mut_ptr().cast::<u8>(),
                &mut size,
            )
        };
        if ok == ERROR_SUCCESS {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    unsafe {
        RegCloseKey(key);
    }

    if build.is_empty() {
        String::new()
    } else {
        format!("10.0.{build}")
    }
}

#[cfg(target_os = "macos")]
fn detect_os_version() -> String {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn detect_os_version() -> String {
    let Ok(content) = std::fs::read_to_string("/etc/os-release") else {
        return String::new();
    };
    content
        .lines()
        .find_map(|line| line.strip_prefix("VERSION_ID="))
        .map(|v| v.trim_matches('"').to_owned())
        .unwrap_or_default()
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn detect_os_version() -> String {
    String::new()
}

#[cfg(target_os = "windows")]
fn detect_locale() -> String {
    use nsh_platform_windows::windows::Win32::Globalization::GetUserDefaultLocaleName;

    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len > 1 {
        String::from_utf16_lossy(&buf[..(len as usize - 1)])
    } else {
        String::new()
    }
}

#[cfg(not(target_os = "windows"))]
fn detect_locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok())
        .map(|raw| {
            let base = raw.split('.').next().unwrap_or(&raw);
            base.replace('_', "-")
        })
        .filter(|s| !s.is_empty() && s != "C" && s != "POSIX")
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct MockTransport {
        sent: Mutex<Vec<EventPayload>>,
        fail: AtomicBool,
        calls: AtomicU32,
    }

    impl MockTransport {
        fn new(fail: bool) -> Arc<Self> {
            Arc::new(Self {
                sent: Mutex::new(Vec::new()),
                fail: AtomicBool::new(fail),
                calls: AtomicU32::new(0),
            })
        }

        fn wait_for_calls(&self, expected: u32) {
            for _ in 0..100 {
                if self.calls.load(Ordering::Acquire) >= expected {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!(
                "timed out waiting for {expected} transport calls, got {}",
                self.calls.load(Ordering::Acquire)
            );
        }
    }

    impl Transport for MockTransport {
        fn send_batch(&self, events: &[EventPayload]) -> Result<(), String> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            if self.fail.load(Ordering::Acquire) {
                return Err("mock network offline".to_owned());
            }
            self.sent.lock().unwrap().extend_from_slice(events);
            Ok(())
        }
    }

    fn test_client(transport: Arc<MockTransport>, exit_path: Option<PathBuf>) -> Arc<AnalyticsClient> {
        AnalyticsClient::new(transport, exit_path, true)
    }

    #[test]
    fn test_session_id_format() {
        let id = generate_session_id();
        assert!(id.chars().all(|c| c.is_ascii_digit()));
        assert!(id.len() > 8);
        let (epoch_part, suffix) = id.split_at(id.len() - 8);
        assert_eq!(suffix.len(), 8);
        let epoch: u64 = epoch_part.parse().expect("epoch prefix must be u64");
        assert!(epoch >= 1_700_000_000);
    }

    #[test]
    fn test_utc_timestamp_format() {
        let ts = utc_timestamp_now();
        assert!(ts.ends_with('Z'));
        assert!(ts.contains('T'));
    }

    #[test]
    fn test_percent_boundaries() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(10, 0), 0);
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(50, 100), 50);
        assert_eq!(percent(100, 100), 100);
    }

    #[test]
    fn test_event_payload_serialization() {
        let mock = MockTransport::new(false);
        let client = test_client(mock, None);
        client.init("0.2.0");

        let mut props = BTreeMap::new();
        props.insert("items_count".to_owned(), PropValue::Num(5));
        props.insert("window_mode".to_owned(), PropValue::Str("default".to_owned()));

        let payload = client.build_payload("app_started", props);
        let json: serde_json::Value = serde_json::to_value(vec![payload]).unwrap();
        assert_eq!(json[0]["eventName"], "app_started");
        assert_eq!(json[0]["systemProps"]["appVersion"], "0.2.0");
        assert!(!json[0]["systemProps"]["osVersion"].as_str().unwrap().is_empty());
        assert!(!json[0]["systemProps"]["locale"].as_str().unwrap().is_empty());
        assert_eq!(json[0]["props"]["items_count"], 5);
        assert_eq!(json[0]["props"]["window_mode"], "default");
    }

    #[test]
    fn test_same_day_dedup_and_cross_day_heartbeat() {
        let mock = MockTransport::new(false);
        let client = test_client(Arc::clone(&mock), None);

        client.track_started(StartupSnapshot {
            today_day: 100,
            items_count: 3,
            is_mini: false,
            autostart: true,
            theme_mode: "dark",
            hotkey_enabled: true,
        });
        mock.wait_for_calls(1);

        // 同一天不重复发心跳
        client.maybe_track_heartbeat(100, 3, true, false, 1_000);
        assert_eq!(mock.calls.load(Ordering::Acquire), 1);

        // 跨到第 101 天，补发一次心跳
        client.record_triggered();
        client.record_triggered();
        client.record_tick(true, false);
        client.record_tick(false, true);
        client.maybe_track_heartbeat(101, 4, false, true, 2_000);
        mock.wait_for_calls(2);

        // 同一第 101 天再次检查不重复发送
        client.maybe_track_heartbeat(101, 4, false, true, 3_000);
        assert_eq!(mock.calls.load(Ordering::Acquire), 2);

        let sent = mock.sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].event_name, "app_started");
        assert_eq!(sent[1].event_name, "app_heartbeat");
        let hb_json = serde_json::to_value(&sent[1]).unwrap();
        assert_eq!(hb_json["props"]["triggered_count"], 2);
        assert_eq!(hb_json["props"]["visible_pct"], 50);
        assert_eq!(hb_json["props"]["mini_mode_pct"], 50);
    }

    #[test]
    fn test_offline_heartbeat_exponential_backoff_and_day_reset() {
        let mock = MockTransport::new(true);
        let client = test_client(Arc::clone(&mock), None);

        // 第一次失败：退避 300 秒（5 分钟）
        client.maybe_track_heartbeat(200, 2, true, false, 10_000);
        mock.wait_for_calls(1);
        assert_eq!(client.heartbeat_fail_streak.load(Ordering::Relaxed), 1);

        // 退避窗口内不发起请求
        client.maybe_track_heartbeat(200, 2, true, false, 10_060);
        assert_eq!(mock.calls.load(Ordering::Acquire), 1);

        // 超过当前时间戳后第二次失败：退避 600 秒
        let retry_at = client.heartbeat_next_retry_unix.load(Ordering::Relaxed);
        client.maybe_track_heartbeat(200, 2, true, false, retry_at);
        mock.wait_for_calls(2);
        assert_eq!(client.heartbeat_fail_streak.load(Ordering::Relaxed), 2);

        // 跨到新的一天时，退避清零并立即尝试
        mock.fail.store(false, Ordering::Release);
        client.maybe_track_heartbeat(201, 2, true, false, retry_at + 1);
        mock.wait_for_calls(3);
        assert_eq!(client.last_reported_day.load(Ordering::Relaxed), 201);
        assert_eq!(client.heartbeat_fail_streak.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn test_heartbeat_in_flight_guard_prevents_concurrent_dispatch_and_resets() {
        struct GatedTransport {
            entered_tx: mpsc::Sender<()>,
            release_rx: Mutex<mpsc::Receiver<()>>,
            calls: AtomicU32,
        }
        impl Transport for GatedTransport {
            fn send_batch(&self, _events: &[EventPayload]) -> Result<(), String> {
                let n = self.calls.fetch_add(1, Ordering::AcqRel);
                if n == 0 {
                    let _ = self.entered_tx.send(());
                    let _ = self.release_rx.lock().unwrap().recv();
                }
                Ok(())
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let transport = Arc::new(GatedTransport {
            entered_tx,
            release_rx: Mutex::new(release_rx),
            calls: AtomicU32::new(0),
        });
        let client = AnalyticsClient::new(Arc::clone(&transport) as Arc<dyn Transport>, None, true);

        // 发起第 1 次心跳，worker 阻塞在 send_batch 中
        client.maybe_track_heartbeat(300, 1, true, false, 1_000);
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(client.heartbeat_in_flight.load(Ordering::Acquire));

        // 在途期间再次调用会被 heartbeat_in_flight 拦住
        client.maybe_track_heartbeat(301, 1, true, false, 2_000);
        assert_eq!(transport.calls.load(Ordering::Acquire), 1);

        // 放行第 1 次心跳，等待 heartbeat_in_flight 复位
        release_tx.send(()).unwrap();
        for _ in 0..100 {
            if !client.heartbeat_in_flight.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!client.heartbeat_in_flight.load(Ordering::Acquire));

        // 复位后下一次心跳可正常发出
        client.maybe_track_heartbeat(301, 1, true, false, 3_000);
        for _ in 0..100 {
            if transport.calls.load(Ordering::Acquire) >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(transport.calls.load(Ordering::Acquire), 2);
    }

    #[test]
    fn test_opt_out_drops_already_queued_events_before_send() {
        struct GatedTransport {
            entered_tx: mpsc::Sender<()>,
            release_rx: Mutex<mpsc::Receiver<()>>,
            calls: AtomicU32,
        }
        impl Transport for GatedTransport {
            fn send_batch(&self, _events: &[EventPayload]) -> Result<(), String> {
                let n = self.calls.fetch_add(1, Ordering::AcqRel);
                if n == 0 {
                    let _ = self.entered_tx.send(());
                    let _ = self.release_rx.lock().unwrap().recv();
                }
                Ok(())
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let transport = Arc::new(GatedTransport {
            entered_tx,
            release_rx: Mutex::new(release_rx),
            calls: AtomicU32::new(0),
        });
        let client = AnalyticsClient::new(Arc::clone(&transport) as Arc<dyn Transport>, None, true);

        // 第 1 条事件进入 worker 并阻塞在 send_batch
        client.enqueue_event("window_mode_changed", BTreeMap::new());
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // 在第 1 条尚未结束时把第 2 条（心跳）入队，随后立即关闭统计开关
        client.maybe_track_heartbeat(350, 2, true, false, 1_000);
        assert!(client.heartbeat_in_flight.load(Ordering::Acquire));
        client.set_enabled(false);

        // 放行第 1 条后，worker 取到第 2 条时应因 !is_enabled() 丢弃且复位 heartbeat_in_flight
        release_tx.send(()).unwrap();
        for _ in 0..100 {
            if !client.heartbeat_in_flight.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!client.heartbeat_in_flight.load(Ordering::Acquire));
        assert_eq!(transport.calls.load(Ordering::Acquire), 1);
    }

    #[test]
    fn test_opt_out_stops_tracking_and_clears_pending_exit() {
        let path = std::env::temp_dir().join(format!(
            "reminder_analytics_optout_{}.json",
            std::process::id()
        ));
        let mock = MockTransport::new(false);
        let client = test_client(Arc::clone(&mock), Some(path.clone()));

        client.track_exited(2, true, false);
        assert!(path.exists());

        client.set_enabled(false);
        assert!(!path.exists());

        client.record_triggered();
        client.record_tick(true, true);
        client.enqueue_event("window_mode_changed", BTreeMap::new());
        assert_eq!(client.triggered_count.load(Ordering::Relaxed), 0);
        assert_eq!(client.total_ticks.load(Ordering::Relaxed), 0);
        assert_eq!(mock.calls.load(Ordering::Acquire), 0);
    }

    #[test]
    fn test_pending_exit_flushed_on_next_startup() {
        let path = std::env::temp_dir().join(format!(
            "reminder_analytics_flush_{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mock1 = MockTransport::new(false);
        let client1 = test_client(mock1, Some(path.clone()));
        client1.record_triggered();
        client1.track_exited(3, false, true);
        assert!(path.exists());

        let mock2 = MockTransport::new(false);
        let client2 = test_client(Arc::clone(&mock2), Some(path.clone()));
        client2.track_started(StartupSnapshot {
            today_day: 400,
            items_count: 3,
            is_mini: true,
            autostart: false,
            theme_mode: "light",
            hotkey_enabled: false,
        });
        mock2.wait_for_calls(1);

        assert!(!path.exists());
        let sent = mock2.sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].event_name, "app_exited");
        assert_eq!(sent[1].event_name, "app_started");
    }

    #[test]
    fn test_visibility_reason_distinguishes_due_popup_and_user() {
        let mock = MockTransport::new(false);
        let client = test_client(mock, None);

        assert_eq!(client.take_visibility_reason(), "user");
        client.mark_due_popup_visibility();
        assert_eq!(client.take_visibility_reason(), "due_popup");
        assert_eq!(client.take_visibility_reason(), "user");
    }
}
