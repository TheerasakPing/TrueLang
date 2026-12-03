//! App Rules view: per-application policy table and foreground capture, sized for 480px width.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::models::{AppAction, LayoutId, UiLanguage};
use crate::ui::components::{
    StatusTone, action_button, keycap, quiet_meta, section_header, status_badge, table_header,
    table_row, telemetry_card, text_input_box, toggle_switch,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{ActiveInput, RuleActionDraft, TrueLangView};

/// Renders the App Rules sub-page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_add_rule_panel(view, t, cx))
        .child(render_rules_table(view, t, cx))
        .into_any_element()
}

fn render_rule_action_pills(
    view: &TrueLangView,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let force_thai_layout = match view.rule_action_draft {
        RuleActionDraft::ForceThai(layout) => layout,
        _ => view.config.active_thai_layout,
    };
    let force_thai_label = format!(
        "{} {}",
        tr(lang, "Force", "บังคับ"),
        force_thai_layout.short_code()
    );
    let drafts = [
        (
            RuleActionDraft::AutoSwitch,
            String::from(tr(lang, "AutoSwitch", "สลับอัตโนมัติ")),
        ),
        (
            RuleActionDraft::ForceEn,
            String::from(tr(lang, "Force EN", "บังคับ EN")),
        ),
        (
            RuleActionDraft::ForceThai(force_thai_layout),
            force_thai_label,
        ),
        (
            RuleActionDraft::Exclude,
            String::from(tr(lang, "Exclude", "ยกเว้น")),
        ),
    ];

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .children(drafts.into_iter().enumerate().map(|(idx, (draft, label))| {
            let active = matches!(
                (view.rule_action_draft, draft),
                (RuleActionDraft::AutoSwitch, RuleActionDraft::AutoSwitch)
                    | (RuleActionDraft::ForceEn, RuleActionDraft::ForceEn)
                    | (RuleActionDraft::ForceThai(_), RuleActionDraft::ForceThai(_))
                    | (RuleActionDraft::Exclude, RuleActionDraft::Exclude)
            );
            div()
                .id(("rule-draft-action", idx))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    this.rule_action_draft = match (this.rule_action_draft, draft) {
                        (RuleActionDraft::ForceThai(current), RuleActionDraft::ForceThai(_)) => {
                            let next = match current {
                                LayoutId::ThKedmanee => LayoutId::ThPattachote,
                                LayoutId::ThPattachote => LayoutId::ThManoonchai,
                                _ => LayoutId::ThKedmanee,
                            };
                            RuleActionDraft::ForceThai(next)
                        }
                        _ => draft,
                    };
                    cx.notify();
                }))
                .child(keycap(label, active, t))
        }))
        .into_any_element()
}

fn render_add_rule_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(section_header(
                    tr(lang, "Add application policy", "เพิ่มกฎสำหรับแอปพลิเคชัน"),
                    Some(
                        tr(
                            lang,
                            "Override behavior per executable",
                            "กำหนดการทำงานเฉพาะโปรแกรม (.exe)",
                        )
                        .into(),
                    ),
                    t,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(action_button(
                            "rules-add-recommended",
                            tr(lang, "Add Recommended", "เพิ่มแอปแนะนำ"),
                            false,
                            t,
                            cx.listener(|this, _ev, _win, cx| {
                                this.add_recommended_app_rules(cx);
                            }),
                        ))
                        .child(action_button(
                            "rules-capture-fg",
                            tr(lang, "Capture app", "จับหน้าต่างปัจจุบัน"),
                            false,
                            t,
                            cx.listener(|this, _ev, _win, cx| {
                                this.capture_foreground_app(cx);
                            }),
                        )),
                ),
        )
        .child(text_input_box(
            "rule-process-input",
            &view.rule_process_input,
            tr(
                lang,
                "Process name (e.g. code.exe, slack.exe)",
                "ชื่อโปรเซส (เช่น code.exe, slack.exe)",
            ),
            view.active_input == ActiveInput::RuleProcessName,
            false,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::RuleProcessName, win, cx);
            }),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(render_rule_action_pills(view, lang, t, cx))
                .child(action_button(
                    "rules-add-btn",
                    tr(lang, "Add", "เพิ่ม"),
                    true,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.add_app_rule(cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_rules_table(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let mut panel = telemetry_card(t).flex().flex_col().overflow_hidden().child(
        div()
            .px(px(8.0))
            .py(px(5.0))
            .flex()
            .items_center()
            .justify_between()
            .child(section_header(
                tr(lang, "Configured policies", "กฎที่ตั้งค่าไว้"),
                None,
                t,
            ))
            .child(quiet_meta(
                format!(
                    "{} {}",
                    view.config.app_rules.len(),
                    tr(lang, "rules", "กฎ")
                ),
                t,
            )),
    );

    if view.config.app_rules.is_empty() {
        panel = panel.child(
            div()
                .px(px(8.0))
                .py(px(5.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(tr(
                    lang,
                    "No application rules added yet.",
                    "ยังไม่มีกฎสำหรับแอปพลิเคชัน",
                )),
        );
    } else {
        panel = panel
            .child(table_header(
                &[
                    (tr(lang, "Process", "โปรเซส"), None),
                    (tr(lang, "Policy", "นโยบาย"), Some(112.0)),
                    (tr(lang, "Controls", "ควบคุม"), Some(96.0)),
                ],
                t,
            ))
            .children(
                view.config
                    .app_rules
                    .iter()
                    .enumerate()
                    .map(|(idx, rule)| render_rule_row(idx, rule, lang, t, cx)),
            );
    }

    panel.into_any_element()
}

fn render_rule_row(
    idx: usize,
    rule: &crate::models::AppRule,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let (action_label, action_tone) = match rule.action {
        AppAction::Exclude => (String::from(tr(lang, "Exclude", "ยกเว้น")), StatusTone::Warn),
        AppAction::ForceLayout(layout) => (
            format!("{} {}", tr(lang, "Force", "บังคับ"), layout.short_code()),
            StatusTone::Accent,
        ),
        AppAction::AutoSwitch(true) => (
            String::from(tr(lang, "AutoSwitch", "สลับอัตโนมัติ")),
            StatusTone::Ok,
        ),
        AppAction::AutoSwitch(false) => (
            String::from(tr(lang, "Manual", "กำหนดเอง")),
            StatusTone::Neutral,
        ),
    };

    table_row(("rule-row", idx), t)
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_xs()
                .text_color(rgb(t.text_primary))
                .child(rule.process_name.clone()),
        )
        .child(
            div()
                .w(px(112.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(status_badge(action_label, action_tone, t)),
        )
        .child(
            div()
                .w(px(96.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(2.0))
                .child(toggle_switch(
                    ("rule-toggle", idx),
                    rule.enabled,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.toggle_app_rule(idx, cx);
                    }),
                ))
                .child(action_button(
                    ("rule-delete", idx),
                    tr(lang, "Del", "ลบ"),
                    false,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.delete_app_rule(idx, cx);
                    }),
                )),
        )
        .into_any_element()
}
