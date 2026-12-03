//! 「新建提醒」抽屉：新增提醒 / 常用两个页签，含草稿复位、
//! 循环周期与每天定点两套表单、图标主题选择与常用模板回填。

use nsh_base::{collapsible, theme};
use nsh_core::prelude::*;

use crate::app::AppCtx;
use crate::constants::{
    DRAFT_HOUR, DRAFT_ICON, DRAFT_MINS, DRAFT_MINUTE, ICON_CHOICES_FOCUS, ICON_CHOICES_LIFE,
};
use crate::i18n::{icon_label, strings};
use crate::icons;
use crate::localtime;
use crate::model::{FavoriteTemplate, ReminderItem, Schedule, insert_item_at_top};
use crate::theme_mode::ACCENT_DANGER_FG;
use crate::ui;
use crate::ui::tokens::{font, radius, space};
use crate::views::presets;

mod fields;
use fields::{render_daily_fields, render_interval_fields, schedule_mode_button};

/// 「新建提醒」抽屉的页签与表单草稿。
///
/// 默认值只在这里写一份：首次打开与之后每次重新打开都回到同一份初始状态，
/// 复位逻辑（[`AddDraft::reset`]）不会再和 `signal(...)` 的初始值各写一遍。
#[derive(Clone, Copy)]
struct AddDraft {
    /// 当前页签：false = 新增提醒，true = 常用
    tab_favorites: Signal<bool>,
    name: Signal<String>,
    /// 循环周期（分钟）
    mins: Signal<String>,
    /// 提醒方式：false = 循环周期，true = 每天定点
    daily: Signal<bool>,
    hour: Signal<String>,
    minute: Signal<String>,
    icon: Signal<String>,
    /// 提交时是否同时保存为常用模板
    save_favorite: Signal<bool>,
    error: Signal<Option<String>>,
}

impl Default for AddDraft {
    fn default() -> Self {
        Self {
            tab_favorites: signal(false),
            name: signal(String::new()),
            mins: signal(DRAFT_MINS.to_string()),
            daily: signal(false),
            hour: signal(DRAFT_HOUR.to_string()),
            minute: signal(DRAFT_MINUTE.to_string()),
            icon: signal(DRAFT_ICON.to_string()),
            save_favorite: signal(false),
            error: signal(None),
        }
    }
}

impl AddDraft {
    /// 回到「干净首屏」：新增提醒页签、空名称、默认周期/时刻/图标、无错误提示
    fn reset(&self) {
        self.tab_favorites.set(false);
        self.name.set(String::new());
        self.mins.set(DRAFT_MINS.to_string());
        self.daily.set(false);
        self.hour.set(DRAFT_HOUR.to_string());
        self.minute.set(DRAFT_MINUTE.to_string());
        self.icon.set(DRAFT_ICON.to_string());
        self.save_favorite.set(false);
        self.error.set(None);
    }

    /// 将选中的常用模板回填到「新增提醒」表单，并切回表单页以便微调后开启
    fn apply_favorite(&self, fav: FavoriteTemplate) {
        self.name.set(fav.name);
        self.icon.set(fav.icon);
        match fav.schedule {
            Schedule::Interval => {
                self.daily.set(false);
                self.mins.set(fav.interval_mins.max(1).to_string());
            }
            Schedule::Daily { hour, minute } => {
                self.daily.set(true);
                self.hour.set(format!("{hour:02}"));
                self.minute.set(format!("{minute:02}"));
            }
        }
        self.save_favorite.set(false);
        self.error.set(None);
        self.tab_favorites.set(false);
    }
}

