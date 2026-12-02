//! `App()` 的挂载副作用：托盘、关闭拦截、主题 / 不透明度联动、热键注册、每秒心跳。
//!
//! 这些是「应用级」的行为，不属于任何单个视图；放在一处后，`App()` 本身只剩
//! 状态装配与根视图组合。

use std::time::Duration;

use nsh_core::element::desktop;
use nsh_core::prelude::*;

use crate::alarm::{alarm_label, trigger_reminder_alarm};
use crate::constants::LOGO;
use crate::hotkey::{self, HotkeyStatus};
use crate::updater::{self, Status};

use super::{AppCtx, ctx::DuePopupState};

/// 挂载全部应用级副作用。`App()` 每个实例调用一次。
pub fn install(app: AppCtx) {
    install_tray(app);
    install_close_handler(app);
    install_theme_effect(app);
    install_opacity_effect(app);
    install_hotkey_effect(app);
    install_tick(app);
    install_update(app);
    install_analytics(app);
}

/// 系统托盘：左键唤回窗口，右键菜单是唯一真正的退出入口。
/// 第一项跟随窗口可见性在「显示窗口 / 隐藏窗口」之间切换；退出项只写「退出」。
fn install_tray(app: AppCtx) {
    let window_visible = computed(move || {
        app.window_ref()
            .state()
            .is_some_and(|state| state.visible)
    });
    effect(move || {
        let visible = window_visible.get();
        desktop::set_tray(Some(
            desktop::tray()
                .icon(LOGO)
                .tooltip("reminder 提醒 · 点击显示窗口")
                .menu([
                    desktop::MenuItem::new(crate::window::tray_window_label(visible)).on_select(
                        move || {
                            let win = app.window_ref();
                            if visible {
                                app.dismiss_due_popup(false);
                                app.save();
                                crate::window::hide_to_tray(&win);
                            } else {
                                app.dismiss_due_popup(false);
                                win.show();
                                win.focus();
                            }
                        },
                    ),
                    desktop::MenuItem::separator(),
                    desktop::MenuItem::new(crate::window::TRAY_EXIT_LABEL).on_select(move || {
                        app.save();
                        desktop::quit();
                    }),
                ])
                .on_click(move |_| {
                    let win = app.window_ref();
                    win.show();
                    win.focus();
                }),
        ));
    });
}

/// 顶栏叉号、Alt+F4、任务栏关闭等请求先到这里：保存后收进托盘，提醒计时继续。
/// 系统注销 / 关机由平台结束进程；窗口关闭本身永远不退出应用。
fn install_close_handler(app: AppCtx) {
    app.window_ref().on_close_press(move |_reason| {
        app.dismiss_due_popup(false);
        app.save();
        crate::window::hide_to_tray(&app.window_ref());
    });
}

/// 主题与底层平台/渲染器联动：切换 NSH 官方色彩方案与系统外观，并在后续改动时自动保存。
fn install_theme_effect(app: AppCtx) {
    let theme_initialized = stored(false);
    effect(move || {
        let mode = app.theme_mode.get();
        nsh_core::element::set_color_scheme(mode.to_appearance());
        if !theme_initialized.get() {
            theme_initialized.replace(true);
        } else {
            app.save();
        }
    });
}

/// 窗口不透明度响应式联动：opacity 变化时实时调用原生窗口 API，并在后续改动时自动保存。
fn install_opacity_effect(app: AppCtx) {
    let opacity_initialized = stored(false);
    effect(move || {
        let val = app.opacity.get();
        crate::window::set_window_opacity(val);
        if !opacity_initialized.get() {
            opacity_initialized.replace(true);
        } else {
            app.save();
        }
    });
}

/// 全局热键安装：组合键或开关变化时先释放旧按键再按新配置注册，
/// 系统接受后热键可隐藏 / 呼出悬浮窗；注册结果（生效 / 被占用）回写到设置抽屉的状态徽章。
fn install_hotkey_effect(app: AppCtx) {
    let hotkey_generation = stored(0u64);
    effect(move || {
        let enabled = app.hotkey_enabled.get();
        let combo = app.hotkey.get();
        // 每次重新注册都换一代，旧的注册结果回来时不再覆盖新状态
        let generation = hotkey_generation.get() + 1;
        hotkey_generation.replace(generation);

        if !os().is_desktop() {
            app.hotkey_status.set(HotkeyStatus::Unsupported);
            return;
        }
        desktop::unregister_all_global_shortcuts();
        if !enabled {
            app.hotkey_status.set(HotkeyStatus::Disabled);
            return;
        }
        app.hotkey_status.set(HotkeyStatus::Pending);
        hotkey::register(
            combo,
            generation,
            hotkey_generation,
            app.hotkey_status,
            3,
            app.window_ref(),
        );
    });
}

