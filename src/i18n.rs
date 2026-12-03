//! 国际化（i18n）模块：支持简体中文（`ZhCn`）、英文（`En`）与跟随系统（`System`）。
//!
//! 所有界面文案集中在静态翻译表 `STRINGS_ZH` / `STRINGS_EN` 与带参数的格式化函数里，
//! 配合 `AppCtx.locale` 响应式信号实现运行期即时切换语言、无需重启。

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// 用户选择的语言偏好（持久化到 `state.json`）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Locale {
    #[default]
    System,
    ZhCn,
    En,
}

/// 解析后的具体界面语言（只剩中、英两种，用于穷举查找翻译）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedLocale {
    ZhCn,
    En,
}

impl Locale {
    /// 将 `System` 解析为当前操作系统的实际语言
    pub fn resolve(self) -> ResolvedLocale {
        match self {
            Locale::System => detect_system_locale(),
            Locale::ZhCn => ResolvedLocale::ZhCn,
            Locale::En => ResolvedLocale::En,
        }
    }

    /// 设置抽屉右上角徽章文字（按当前生效语言展示）
    pub fn badge_label(self, active: Locale) -> &'static str {
        match self {
            Locale::System => strings(active).lang_system,
            Locale::ZhCn => "简体中文",
            Locale::En => "English",
        }
    }
}

/// 探测系统默认语言（进程内只探测一次并缓存）。
///
/// 测试构建固定回退为简体中文，避免不同 CI 运行环境语言差异影响既有断言。
pub fn detect_system_locale() -> ResolvedLocale {
    static DETECTED: OnceLock<ResolvedLocale> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        #[cfg(test)]
        {
            ResolvedLocale::ZhCn
        }
        #[cfg(all(not(test), target_os = "windows"))]
        {
            let lang_id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
            // Windows LANG_CHINESE primary language ID is 0x04
            if (lang_id & 0x03ff) == 0x04 {
                ResolvedLocale::ZhCn
            } else {
                ResolvedLocale::En
            }
        }
        #[cfg(all(not(test), not(target_os = "windows")))]
        {
            for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
                if let Ok(val) = std::env::var(key) {
                    let lower = val.trim().to_ascii_lowercase();
                    if !lower.is_empty() {
                        if lower.starts_with("zh") {
                            return ResolvedLocale::ZhCn;
                        }
                        if lower != "c" && lower != "posix" {
                            return ResolvedLocale::En;
                        }
                    }
                }
            }
            #[cfg(target_os = "macos")]
            if let Ok(out) = std::process::Command::new("defaults")
                .args(["read", "-g", "AppleLocale"])
                .output()
            {
                let s = String::from_utf8_lossy(&out.stdout)
                    .trim()
                    .to_ascii_lowercase();
                if s.starts_with("zh") {
                    return ResolvedLocale::ZhCn;
                }
            }
            ResolvedLocale::En
        }
    })
}

/// 静态界面文案表
pub struct Strings {
    pub app_title: &'static str,

    // Header
    pub add_reminder: &'static str,
    pub pause_or_resume_all: &'static str,
    pub pause_all: &'static str,
    pub resume_all: &'static str,
    pub settings: &'static str,
    pub settings_update_available: &'static str,
    pub settings_update_ready: &'static str,
    pub mini_mode: &'static str,
    pub hide_to_tray: &'static str,

    // List & Card
    pub empty_title: &'static str,
    pub empty_subtitle: &'static str,
    pub empty_cta: &'static str,
    pub cycle_interval_a11y: &'static str,
    pub check_in: &'static str,
    pub more_actions: &'static str,
    pub snooze_5m: &'static str,
    pub add_favorite: &'static str,
    pub remove_favorite: &'static str,
    pub delete_reminder: &'static str,
    pub done_today: &'static str,
    pub times_up: &'static str,

    // Mini pill
    pub mini_empty: &'static str,
    pub mini_paused: &'static str,
    pub mini_due: &'static str,
    pub mini_check_in: &'static str,
    pub mini_expand: &'static str,

