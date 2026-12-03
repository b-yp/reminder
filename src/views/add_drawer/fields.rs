//! 自定义表单的字段控件：循环周期 / 每天定点的模式切换、数字与时间输入、
//! 快捷填入胶囊。只负责外观与输入约束，草稿状态由抽屉传入。

use chrono::Timelike;
use nsh_base::{TimeOfDay, theme, time_field};
use nsh_core::prelude::*;

use crate::constants::{MINUTE_CHIPS, TIME_CHIPS};
use crate::i18n::{Locale, strings};
use crate::theme_mode::{ACCENT_GOLD, ACCENT_GOLD_STRONG, FIELD_BORDER};
use crate::ui;
use crate::ui::tokens::{font, radius, size};

/// 自定义提醒的「循环周期 / 每天定点」切换按钮
pub(super) fn schedule_mode_button(
    mode: Signal<bool>,
    daily: bool,
    label: impl Fn() -> &'static str + Copy + 'static,
    test_id: &'static str,
) -> impl IntoElement {
    // 二选一的选择项，底座是 nsh/base 的 toggle：方向键在组内移动、Space 切换
    view().test_id(test_id).child(ui::choice_chip(
        label,
        move || mode.get() == daily,
        move |next: bool| {
            if next {
                mode.set(daily);
            }
        },
    ))
}

/// 循环周期配置：一个 NumberInput（底座 nsh/base 的 number_input，自带
/// 上下键步进、按住连发、min/max 钳制、spinbutton 角色）+ 快捷填入胶囊。
pub(super) fn render_interval_fields(
    locale: Signal<Locale>,
    custom_mins_str: Signal<String>,
    error_tip: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || strings(locale.get()).field_interval)
                        .text_size(px(font::LABEL))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view().flex_row().items_center().gap(px(3.0)).child(
                        view()
                            .test_id("custom-mins")
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(ui::step_button(
                                move || strings(locale.get()).dec_1m,
                                "-",
                                move || {
                                    let cur = custom_mins_str.get().parse::<u32>().unwrap_or(30);
                                    custom_mins_str.set(cur.saturating_sub(1).max(1).to_string());
                                    error_tip.set(None);
                                },
                            ))
                            .child(
                                view().w(px(48.0)).child(ui::text_field(
                                    move || strings(locale.get()).field_interval_a11y,
                                    "custom-mins-input",
                                    || "30",
                                    move || custom_mins_str.get(),
                                    move |text: &str| {
                                        let digits: String = text
                                            .chars()
                                            .filter(|c| c.is_ascii_digit())
                                            .take(4)
                                            .collect();
                                        custom_mins_str.set(digits);
                                        error_tip.set(None);
                                    },
                                )),
                            )
                            .child(ui::step_button(
                                move || strings(locale.get()).inc_1m,
                                "+",
                                move || {
                                    let cur = custom_mins_str.get().parse::<u32>().unwrap_or(30);
                                    custom_mins_str.set((cur + 1).min(1440).to_string());
                                    error_tip.set(None);
                                },
                            )),
                    ),
                ),
        )
        // 快捷填入：一组互斥的 toggle（方向键可在组内移动）；放不下时折行，
        // 不会被卡片右边缘裁掉。
        .child(
            view()
                .flex_col()
                .gap(px(3.0))
                .child(
                    text(move || strings(locale.get()).quick_presets)
                        .text_size(px(font::CAPTION))
                        .text_color(move || theme().muted_foreground),
                )
                .child(ui::choice_group_wrap(MINUTE_CHIPS.iter().map(
                    |&(label, mins)| {
                        ui::choice_chip(
                            move || label,
                            move || custom_mins_str.get() == mins.to_string(),
                            move |next: bool| {
                                if next {
                                    custom_mins_str.set(mins.to_string());
                                    error_tip.set(None);
                                }
                            },
                        )
                    },
                ))),
        )
}