/// 每秒驱动倒计时更新与到期提醒，检测窗口拖动并定期同步时间戳（提供离线流逝时间基准）与位置变动。
fn install_tick(app: AppCtx) {
    let tick_count = std::rc::Rc::new(std::cell::Cell::new(0u64));
    let tick_count_cloned = tick_count.clone();
    let last_visible = std::rc::Rc::new(std::cell::Cell::new(None::<bool>));
    let tick_timer = stored(None::<Spawned<()>>);
    tick_timer.replace(Some(set_interval(Duration::from_secs(1), move || {
        let count = tick_count_cloned.get() + 1;
        tick_count_cloned.set(count);

        // 1. 窗口摆放变动检测与自动持久化（拖拽释放后 1 秒内保存）
        let mut pos_changed = false;
        let win_state = app.window_ref().state();
        let is_visible = win_state.as_ref().is_some_and(|state| state.visible);
        let is_definitely_hidden = matches!(win_state.as_ref(), Some(state) if !state.visible);
        if let Some(state) = win_state.as_ref() {
            if let Some(prev) = last_visible.get()
                && prev != state.visible
            {
                let reason = crate::analytics::take_visibility_reason();
                crate::analytics::track_window_visibility_changed(state.visible, reason);
            }
            last_visible.set(Some(state.visible));
            crate::analytics::record_tick(state.visible, app.is_mini.get());
        }
        if is_definitely_hidden && matches!(app.due_popup.get(), DuePopupState::Active { .. }) {
            // 用户通过热键或其他方式手动隐藏了到期弹窗，恢复原本形态
            app.dismiss_due_popup(false);
        }
        if let Some(state) = win_state {
            let placement = crate::window::normal_placement(state.placement);
            if app.last_saved_placement.get() != Some(placement) {
                app.last_saved_placement.set(Some(placement));
                pos_changed = true;
            }
        }

        // 2. 倒计时与提醒驱动（定点提醒按本地墙钟判断，间隔提醒逐秒递减）
        let mut state_changed = pos_changed;
        if !app.is_all_paused.get() {
            let now = crate::localtime::now();
            let mut newly_expired = Vec::new();
            app.items.update(|list| {
                for item in list.iter_mut() {
                    if item.tick(&now) {
                        newly_expired.push(item.clone());
                        state_changed = true;
                    }
                }
            });
            if !newly_expired.is_empty() {
                if is_definitely_hidden {
                    app.show_due_popup();
                }
                for item in newly_expired {
                    crate::analytics::record_triggered();
                    trigger_reminder_alarm(&alarm_label(&item), &app.window_ref());
                }
            }
        }

        // 每 15 秒同步一次（确保离线补偿时间戳最新），或在窗口移动/任务到期时立即同步
        if count % 15 == 0 || state_changed {
            app.save();
        }

        // 每 60 秒检查一次本地日期：托盘常驻跨天或休眠唤醒后，补发当日心跳保证日活准确
        if count.is_multiple_of(60) {
            let today = crate::localtime::now().day;
            let items_count = app.items.with(|list| list.len());
            let is_mini = app.is_mini.get();
            crate::analytics::maybe_track_heartbeat(today, items_count, is_visible, is_mini);
        }
    })));
}