    // Toast
    pub undo: &'static str,

    // Add drawer
    pub tab_new: &'static str,
    pub tab_favorites: &'static str,
    pub field_name: &'static str,
    pub field_name_placeholder: &'static str,
    pub field_schedule: &'static str,
    pub mode_interval: &'static str,
    pub mode_daily: &'static str,
    pub field_interval: &'static str,
    pub field_interval_a11y: &'static str,
    pub dec_1m: &'static str,
    pub inc_1m: &'static str,
    pub quick_presets: &'static str,
    pub field_daily_time: &'static str,
    pub common_times: &'static str,
    pub field_icon: &'static str,
    pub save_as_favorite: &'static str,
    pub collapse: &'static str,
    pub submit_add: &'static str,
    pub err_empty_name: &'static str,
    pub err_hour_range: &'static str,
    pub err_minute_range: &'static str,
    pub err_invalid_mins: &'static str,
    pub err_max_mins: &'static str,
    pub err_duplicate_name: &'static str,

    // Presets tab
    pub favorites_title: &'static str,
    pub favorites_hint: &'static str,
    pub favorites_empty_title: &'static str,
    pub favorites_empty_subtitle: &'static str,
    pub favorites_empty_cta: &'static str,

    // Settings
    pub appearance: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    pub theme_system: &'static str,
    pub language: &'static str,
    pub lang_system: &'static str,
    pub opacity: &'static str,

    // Hotkey
    pub hotkey_title: &'static str,
    pub hotkey_enable_a11y: &'static str,
    pub hotkey_switch: &'static str,
    pub hotkey_pending: &'static str,
    pub hotkey_active: &'static str,
    pub hotkey_taken: &'static str,
    pub hotkey_disabled: &'static str,
    pub hotkey_unsupported: &'static str,
    pub hotkey_hint_pending: &'static str,
    pub hotkey_hint_active: &'static str,
    pub hotkey_hint_taken: &'static str,
    pub hotkey_hint_disabled: &'static str,
    pub hotkey_hint_unsupported: &'static str,

    // Autostart
    pub autostart_title: &'static str,
    pub autostart_enabled: &'static str,
    pub autostart_disabled: &'static str,
    pub autostart_unsupported: &'static str,
    pub autostart_failed: &'static str,
    pub autostart_hint_unsupported: &'static str,
    pub autostart_hint_failed_default: &'static str,
    pub autostart_hint_enabled: &'static str,
    pub autostart_hint_disabled: &'static str,

    // Updater
    pub update_title: &'static str,
    pub update_check: &'static str,
    pub update_download: &'static str,
    pub update_open_page: &'static str,
    pub update_restart: &'static str,
    pub update_badge_unavailable: &'static str,
    pub update_badge_idle: &'static str,
    pub update_badge_checking: &'static str,
    pub update_badge_up_to_date: &'static str,
    pub update_badge_available: &'static str,
    pub update_badge_downloading: &'static str,
    pub update_badge_ready: &'static str,
    pub update_badge_installing: &'static str,
    pub update_badge_failed: &'static str,
    pub update_hint_unavailable: &'static str,
    pub update_hint_idle: &'static str,
    pub update_hint_checking: &'static str,
    pub update_hint_up_to_date: &'static str,
    pub update_hint_locked: &'static str,
    pub update_hint_installing: &'static str,

    // Tray & Alarm
    pub tray_tooltip: &'static str,
    pub tray_hide: &'static str,
    pub tray_show: &'static str,
    pub tray_quit: &'static str,
    pub alarm_summary: &'static str,

    // Default items
    pub default_water: &'static str,
    pub default_stretch: &'static str,
    pub default_restroom: &'static str,
}

