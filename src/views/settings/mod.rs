//! 偏好设置抽屉：外观主题、窗口不透明度、全局热键、开机自启、应用更新。

mod autostart_setting;
mod hotkey_setting;
mod update_setting;

use nsh_base::{SliderValue, collapsible, slider, theme};
use nsh_core::prelude::*;

use crate::app::AppCtx;
use crate::i18n::{Locale, strings};
use crate::icons;
use crate::theme_mode::{ACCENT_GOLD, ACCENT_GOLD_BG, ACCENT_GOLD_STRONG, ThemeMode};
use crate::ui;
use crate::ui::tokens::{font, radius, space};
use crate::window::{MIN_OPACITY, clamp_opacity};

/// 偏好设置抽屉（点击齿轮展开，支持外观主题切换、窗口不透明度调节、全局热键与开机自启）
pub fn render(app: AppCtx) -> impl IntoElement {
    let AppCtx {
        show_settings: show,
        opacity,
        theme_mode,
        locale,
        ..
    } = app;
    collapsible().open(show).reveal(true).content(
        view()
            .window_drag(false)
            .p(px(space::GAP))
            .mb(px(space::TIGHT))
            .rounded(px(radius::XL))
            .bg(move || theme().muted.opacity(0.40))
            .border_1()
            .border_color(move || theme().border)
            .flex_col()
            .gap(px(space::SNUG))
            // 1. 外观主题切换控制区 (浅色模式 / 深色模式 / 跟随系统)
            .child(
                view()
                    .flex_col()
                    .gap(px(space::TIGHT))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::SNUG))
                                    .child(icons::dynamic_icon_svg(
                                        move || match theme_mode.get() {
                                            ThemeMode::Light => icons::ICON_SUN,
                                            ThemeMode::Dark => icons::ICON_MOON,
                                            ThemeMode::System => icons::ICON_LAPTOP,
                                        },
                                        12.0,
                                        ACCENT_GOLD_STRONG,
                                    ))
                                    .child(
                                        text(move || strings(locale.get()).appearance)
                                            .text_size(px(font::TITLE))
                                            .text_color(move || theme().foreground),
                                    ),
                            )
                            .child(
                                view()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(radius::MD))
                                    .bg(ACCENT_GOLD_BG)
                                    .child(
                                        text(move || theme_mode.get().label(locale.get()))
                                            .text_size(px(font::CAPTION))
                                            .text_color(ACCENT_GOLD_STRONG),
                                    ),
                            ),
                    )
                    .child(ui::choice_group(
                        [
                            (ThemeMode::Light, icons::ICON_SUN),
                            (ThemeMode::Dark, icons::ICON_MOON),
                            (ThemeMode::System, icons::ICON_LAPTOP),
                        ]
                        .into_iter()
                        .map(|(mode, icon)| {
                            // 三选一，底座 nsh/base 的 toggle_group + toggle
                            ui::segment_toggle(
                                move || mode.label(locale.get()),
                                icon,
                                move || theme_mode.get() == mode,
                                move |next: bool| {
                                    if next {
                                        theme_mode.set(mode);
                                    }
                                },
                            )
                        }),
                    )),
            )
            // 细分割线
            .child(
                view()
                    .w_full()
                    .my(px(space::HAIR))
                    .border_t_1()
                    .border_color(move || theme().border),
            )
            // 2. 界面语言切换区 (简体中文 / English / 跟随系统)
            .child(
                view()
                    .test_id("language-setting")
                    .flex_col()
                    .gap(px(space::TIGHT))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::SNUG))
                                    .child(icons::icon_svg(
                                        icons::ICON_GLOBE,
                                        12.0,
                                        ACCENT_GOLD_STRONG,
                                    ))
                                    .child(
                                        text(move || strings(locale.get()).language)
                                            .text_size(px(font::TITLE))
                                            .text_color(move || theme().foreground),
                                    ),
                            )
                            .child(
                                view()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(radius::MD))
                                    .bg(ACCENT_GOLD_BG)
                                    .child(
                                        text(move || locale.get().badge_label(locale.get()))
                                            .text_size(px(font::CAPTION))
                                            .text_color(ACCENT_GOLD_STRONG),
                                    ),
                            ),
                    )
                    .child(ui::choice_group(
                        [Locale::ZhCn, Locale::En, Locale::System]
                            .into_iter()
                            .map(|opt| {
                                ui::segment_toggle(
                                    move || opt.badge_label(locale.get()),
                                    icons::ICON_GLOBE,
                                    move || locale.get() == opt,
                                    move |next: bool| {
                                        if next {
                                            locale.set(opt);
                                        }
                                    },
                                )
                            }),
                    )),
            )
            // 细分割线
            .child(
                view()
                    .w_full()
                    .my(px(space::HAIR))
                    .border_t_1()
                    .border_color(move || theme().border),
            )
            // 2. 窗口不透明度调节区 (纯粹专注的 NSH 官方原生 slider 组件)
            .child(
                view()
                    .flex_col()
                    .gap(px(space::TIGHT))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(space::SNUG))
                                    .child(icons::icon_svg(
                                        icons::ICON_OPACITY,
                                        12.0,
                                        ACCENT_GOLD_STRONG,
                                    ))
                                    .child(
                                        text(move || strings(locale.get()).opacity)
                                            .text_size(px(font::TITLE))
                                            .text_color(move || theme().foreground),
                                    ),
                            )
                            .child(
                                view()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(radius::MD))
                                    .bg(ACCENT_GOLD_BG)
                                    .child(
                                        text(move || format!("{:.0}%", opacity.get() * 100.0))
                                            .text_size(px(font::BODY))
                                            .text_color(ACCENT_GOLD_STRONG),
                                    ),
                            ),
                    )
                    .child(
                        view().w_full().px(px(2.0)).child(
                            slider()
                                .min(f64::from(MIN_OPACITY) * 100.0)
                                .max(100.0)
                                .step(1.0)
                                .value(move || {
                                    SliderValue::Single((opacity.get() * 100.0).round() as f64)
                                })
                                .on_change(move |v: &SliderValue| {
                                    opacity.set(clamp_opacity((v.start() / 100.0) as f32));
                                })
                                .accessibility_label(strings(locale.get_untracked()).opacity)
                                .track_style(|s| s.w_full().h(px(20.0)).justify_center())
                                .indicator_style(move |s| {
                                    s.h(px(4.0)).rounded_full().bg(theme().muted)
                                })
                                .range_style(move |s| s.rounded_full().bg(ACCENT_GOLD))
                                .thumb_style(move |s| {
                                    s.size(px(13.0))
                                        .rounded_full()
                                        .bg(theme().background)
                                        .border_1()
                                        .border_color(ACCENT_GOLD)
                                }),
                        ),
                    ),
            )
            // 细分割线
            .child(
                view()
                    .w_full()
                    .my(px(space::HAIR))
                    .border_t_1()
                    .border_color(move || theme().border),
            )
            // 3. 全局热键：一键隐藏 / 呼出悬浮窗（可在任意应用中使用）
            .child(hotkey_setting::render(app))
            // 细分割线
            .child(
                view()
                    .w_full()
                    .my(px(space::HAIR))
                    .border_t_1()
                    .border_color(move || theme().border),
            )
            // 4. 开机自启：登录系统后自动运行挂件，开关直接写系统启动项
            .child(autostart_setting::render(app))
            // 细分割线
            .child(
                view()
                    .w_full()
                    .my(px(space::HAIR))
                    .border_t_1()
                    .border_color(move || theme().border),
            )
            // 5. 应用更新：当前版本、检查 / 下载新版本，退出应用时替换
            .child(update_setting::render(app)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AppState;
    use nsh_engine::{EngineConfig, Points, Root, Size};
    use nsh_testing::Headless;

    #[component]
    fn SettingsHost() -> impl IntoElement {
        let app = AppCtx::new(AppState {
            locale: Locale::ZhCn,
            ..Default::default()
        });
        app.show_settings.set(true);
        view()
            .w(px(320.0))
            .h(px(640.0))
            .child(crate::views::card::render(app))
    }

    #[test]
    fn language_switch_updates_ui_live() {
        let config = EngineConfig {
            viewport: Size::new(Points(320.0), Points(640.0)),
            ..EngineConfig::new(Root::of::<SettingsHost>())
        };
        let mut app = Headless::start(config).expect("Headless started");
        app.wait_for("界面语言").unwrap();
        assert!(app.screen().shows("外观主题"));
        assert!(app.screen().shows("reminder 提醒"));

        // 切换到 English：顶栏、底栏与设置抽屉应立即刷新为英文
        app.press("English").unwrap();
        app.wait_for("Language").unwrap();
        assert!(app.screen().shows("Appearance"));
        assert!(app.screen().shows("Launch at Login"));
        assert!(app.screen().shows("Updates"));
    }
}