/// 应用更新：后台线程的消息回到引擎线程、启动后静默查一次、退出应用时替换。
///
/// 取清单、下载、校验、解包都在 `updater` 自己的线程里跑；这里只按 100ms 排空结果，
/// 提醒的每秒心跳不会被网络拖慢。替换发生在退出时（托盘的「退出」、⌘Q、系统注销都走
/// 同一条路），所以点击「退出并更新」和平时退出对用户是同一件事。
fn install_update(app: AppCtx) {
    // 开发运行没有打包配置，也就没有可替换的安装：不连管道、不查网络
    if matches!(app.update.get(), Status::Unavailable) {
        return;
    }

    let events = stored(Some(updater::connect()));
    // 已解包校验、摆在应用旁边的新版本：留住它，Drop 会把摆好的目录删掉
    let staged = stored(None::<nsh_updater::install::Staged>);
    // 排空定时器自己也要留住：`Spawned` 一丢，任务就取消了
    let pump = stored(None::<Spawned<()>>);

    // 上次替换没删掉的旧文件在这里清掉：一启动就做，不依赖这次有没有联网
    updater::clean_leftovers();

    // 这个 effect 只读两个「开关」：是否在跑、是否要装。**不要**在这里直接读整个
    // `Status`：effect 每次重跑都会先取消它上一次运行里创建的定时器，而下载进度是
    // 「Downloading → Downloading」的连续写入——直接读状态的话，第一条进度消息就会
    // 把刚挂上的 100ms 排空定时器取消，界面从此停在 0%（下载其实还在后台跑，
    // 消息全堆在 channel 里没人取）。两个 computed 只在开关真的翻转时才通知。
    let busy = computed(move || app.update.get().is_busy());
    let installing = computed(move || matches!(app.update.get(), Status::Installing));

    // 只在检查 / 下载时开 100ms 的排空定时器：空闲的挂件不该每秒醒十次
    effect(move || {
        // 上一次运行挂的定时器已随这次重跑被框架取消，句柄不能再当成「还在跑」
        if let Some(previous) = pump.with(Option::take) {
            previous.cancel();
        }
        // 用户点了「重启并更新」：现在换文件，换完让应用自己拉起新版本
        if installing.get() {
            match staged.try_with(|slot| slot.take()).flatten() {
                Some(pending) => match updater::install_now(pending) {
                    Ok(()) => nsh_core::element::desktop::restart(),
                    Err(message) => app.update.set(Status::Failed(message)),
                },
                // 理论上到不了：Ready 只会在刚摆好新版本时出现
                None => app.update.set(Status::Failed("更新文件已失效，请重新下载".to_owned())),
            }
            return;
        }
        if !busy.get() {
            return;
        }
        pump.replace(Some(set_interval(Duration::from_millis(100), move || {
            events.with(|slot| {
                let Some(events) = slot.as_ref() else {
                    return;
                };
                loop {
                    match events.try_recv() {
                        Ok(updater::Event::Checked(result)) => match result {
                            Ok(Some(found)) => app.update.set(Status::Available(found)),
                            Ok(None) => app.update.set(Status::UpToDate),
                            Err(message) => app.update.set(Status::Failed(message)),
                        },
                        Ok(updater::Event::Progress { received, total }) => {
                            // 用户中途又点了一次检查时，旧的下载进度不该覆盖新状态
                            if let Status::Downloading { version, .. } = app.update.get() {
                                app.update.set(Status::Downloading {
                                    version,
                                    received,
                                    total,
                                });
                            }
                        }
                        Ok(updater::Event::Staged(result)) => match result {
                            Ok((new, version)) => {
                                staged.replace(Some(new));
                                app.update.set(Status::Ready { version });
                            }
                            Err(message) => app.update.set(Status::Failed(message)),
                        },
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        // 管道断了（理论上只在进程退出时）：不必空转
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            });
        })));
    });

    // 启动后静默查一次，之后每 24 小时静默查一次：只把结果留在状态里，不弹窗、不抢焦点
    const STARTUP_CHECK_DELAY: Duration = Duration::from_secs(15);
    const PERIODIC_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

    let startup = stored(None::<Spawned<()>>);
    startup.replace(Some(set_timeout(STARTUP_CHECK_DELAY, move || {
        if matches!(app.update.get(), Status::Idle) {
            app.check_update();
        }
    })));

    let periodic = stored(None::<Spawned<()>>);
    periodic.replace(Some(set_interval(PERIODIC_CHECK_INTERVAL, move || {
        if matches!(
            app.update.get(),
            Status::Idle | Status::UpToDate | Status::Failed(_)
        ) {
            app.check_update();
        }
    })));

    // 退出时替换：界面已经收起、数据已经落盘，这里只做一次很快的目录 / 文件替换
    desktop::on_app_quit(move || {
        let pending = staged.try_with(|slot| slot.take()).flatten();
        if let Some(pending) = pending
            && let Err(error) = updater::install_at_quit(pending)
        {
            eprintln!("[reminder] 退出时更新失败：{error}");
        }
        async {}
    });
}

/// Aptabase 埋点：启动时上报列表数量与形态，真正退出时上报本次运行时长与列表数量。
fn install_analytics(app: AppCtx) {
    crate::analytics::set_enabled(app.analytics_enabled.get());
    let today_day = crate::localtime::now().day;
    let items_count = app.items.with(|list| list.len());
    let is_mini = app.is_mini.get();
    let autostart = app.autostart_enabled.get();
    let theme_mode = match app.theme_mode.get() {
        crate::theme_mode::ThemeMode::Dark => "dark",
        crate::theme_mode::ThemeMode::Light => "light",
        crate::theme_mode::ThemeMode::System => "system",
    };
    let hotkey_enabled = app.hotkey_enabled.get();
    let version = app.update_version.get();
    crate::analytics::init(&version);
    crate::analytics::track_started(crate::analytics::StartupSnapshot {
        today_day,
        items_count,
        is_mini,
        autostart,
        theme_mode,
        hotkey_enabled,
    });

    desktop::on_app_quit(move || {
        let items_count = app.items.with(|list| list.len());
        let is_visible = app.window_ref().state().is_some_and(|s| s.visible);
        let is_mini = app.is_mini.get();
        crate::analytics::track_exited(items_count, is_visible, is_mini);
        async {}
    });
}