pub const STRINGS_ZH: Strings = Strings {
    app_title: "reminder 提醒",

    add_reminder: "新建提醒",
    pause_or_resume_all: "暂停或恢复全部提醒",
    pause_all: "暂停全部提醒",
    resume_all: "恢复全部提醒",
    settings: "偏好设置",
    settings_update_available: "偏好设置 · 发现新版本",
    settings_update_ready: "偏好设置 · 新版本待重启",
    mini_mode: "收起为迷你胶囊",
    hide_to_tray: "收进托盘，继续提醒",

    empty_title: "暂无进行中的提醒",
    empty_subtitle: "添加喝水、久坐活动等习惯开始提醒",
    empty_cta: "新增提醒",
    cycle_interval_a11y: "切换提醒周期",
    check_in: "打卡完成",
    more_actions: "更多操作",
    snooze_5m: "延后 5 分钟",
    add_favorite: "设为常用",
    remove_favorite: "取消常用",
    delete_reminder: "删除提醒",
    done_today: "已完成",
    times_up: "到时间啦!",

    mini_empty: "暂无提醒",
    mini_paused: "已暂停",
    mini_due: "⚠️ 到期打卡!",
    mini_check_in: "完成当前打卡",
    mini_expand: "展开为完整卡片",

    undo: "撤销",

    tab_new: "新增提醒",
    tab_favorites: "常用",
    field_name: "提醒事项名称",
    field_name_placeholder: "如：站姿切换、滴眼药水、工位通风",
    field_schedule: "提醒方式",
    mode_interval: "循环周期",
    mode_daily: "每天定点",
    field_interval: "循环周期",
    field_interval_a11y: "循环周期分钟数",
    dec_1m: "减少 1 分钟",
    inc_1m: "增加 1 分钟",
    quick_presets: "快捷填入",
    field_daily_time: "每天提醒时间",
    common_times: "常用时刻",
    field_icon: "图标主题",
    save_as_favorite: "同时存为常用",
    collapse: "收起",
    submit_add: "开启提醒",
    err_empty_name: "请输入名称",
    err_hour_range: "小时需在 0-23 之间",
    err_minute_range: "分钟需在 0-59 之间",
    err_invalid_mins: "请输入有效分钟数(≥1)",
    err_max_mins: "时长上限为 1440 分钟 (24小时)",
    err_duplicate_name: "该提醒已在列表中",

    favorites_title: "常用模板",
    favorites_hint: "点击填入表单",
    favorites_empty_title: "暂无常用提醒",
    favorites_empty_subtitle: "可在「新增提醒」时开启保存，或在列表「⋯」菜单中收藏",
    favorites_empty_cta: "去新增提醒",

    appearance: "外观主题",
    theme_light: "浅色模式",
    theme_dark: "深色模式",
    theme_system: "跟随系统",
    language: "界面语言",
    lang_system: "跟随系统",
    opacity: "窗口不透明度",

    hotkey_title: "全局热键",
    hotkey_enable_a11y: "启用全局热键",
    hotkey_switch: "换一组",
    hotkey_pending: "检测中",
    hotkey_active: "已生效",
    hotkey_taken: "被占用",
    hotkey_disabled: "已关闭",
    hotkey_unsupported: "不可用",
    hotkey_hint_pending: "正在向系统注册全局热键…",
    hotkey_hint_active: "任意应用中按下即可隐藏 / 呼出悬浮窗",
    hotkey_hint_taken: "该组合键已被占用，换一组试试",
    hotkey_hint_disabled: "已关闭，悬浮窗保持常显",
    hotkey_hint_unsupported: "当前平台不支持全局热键",

    autostart_title: "开机自启",
    autostart_enabled: "已开启",
    autostart_disabled: "已关闭",
    autostart_unsupported: "不可用",
    autostart_failed: "设置失败",
    autostart_hint_unsupported: "当前平台不支持开机自启",
    autostart_hint_failed_default: "系统拒绝了这次修改，请稍后重试",
    autostart_hint_enabled: "登录系统后自动启动，无需手动打开",
    autostart_hint_disabled: "登录系统后自动运行挂件，重启不漏提醒",

    update_title: "应用更新",
    update_check: "检查更新",
    update_download: "下载更新",
    update_open_page: "打开下载页",
    update_restart: "重启并更新",
    update_badge_unavailable: "不可用",
    update_badge_idle: "未检查",
    update_badge_checking: "检查中",
    update_badge_up_to_date: "已是最新",
    update_badge_available: "有新版本",
    update_badge_downloading: "下载中",
    update_badge_ready: "待更新",
    update_badge_installing: "更新中",
    update_badge_failed: "失败",
    update_hint_unavailable: "开发运行，没有可替换的安装",
    update_hint_idle: "退出 reminder 时自动安装新版本",
    update_hint_checking: "正在检查新版本…",
    update_hint_up_to_date: "已经是最新版本",
    update_hint_locked: "应用目录不可写，请下载后手动替换",
    update_hint_installing: "正在替换应用，马上重启…",

    tray_tooltip: "reminder 提醒 · 点击显示窗口",
    tray_hide: "隐藏窗口",
    tray_show: "显示窗口",
    tray_quit: "退出",
    alarm_summary: "reminder 定时提醒",

    default_water: "喝水",
    default_stretch: "起身活动",
    default_restroom: "带薪拉屎",
};

