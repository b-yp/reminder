//! 「常用」页签视图：展示用户收藏的常用提醒模板列表与空状态引导。
//!
//! 点击卡片通过 `on_select` 回填到「新增提醒」表单（方案 A），
//! 右侧「×」按钮直接取消常用。

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::app::AppCtx;
use crate::i18n::{Locale, strings};
use crate::icons;
use crate::model::FavoriteTemplate;
use crate::ui;
use crate::ui::tokens::{font, radius, space};

/// 渲染「常用」页签内容：有收藏时展示模板列表，为空时展示引导与快捷返回按钮。
pub(crate) fn render(
    app: AppCtx,
    on_select: impl Fn(FavoriteTemplate) + Copy + 'static,
    on_go_add: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let AppCtx {
        favorites,
        locale,
        ..
    } = app;

    view()
        .w_full()
        .p(px(space::GAP))
        .rounded(px(radius::LG))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .flex_col()
        .gap(px(5.0))
        .child(
            when(
                move || favorites.with(|list| list.is_empty()),
                move || render_empty(locale, on_go_add),
            )
            .otherwise(move || {
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(move || strings(locale.get()).favorites_title)
                                    .text_size(px(font::LABEL))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .child(
                                text(move || strings(locale.get()).favorites_hint)
                                    .text_size(px(font::CAPTION))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex_col()
                            .gap(px(4.5))
                            .child(each(
                                favorites,
                                |fav| fav.name.clone(),
                                move |fav_sig, _| {
                                    let fav = fav_sig.get_untracked();
                                    let name_for_remove = fav.name.clone();
                                    let badge = fav.badge();
                                    let icon = fav.icon.clone();
                                    let name = fav.name.clone();
                                    ui::favorite_card(
                                        locale.get_untracked(),
                                        name,
                                        badge,
                                        icon,
                                        move || on_select(fav_sig.get()),
                                        move || app.remove_favorite(&name_for_remove),
                                    )
                                },
                            )),
                    )
            }),
        )
}

/// 暂无常用模板时的空状态引导
fn render_empty(locale: Signal<Locale>, on_go_add: impl Fn() + Copy + 'static) -> impl IntoElement {
    view()
        .w_full()
        .py(px(18.0))
        .px(px(10.0))
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::SNUG))
        .child(
            view()
                .w(px(30.0))
                .h(px(30.0))
                .rounded_full()
                .bg(move || theme().muted)
                .items_center()
                .justify_center()
                .child(icons::icon_svg(icons::ICON_STAR, 14.0, move || {
                    theme().muted_foreground
                })),
        )
        .child(
            text(move || strings(locale.get()).favorites_empty_title)
                .text_size(px(font::BODY))
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || strings(locale.get()).favorites_empty_subtitle)
                .text_size(px(font::CAPTION))
                .text_color(move || theme().muted_foreground),
        )
        .child(view().pt(px(2.0)).child(ui::text_button(
            move || strings(locale.get()).favorites_empty_cta,
            false,
            on_go_add,
        )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Schedule;
    use crate::storage::AppState;

    #[component]
    fn FavoritesHost() -> impl IntoElement {
        let selected = signal(Option::<String>::None);
        let app = AppCtx::new(AppState {
            favorites: vec![FavoriteTemplate {
                name: "番茄专注".to_string(),
                icon: "clock".to_string(),
                interval_mins: 25,
                schedule: Schedule::Interval,
            }],
            ..Default::default()
        });
        view()
            .w(px(320.0))
            .h(px(360.0))
            .flex_col()
            .child(render(
                app,
                move |fav| selected.set(Some(fav.name)),
                || {},
            ))
            .child(text(move || selected.get().unwrap_or_default()))
    }

    #[test]
    fn test_favorite_select_and_remove_headless() {
        use nsh_engine::{EngineConfig, Points, Root, Size};
        use nsh_testing::Headless;

        let config = EngineConfig {
            viewport: Size::new(Points(320.0), Points(360.0)),
            ..EngineConfig::new(Root::of::<FavoritesHost>())
        };
        let mut app = Headless::start(config).expect("Headless started");
        app.wait_for("番茄专注").unwrap();
        assert!(app.screen().shows("25m"));

        // 1. 点击卡片回填：回调收到模板名
        app.press("role:button[番茄专注]").unwrap();
        app.wait_for("番茄专注").unwrap();

        // 2. 点击取消常用按钮：列表变空并显示空状态引导
        app.press("role:button[取消常用 番茄专注]").unwrap();
        app.wait_for("暂无常用提醒").unwrap();
        assert!(app.screen().shows("暂无常用提醒"));
    }
}