/// 新建提醒抽屉（点击加号展开，默认「新增提醒」表单，可切换到「常用」模板库）。
///
/// 每次打开都从「新增提醒」和空草稿开始；收起时保持原样，
/// 所以收起动画里不会先闪换页签。
pub fn render(app: AppCtx) -> impl IntoElement {
    let AppCtx {
        show_add: show,
        add_reset,
        items,
        locale,
        ..
    } = app;
    let on_save = move || app.save();
    let draft = AddDraft::default();

    // 打开（或空列表入口强制）时复位。`add_reset` 只用来订阅：
    // 抽屉已打开时 `show` 不变，靠它把页签和草稿拉回干净首屏。
    effect(move || {
        let _ = add_reset.get();
        if show.get() {
            draft.reset();
        }
    });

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
            // 顶部分段选择：【新增提醒】与【常用】
            .child(ui::choice_group(
                [false, true].into_iter().map(|is_favorites| {
                    ui::segment_toggle(
                        move || {
                            let s = strings(locale.get());
                            if is_favorites { s.tab_favorites } else { s.tab_new }
                        },
                        if is_favorites {
                            icons::ICON_STAR
                        } else {
                            icons::ICON_EDIT
                        },
                        move || draft.tab_favorites.get() == is_favorites,
                        move |next: bool| {
                            if next {
                                draft.tab_favorites.set(is_favorites);
                                draft.error.set(None);
                            }
                        },
                    )
                }),
            ))
            // 模式切换区：新增提醒表单 vs 常用模板库
            .child(
                when(
                    move || !draft.tab_favorites.get(),
                    move || {
                        view()
                            .w_full()
                        .p(px(space::GAP))
                        .rounded(px(radius::LG))
                        .bg(move || theme().card)
                        .border_1()
                        .border_color(move || theme().border)
                        .flex_col()
                        .gap(px(space::SNUG))
                        // Field 1: 提醒名称
                        .child(
                            view()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    text(move || strings(locale.get()).field_name)
                                        .text_size(px(font::LABEL))
                                        .text_color(move || theme().muted_foreground),
                                )
                                .child(
                                    view().w_full().child(ui::text_field(
                                        move || strings(locale.get()).field_name,
                                        "custom-name",
                                        move || strings(locale.get()).field_name_placeholder,
                                        move || draft.name.get(),
                                        move |text: &str| {
                                            draft.name.set(text.to_string());
                                            draft.error.set(None);
                                        },
                                    )),
                                ),
                        )
                        // Field 2: 提醒方式（循环周期 / 每天定点）+ 具体时刻
                        .child(
                            view()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            text(move || strings(locale.get()).field_schedule)
                                                .text_size(px(font::LABEL))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(3.0))
                                                .child(schedule_mode_button(
                                                    draft.daily,
                                                    false,
                                                    move || strings(locale.get()).mode_interval,
                                                    "schedule-mode-interval",
                                                ))
                                                .child(schedule_mode_button(
                                                    draft.daily,
                                                    true,
                                                    move || strings(locale.get()).mode_daily,
                                                    "schedule-mode-daily",
                                                )),
                                        ),
                                )
                                .child(
                                    when(
                                        move || draft.daily.get(),
                                        move || {
                                            render_daily_fields(
                                                locale,
                                                draft.hour,
                                                draft.minute,
                                                draft.error,
                                            )
                                        },
                                    )
                                    .otherwise(move || {
                                        render_interval_fields(locale, draft.mins, draft.error)
                                    }),
                                ),
                        )
                        // Field 3: 图标分类与高光色（16 种丰富主题，两排 8 列精致排布）
                        .child(
                            view()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    text(move || strings(locale.get()).field_icon)
                                        .text_size(px(font::LABEL))
                                        .text_color(move || theme().muted_foreground),
                                )
                                // 16 个图标 = 一个 toggle 组，两排铺开
                                .child(ui::choice_grid([
                                    view().flex_row().items_center().justify_between().children(
                                        ICON_CHOICES_LIFE.iter().copied().map(|(ic, _)| {
                                            ui::icon_choice(
                                                ic,
                                                move || icon_label(locale.get(), ic),
                                                move || draft.icon.get() == ic,
                                                move |next: bool| {
                                                    if next {
                                                        draft.icon.set(ic.to_string())
                                                    }
                                                },
                                            )
                                        }),
                                    ),
                                    view().flex_row().items_center().justify_between().children(
                                        ICON_CHOICES_FOCUS.iter().copied().map(|(ic, _)| {
                                            ui::icon_choice(
                                                ic,
                                                move || icon_label(locale.get(), ic),
                                                move || draft.icon.get() == ic,
                                                move |next: bool| {
                                                    if next {
                                                        draft.icon.set(ic.to_string())
                                                    }
                                                },
                                            )
                                        }),
                                    ),
                                ])),
                        )
                        // 同时存为常用模板开关
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    text(move || strings(locale.get()).save_as_favorite)
                                        .text_size(px(font::LABEL))
                                        .text_color(move || theme().muted_foreground),
                                )
                                .child(ui::setting_switch(
                                    draft.save_favorite,
                                    false,
                                    move || strings(locale.get()).save_as_favorite,
                                    move |next| draft.save_favorite.set(next),
                                )),
                        )
                        // 表单错误：紧挨提交按钮，说明「刚才那一下为什么没成」；
                        // 不再挂在名称标签右侧冒充名称的错误。
                        .child(when(
                            move || draft.error.get().is_some(),
                            move || {
                                text(move || draft.error.get().unwrap_or_default())
                                    .text_size(px(font::LABEL))
                                    .text_color(move || ACCENT_DANGER_FG)
                            },
                        ))
                        // Field 4: 底部操作栏
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .pt(px(2.0))
                                .child(ui::text_button(
                                    move || strings(locale.get()).collapse,
                                    false,
                                    move || {
                                        show.set(false);
                                    },
                                ))
                                .child(view().test_id("custom-submit").child(ui::text_button(
                                    move || strings(locale.get()).submit_add,
                                    true,
                                    move || {
                                        let s = strings(locale.get_untracked());
                                        let name = draft.name.get().trim().to_string();
                                        if name.is_empty() {
                                            draft.error.set(Some(s.err_empty_name.to_string()));
                                            return;
                                        }
                                        // 按当前模式解析出计时方式
                                        let (schedule, interval_mins) = if draft.daily.get() {
                                            let hour = match draft.hour.get().trim().parse::<u32>()
                                            {
                                                Ok(hour) if hour <= 23 => hour,
                                                _ => {
                                                    draft.error.set(Some(
                                                        s.err_hour_range.to_string(),
                                                    ));
                                                    return;
                                                }
                                            };
                                            let minute =
                                                match draft.minute.get().trim().parse::<u32>() {
                                                    Ok(minute) if minute <= 59 => minute,
                                                    _ => {
                                                        draft.error.set(Some(
                                                            s.err_minute_range.to_string(),
                                                        ));
                                                        return;
                                                    }
                                                };
                                            (Schedule::daily(hour, minute), 0)
                                        } else {
                                            let mins = match draft.mins.get().trim().parse::<u32>()
                                            {
                                                Ok(mins) if mins > 0 => mins,
                                                _ => {
                                                    draft.error.set(Some(
                                                        s.err_invalid_mins.to_string(),
                                                    ));
                                                    return;
                                                }
                                            };
                                            if mins > 1440 {
                                                draft.error.set(Some(
                                                    s.err_max_mins.to_string(),
                                                ));
                                                return;
                                            }
                                            (Schedule::Interval, mins)
                                        };
                                        if items.with(|list| list.iter().any(|x| x.name == name)) {
                                            draft.error.set(Some(s.err_duplicate_name.to_string()));
                                            return;
                                        }
                                        let now = localtime::now();
                                        let icon = draft.icon.get();
                                        let item = match schedule {
                                            Schedule::Interval => {
                                                ReminderItem::new(&name, &icon, interval_mins * 60)
                                            }
                                            Schedule::Daily { hour, minute } => {
                                                ReminderItem::new_daily(
                                                    &name,
                                                    &icon,
                                                    u32::from(hour),
                                                    u32::from(minute),
                                                    &now,
                                                )
                                            }
                                        };
                                        items.update(|list| {
                                            ui::animate_rows();
                                            insert_item_at_top(list, item);
                                        });
                                        if draft.save_favorite.get() {
                                            app.add_favorite(FavoriteTemplate {
                                                name,
                                                icon,
                                                interval_mins,
                                                schedule,
                                            });
                                        }
                                        on_save();
                                        show.set(false);
                                    },
                                ))),
                        )
                })
                .otherwise(move || {
                    presets::render(
                        app,
                        move |fav| draft.apply_favorite(fav),
                        move || draft.tab_favorites.set(false),
                    )
                }),
            ),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_input_element() {
        use nsh_core::element::input;
        let _ = input().placeholder("测试输入");
    }

    #[test]
    fn placeholder_updates_when_locale_changes() {
        use crate::app::AppCtx;
        use crate::i18n::{Locale, strings};
        use crate::storage::AppState;
        use nsh_core::prelude::*;
        use nsh_engine::{EngineConfig, Points, Root, Size};
        use nsh_testing::Headless;

        #[component]
        fn AddDrawerHost() -> impl IntoElement {
            let app = AppCtx::new(AppState {
                locale: Locale::ZhCn,
                ..Default::default()
            });
            app.show_add.set(true);
            view()
                .w(px(320.0))
                .h(px(640.0))
                .child(super::render(app))
                .child(nsh_base::button().on_press(move || app.locale.set(Locale::En)).child(text("SwitchToEn")))
        }

        let config = EngineConfig {
            viewport: Size::new(Points(320.0), Points(640.0)),
            ..EngineConfig::new(Root::of::<AddDrawerHost>())
        };
        let mut app = Headless::start(config).expect("Headless started");
        app.wait_for(strings(Locale::ZhCn).field_name_placeholder)
            .unwrap();

        app.press("SwitchToEn").unwrap();
        app.wait_for(strings(Locale::En).field_name_placeholder)
            .unwrap();
    }
}