pub const STRINGS_EN: Strings = Strings {
    app_title: "reminder",

    add_reminder: "New reminder",
    pause_or_resume_all: "Pause or resume all",
    pause_all: "Pause all",
    resume_all: "Resume all",
    settings: "Settings",
    settings_update_available: "Settings · Update available",
    settings_update_ready: "Settings · Update ready",
    mini_mode: "Mini mode",
    hide_to_tray: "Hide to tray",

    empty_title: "No active reminders",
    empty_subtitle: "Add habits like drinking water or stretching",
    empty_cta: "New Reminder",
    cycle_interval_a11y: "Cycle interval",
    check_in: "Check in",
    more_actions: "More actions",
    snooze_5m: "Snooze 5 min",
    add_favorite: "Save as favorite",
    remove_favorite: "Remove favorite",
    delete_reminder: "Delete",
    done_today: "Done",
    times_up: "Time's up!",

    mini_empty: "No reminders",
    mini_paused: "Paused",
    mini_due: "⚠️ Due now!",
    mini_check_in: "Check in",
    mini_expand: "Expand",

    undo: "Undo",

    tab_new: "New",
    tab_favorites: "Favorites",
    field_name: "Reminder name",
    field_name_placeholder: "e.g. Stand up, Eye drops, Fresh air",
    field_schedule: "Schedule",
    mode_interval: "Interval",
    mode_daily: "Daily",
    field_interval: "Interval (min)",
    field_interval_a11y: "Interval in minutes",
    dec_1m: "Decrease 1 min",
    inc_1m: "Increase 1 min",
    quick_presets: "Quick presets",
    field_daily_time: "Daily time",
    common_times: "Common times",
    field_icon: "Icon",
    save_as_favorite: "Save to favorites",
    collapse: "Cancel",
    submit_add: "Add Reminder",
    err_empty_name: "Please enter a name",
    err_hour_range: "Hour must be 0–23",
    err_minute_range: "Minute must be 0–59",
    err_invalid_mins: "Enter valid minutes (≥ 1)",
    err_max_mins: "Max interval is 1440 min (24h)",
    err_duplicate_name: "Reminder already exists",

    favorites_title: "Favorites",
    favorites_hint: "Click to fill",
    favorites_empty_title: "No favorites yet",
    favorites_empty_subtitle: "Save one when adding, or via the ⋯ menu",
    favorites_empty_cta: "Create Reminder",

    appearance: "Appearance",
    theme_light: "Light",
    theme_dark: "Dark",
    theme_system: "System",
    language: "Language",
    lang_system: "System",
    opacity: "Opacity",

    hotkey_title: "Global Hotkey",
    hotkey_enable_a11y: "Enable global hotkey",
    hotkey_switch: "Switch",
    hotkey_pending: "Checking",
    hotkey_active: "Active",
    hotkey_taken: "In use",
    hotkey_disabled: "Off",
    hotkey_unsupported: "N/A",
    hotkey_hint_pending: "Registering global hotkey…",
    hotkey_hint_active: "Press anywhere to toggle window",
    hotkey_hint_taken: "Shortcut taken, try another",
    hotkey_hint_disabled: "Disabled; window stays visible",
    hotkey_hint_unsupported: "Global hotkeys not supported here",

    autostart_title: "Launch at Login",
    autostart_enabled: "On",
    autostart_disabled: "Off",
    autostart_unsupported: "N/A",
    autostart_failed: "Failed",
    autostart_hint_unsupported: "Launch at login not supported",
    autostart_hint_failed_default: "Permission denied, please retry",
    autostart_hint_enabled: "Starts automatically when you log in",
    autostart_hint_disabled: "Start automatically at login",

    update_title: "Updates",
    update_check: "Check",
    update_download: "Download",
    update_open_page: "Download Page",
    update_restart: "Restart & Update",
    update_badge_unavailable: "N/A",
    update_badge_idle: "Idle",
    update_badge_checking: "Checking",
    update_badge_up_to_date: "Latest",
    update_badge_available: "Available",
    update_badge_downloading: "Downloading",
    update_badge_ready: "Ready",
    update_badge_installing: "Updating",
    update_badge_failed: "Failed",
    update_hint_unavailable: "Dev build; auto-update unavailable",
    update_hint_idle: "Checks & installs updates on quit",
    update_hint_checking: "Checking for updates…",
    update_hint_up_to_date: "You're up to date",
    update_hint_locked: "App folder not writable; download manually",
    update_hint_installing: "Replacing app, restarting…",

    tray_tooltip: "reminder · Click to show",
    tray_hide: "Hide Window",
    tray_show: "Show Window",
    tray_quit: "Quit",
    alarm_summary: "reminder",

    default_water: "Drink Water",
    default_stretch: "Stretch & Move",
    default_restroom: "Restroom Break",
};

