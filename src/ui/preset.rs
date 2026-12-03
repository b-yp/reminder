//! 常用模板卡片：展示用户保存的常用提醒，点击回填到「新增提醒」表单，右侧支持取消常用。

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::focus::focus_ring;
use super::tokens::{font, motion, radius};
use crate::i18n::{Locale, favorite_remove_a11y};
use crate::icons;

/// 常用模板卡片：左侧主体点击回填表单，右侧「×」按钮用于取消常用。
pub fn favorite_card(
    locale: Locale,
    name: String,
    badge: String,
    icon_key: String,
    on_select: impl Fn() + 'static,
    on_remove: impl Fn() + 'static,
) -> impl IntoElement {
    let label_for_select = name.clone();
    let label_for_remove = favorite_remove_a11y(locale, &name);

    view()
        .w_full()
        .rounded(px(radius::LG))
        .flex_row()
        .items_center()
        .bg(move || theme().secondary)
        .border_1()
        .border_color(move || theme().border)
        .child(
            button()
                .accessibility_label(label_for_select)
                .flex_1()
                .min_w(px(0.0))
                .px(px(7.0))
                .py(px(5.0))
                .rounded_l(px(radius::LG))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .hover(move |s| s.bg(move || theme().muted))
                .active(|s| s.scale(0.99).opacity(0.9))
                .focus_visible(focus_ring)
                .transition_colors()
                .transition_transform()
                .duration(move || if reduce_motion() { 0.0_f32 } else { motion::FAST })
                .on_press(move || on_select())
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(icons::icon_svg(
                            icons::get_icon_markup(&icon_key),
                            12.0,
                            icons::get_item_adaptive(&icon_key),
                        ))
                        .child(
                            text(name)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(font::LABEL))
                                .text_color(move || theme().foreground)
                                .truncate(),
                        ),
                )
                .child(
                    view()
                        .flex_shrink_0()
                        .px(px(4.0))
                        .py(px(1.5))
                        .rounded(px(radius::SM))
                        .bg(move || theme().muted)
                        .child(
                            text(badge)
                                .text_size(px(font::CAPTION))
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
        .child(
            button()
                .accessibility_label(label_for_remove)
                .flex_shrink_0()
                .w(px(22.0))
                .h(px(24.0))
                .mr(px(2.0))
                .rounded(px(radius::MD))
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(move || theme().muted))
                .active(|s| s.scale(0.94).opacity(0.85))
                .focus_visible(focus_ring)
                .transition_colors()
                .transition_transform()
                .duration(move || if reduce_motion() { 0.0_f32 } else { motion::FAST })
                .on_press(move || on_remove())
                .child(icons::icon_svg(icons::ICON_X, 10.0, move || {
                    theme().muted_foreground
                })),
        )
}