/// 定点时刻配置：一个 TimeField（底座 nsh/base 的 time_field，分段编辑、
/// 上下键步进、读屏按时间段朗读）+ 常用时刻胶囊。
pub(super) fn render_daily_fields(
    locale: Signal<Locale>,
    custom_hour_str: Signal<String>,
    custom_minute_str: Signal<String>,
    error_tip: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap(px(3.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(move || strings(locale.get()).field_daily_time)
                        .text_size(px(font::LABEL))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view().test_id("custom-time").child(
                        time_field()
                            .value(move || {
                                time_of_day(&custom_hour_str.get(), &custom_minute_str.get())
                            })
                            .accessibility_label(strings(locale.get_untracked()).field_daily_time)
                            .on_change(move |value: &TimeOfDay| {
                                custom_hour_str.set(format!("{:02}", value.0.hour()));
                                custom_minute_str.set(format!("{:02}", value.0.minute()));
                                error_tip.set(None);
                            })
                            .w(px(76.0))
                            .h(px(size::CONTROL_MD))
                            .px(px(8.0))
                            .items_center()
                            .justify_center()
                            .rounded(px(radius::LG))
                            .bg(move || theme().background)
                            .border_1()
                            .border_color(move || FIELD_BORDER)
                            .focus_within(|s| s.border_color(ACCENT_GOLD))
                            .focus_visible(ui::focus_ring)
                            .segment_class("focus:bg-amber-100 dark:focus:bg-amber-950")
                            .segment_style(|s| {
                                s.px(px(3.0))
                                    .py(px(1.0))
                                    .rounded(px(radius::SM))
                                    .text_size(px(font::BODY))
                                    .text_color(ACCENT_GOLD_STRONG)
                            })
                            .separator_style(|s| {
                                s.text_size(px(font::BODY)).text_color(ACCENT_GOLD_STRONG)
                            }),
                    ),
                ),
        )
        // 常用定点时刻：同样是一组互斥 toggle，放不下时折行
        .child(
            view()
                .flex_col()
                .gap(px(3.0))
                .child(
                    text(move || strings(locale.get()).common_times)
                        .text_size(px(font::CAPTION))
                        .text_color(move || theme().muted_foreground),
                )
                .child(ui::choice_group_wrap(TIME_CHIPS.iter().map(
                    |&(label, hour, minute)| {
                        ui::choice_chip(
                            move || label,
                            move || {
                                custom_hour_str.get() == format!("{hour:02}")
                                    && custom_minute_str.get() == format!("{minute:02}")
                            },
                            move |next: bool| {
                                if next {
                                    custom_hour_str.set(format!("{hour:02}"));
                                    custom_minute_str.set(format!("{minute:02}"));
                                    error_tip.set(None);
                                }
                            },
                        )
                    },
                ))),
        )
}

/// 把「时 / 分」字符串解析成 TimeField 接受的时间；非法值交给它显示的空值。
fn time_of_day(hour: &str, minute: &str) -> Option<TimeOfDay> {
    let hour: u32 = hour.trim().parse().ok()?;
    let minute: u32 = minute.trim().parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    chrono::NaiveTime::from_hms_opt(hour, minute, 0).map(TimeOfDay)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::EngineConfig;
    use nsh_testing::Headless;

    #[component]
    fn DailyFieldsHost() -> impl IntoElement {
        let locale = signal(Locale::ZhCn);
        let hour = signal("12".to_string());
        let minute = signal("00".to_string());
        let error = signal(None);
        view()
            .w(px(320.0))
            .p(px(12.0))
            .child(render_daily_fields(locale, hour, minute, error))
            .child(text(move || format!("STATE:{}:{}", hour.get(), minute.get())))
    }

    #[test]
    fn daily_time_field_is_editable_and_syncs_with_chips() {
        let config = EngineConfig {
            viewport: Size::new(Points(320.0), Points(240.0)),
            ..EngineConfig::new(nsh_testing::windowed_root::<DailyFieldsHost>())
        };
        let mut app = Headless::start(config).expect("Headless started");
        app.wait_for("每天提醒时间").unwrap();
        assert!(app.screen().shows("STATE:12:00"));

        // 1. 点击 18:30 快捷胶囊，TimeField 应同步显示 18:30
        app.press("18:30").unwrap();
        assert!(app.screen().shows("STATE:18:30"));
        assert!(app.screen().shows("18"));
        assert!(app.screen().shows("30"));

        // 2. 点击小时段并用上下键步进、直接键入数字，均应更新显示与状态
        app.press("18").unwrap();
        app.press_key("up").unwrap();
        assert!(app.screen().shows("STATE:19:30"));
        assert!(app.screen().shows("19"));

        app.type_text("每天提醒时间", "0945").unwrap();
        assert!(app.screen().shows("STATE:09:45"));
        assert!(app.screen().shows("09"));
        assert!(app.screen().shows("45"));
    }
}