/// 获取指定语言偏好下的静态文案表
pub fn strings(locale: Locale) -> &'static Strings {
    match locale.resolve() {
        ResolvedLocale::ZhCn => &STRINGS_ZH,
        ResolvedLocale::En => &STRINGS_EN,
    }
}

/// 图标主题读屏名称
pub fn icon_label(locale: Locale, key: &str) -> &'static str {
    match locale.resolve() {
        ResolvedLocale::ZhCn => match key {
            "droplet" => "喝水",
            "coffee" => "咖啡",
            "walk" => "走动",
            "activity" => "活动",
            "eye" => "护眼",
            "pill" => "服药",
            "heart" => "静心",
            "sun" => "晒太阳",
            "clock" => "专注",
            "book" => "阅读",
            "laptop" => "办公",
            "target" => "目标",
            "moon" => "小憩",
            "apple" => "轻食",
            "toilet" => "如厕",
            "bell" => "闹钟",
            _ => "提醒",
        },
        ResolvedLocale::En => match key {
            "droplet" => "Water",
            "coffee" => "Coffee",
            "walk" => "Walk",
            "activity" => "Activity",
            "eye" => "Eye care",
            "pill" => "Medicine",
            "heart" => "Mindfulness",
            "sun" => "Sunlight",
            "clock" => "Focus",
            "book" => "Reading",
            "laptop" => "Work",
            "target" => "Goal",
            "moon" => "Rest",
            "apple" => "Snack",
            "toilet" => "Restroom",
            "bell" => "Alarm",
            _ => "Reminder",
        },
    }
}

/// 底栏统计文案
pub fn footer_summary(locale: Locale, active: usize, completed_today: u32) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("进行中 {active} 项 · 今日打卡 {completed_today} 次"),
        ResolvedLocale::En => format!("{active} active · {completed_today} done today"),
    }
}

/// 列表行今日统计文案
pub fn today_count_label(locale: Locale, count: u32) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("今日 {count} 次"),
        ResolvedLocale::En => format!("{count}x today"),
    }
}

