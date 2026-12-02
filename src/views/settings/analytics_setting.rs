//! 匿名使用统计设置区：允许用户随时关闭 Aptabase 统计上报，关闭后立即停止采集与发送。

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::app::AppCtx;
use crate::icons;
use crate::theme_mode::ACCENT_GOLD_STRONG;
use crate::ui;
use crate::ui::tokens::font;

/// 匿名使用统计设置区（使用情况开关 + 隐私说明）
pub fn render(app: AppCtx) -> impl IntoElement {
    let analytics_enabled = app.analytics_enabled;

    view()
        .flex_col()
        .gap(px(4.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(icons::icon_svg(
                            icons::ICON_ACTIVITY,
                            12.0,
                            ACCENT_GOLD_STRONG,
                        ))
                        .child(
                            text("匿名使用统计")
                                .text_size(px(font::TITLE))
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(ui::setting_switch(
                    analytics_enabled,
                    false,
                    "匿名使用统计",
                    move |next| {
                        analytics_enabled.set(next);
                        crate::analytics::set_enabled(next);
                        app.save();
                    },
                )),
        )
        .child(
            text(move || {
                if analytics_enabled.get() {
                    "仅上报匿名启停与交互统计，不含提醒标题或个人内容"
                } else {
                    "已关闭，不再发送任何统计事件"
                }
            })
            .text_size(px(font::CAPTION))
            .text_color(move || theme().muted_foreground),
        )
}
