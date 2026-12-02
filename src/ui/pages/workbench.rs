//! Workbench view: combines Scratchpad, App Rules, and Dictionary under clean inner sub-pills.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px};

use crate::ui::components::{quiet_meta, sub_pill_button};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{RightLangView, WorkbenchSubTab};

/// Renders the Workbench page with inner sub-pills for Scratchpad, App Rules, and Dictionary.
pub fn render(view: &RightLangView, t: ThemeTokens, cx: &mut Context<RightLangView>) -> AnyElement {
    let lang = view.config.ui_language;
    let sub_tabs = [
        (
            WorkbenchSubTab::Scratchpad,
            tr(lang, "Scratchpad", "กระดานทดลอง"),
        ),
        (WorkbenchSubTab::Rules, tr(lang, "App Rules", "กฎแอปพลิเคชัน")),
        (
            WorkbenchSubTab::Dictionary,
            tr(lang, "Dictionary", "พจนานุกรม"),
        ),
    ];

    let sub_meta = match view.workbench_tab {
        WorkbenchSubTab::Scratchpad => String::from(tr(lang, "Live tester", "ทดสอบสด")),
        WorkbenchSubTab::Rules => format!(
            "{} {}",
            view.config.app_rules.len(),
            tr(lang, "rules", "กฎ")
        ),
        WorkbenchSubTab::Dictionary => format!(
            "{} {}",
            view.config.dictionary.len(),
            tr(lang, "custom", "กำหนดเอง")
        ),
    };

    let content = match view.workbench_tab {
        WorkbenchSubTab::Scratchpad => super::scratchpad::render(view, t, cx),
        WorkbenchSubTab::Rules => super::rules::render(view, t, cx),
        WorkbenchSubTab::Dictionary => super::dictionary::render(view, t, cx),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(div().flex().items_center().gap(px(4.0)).children(
                    sub_tabs.into_iter().enumerate().map(|(idx, (tab, label))| {
                        let active = view.workbench_tab == tab;
                        sub_pill_button(
                            ("workbench-subtab", idx),
                            label,
                            active,
                            t,
                            cx.listener(move |this, _ev, _win, cx| {
                                this.workbench_tab = tab;
                                cx.notify();
                            }),
                        )
                    }),
                ))
                .child(quiet_meta(sub_meta, t)),
        )
        .child(content)
        .into_any_element()
}