/// 超时时间文案（含「超时」前缀）
pub fn overdue_label(locale: Locale, clock: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("超时 {clock}"),
        ResolvedLocale::En => format!("Overdue {clock}"),
    }
}

/// 定点提醒徽章文案（如「每天 12:00」/「Daily 12:00」）
pub fn daily_badge(locale: Locale, hour: u8, minute: u8) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("每天 {hour:02}:{minute:02}"),
        ResolvedLocale::En => format!("Daily {hour:02}:{minute:02}"),
    }
}

/// 通知正文
pub fn alarm_body(locale: Locale, name: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("{name} 到时间啦！请及时打卡或推迟。"),
        ResolvedLocale::En => format!("Time for \"{name}\"! Check in or snooze."),
    }
}

/// 定点提醒通知标签
pub fn alarm_daily_label(locale: Locale, name: &str, time: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("{name}（每天 {time}）"),
        ResolvedLocale::En => format!("{name} (Daily {time})"),
    }
}

/// 撤销 Toast 提示文案
pub fn toast_deleted(locale: Locale, name: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("已删除「{name}」"),
        ResolvedLocale::En => format!("Deleted \"{name}\""),
    }
}

/// 撤销 Toast 读屏文案
pub fn toast_deleted_a11y(locale: Locale, name: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("已删除「{name}」，可撤销"),
        ResolvedLocale::En => format!("Deleted \"{name}\", undo available"),
    }
}

/// 常用卡片移除按钮读屏文案
pub fn favorite_remove_a11y(locale: Locale, name: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("取消常用 {name}"),
        ResolvedLocale::En => format!("Remove favorite {name}"),
    }
}

/// 更新提示：发现新版本
pub fn update_available_hint(locale: Locale, version: &str, size: Option<&str>) -> String {
    match (locale.resolve(), size) {
        (ResolvedLocale::ZhCn, Some(s)) => format!("新版本 {version} · 约 {s}"),
        (ResolvedLocale::ZhCn, None) => format!("新版本 {version}"),
        (ResolvedLocale::En, Some(s)) => format!("v{version} available · ~{s}"),
        (ResolvedLocale::En, None) => format!("v{version} available"),
    }
}

/// 更新提示：下载进度
pub fn update_downloading_hint(
    locale: Locale,
    pct: f32,
    received: &str,
    total: Option<&str>,
) -> String {
    match (locale.resolve(), total) {
        (ResolvedLocale::ZhCn, Some(t)) => format!("下载中 {pct:.0}% · {received} / {t}"),
        (ResolvedLocale::ZhCn, None) => format!("已下载 {received}"),
        (ResolvedLocale::En, Some(t)) => format!("Downloading {pct:.0}% · {received} / {t}"),
        (ResolvedLocale::En, None) => format!("Downloaded {received}"),
    }
}

/// 更新提示：下载完成待重启
pub fn update_ready_hint(locale: Locale, version: &str) -> String {
    match locale.resolve() {
        ResolvedLocale::ZhCn => format!("已下载 {version} · 重启生效，或下次退出时自动安装"),
        ResolvedLocale::En => format!("Downloaded {version} · Restart or quit to apply"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_resolves_explicit_and_system() {
        assert_eq!(Locale::ZhCn.resolve(), ResolvedLocale::ZhCn);
        assert_eq!(Locale::En.resolve(), ResolvedLocale::En);
        assert_eq!(Locale::System.resolve(), ResolvedLocale::ZhCn);
    }

    #[test]
    fn translations_provide_distinct_zh_and_en_strings() {
        let zh = strings(Locale::ZhCn);
        let en = strings(Locale::En);
        assert_eq!(zh.app_title, "reminder 提醒");
        assert_eq!(en.app_title, "reminder");
        assert_eq!(footer_summary(Locale::En, 3, 2), "3 active · 2 done today");
        assert_eq!(
            footer_summary(Locale::ZhCn, 3, 2),
            "进行中 3 项 · 今日打卡 2 次"
        );
    }
}
