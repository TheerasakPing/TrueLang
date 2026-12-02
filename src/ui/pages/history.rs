//! History view: filterable correction log with source pills, sequence IDs, layout pairs, and actions.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px, rgb};

use crate::models::{CorrectionEvent, CorrectionSource, DictionaryKind};
use crate::ui::components::{
    StatusTone, action_button, quiet_meta, status_badge, sub_pill_button, table_header, table_row,
    telemetry_card,
};
use crate::ui::i18n::t as tr;
use crate::ui::pages::overview::source_pill_meta;
use crate::ui::theme::ThemeTokens;
use crate::ui::{HistoryFilter, TrueLangView};

/// Renders the History page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    let filtered: Vec<&CorrectionEvent> = view
        .stats
        .recent_history
        .iter()
        .rev()
        .filter(|ev| match view.history_filter {
            HistoryFilter::All => true,
            HistoryFilter::Auto => ev.source == CorrectionSource::AutoSwitch && !ev.undone,
            HistoryFilter::Hotkey => matches!(
                ev.source,
                CorrectionSource::HotkeyLastWord | CorrectionSource::HotkeySelection
            ),
            HistoryFilter::CapsLock => ev.source == CorrectionSource::CapsLockFix,
            HistoryFilter::Undone => ev.undone,
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_filter_bar(view, filtered.len(), t, cx))
        .child(render_history_table(view, &filtered, t, cx))
        .into_any_element()
}

fn render_filter_bar(
    view: &TrueLangView,
    match_count: usize,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let filters = [
        (HistoryFilter::All, tr(lang, "All", "ทั้งหมด")),
        (HistoryFilter::Auto, tr(lang, "Auto", "อัตโนมัติ")),
        (HistoryFilter::Hotkey, tr(lang, "Hotkey", "คีย์ลัด")),
        (HistoryFilter::CapsLock, "Caps"),
        (HistoryFilter::Undone, tr(lang, "Undone", "เลิกทำ")),
    ];

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .children(
                    filters
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (filter, label))| {
                            let active = view.history_filter == filter;
                            sub_pill_button(
                                ("history-filter", idx),
                                label,
                                active,
                                t,
                                cx.listener(move |this, _ev, _win, cx| {
                                    this.history_filter = filter;
                                    cx.notify();
                                }),
                            )
                        }),
                ),
        )
        .child(status_badge(
            format!("{match_count}"),
            StatusTone::Neutral,
            t,
        ))
        .into_any_element()
}

fn render_history_table(
    view: &TrueLangView,
    events: &[&CorrectionEvent],
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let mut card = telemetry_card(t).flex().flex_col().overflow_hidden();

    if events.is_empty() {
        card = card.child(
            div()
                .px(px(8.0))
                .py(px(5.0))
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(tr(
                    lang,
                    "No correction events match this filter.",
                    "ไม่มีรายการแก้ไขที่ตรงกับตัวกรองนี้",
                )))
                .child(quiet_meta(
                    format!(
                        "{} {}",
                        view.stats.recent_history.len(),
                        tr(lang, "total", "ทั้งหมด")
                    ),
                    t,
                )),
        );
        return card.into_any_element();
    }

    card = card
        .child(table_header(
            &[
                (tr(lang, "Src", "ที่มา"), Some(58.0)),
                ("#", Some(32.0)),
                (tr(lang, "Original -> Converted", "ต้นฉบับ -> ที่แปลงแล้ว"), None),
                (tr(lang, "Layout", "แป้นพิมพ์"), Some(64.0)),
                (tr(lang, "Actions", "จัดการ"), Some(112.0)),
            ],
            t,
        ))
        .children(
            events
                .iter()
                .take(40)
                .map(|ev| render_history_row(view, ev, t, cx)),
        );

    card.into_any_element()
}

fn render_history_row(
    view: &TrueLangView,
    ev: &CorrectionEvent,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let (badge_label, badge_tone) = source_pill_meta(ev.source, ev.undone, lang);
    let event_id = ev.id;
    let is_undone = ev.undone;
    let orig = ev.original.clone();
    let conv_copy = ev.converted.clone();
    let already_ignored = view
        .config
        .dictionary
        .iter()
        .any(|d| d.kind == DictionaryKind::Ignore && d.trigger == orig);
    let layout_pair = format!(
        "{}->{}",
        ev.from_layout.short_code(),
        ev.to_layout.short_code()
    );

    let mut actions = div()
        .w(px(112.0))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(2.0));

    if !is_undone {
        actions = actions.child(action_button(
            ("hist-undo", event_id),
            tr(lang, "Undo", "เลิกทำ"),
            false,
            t,
            cx.listener(move |this, _ev, _win, cx| {
                this.undo_correction(event_id, cx);
            }),
        ));
    }
    if !already_ignored {
        let orig_for_ignore = orig.clone();
        actions = actions.child(action_button(
            ("hist-ignore", event_id),
            tr(lang, "Ign", "ละเว้น"),
            false,
            t,
            cx.listener(move |this, _ev, _win, cx| {
                this.add_ignored_word(&orig_for_ignore, cx);
            }),
        ));
    }
    let copied_notice = tr(lang, "Copied conversion", "คัดลอกผลลัพธ์แล้ว");
    actions = actions.child(action_button(
        ("hist-copy", event_id),
        tr(lang, "Copy", "คัดลอก"),
        false,
        t,
        cx.listener(move |this, _ev, _win, cx| {
            this.copy_to_clipboard(conv_copy.clone(), copied_notice, cx);
        }),
    ));

    table_row(("hist-row", event_id), t)
        .child(
            div()
                .w(px(58.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(status_badge(badge_label, badge_tone, t)),
        )
        .child(
            div()
                .w(px(32.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(format!("#{event_id}")),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .items_center()
                .gap(px(2.0))
                .overflow_hidden()
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(orig))
                .child(div().text_xs().text_color(rgb(t.text_muted)).child("->"))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(ev.converted.clone()),
                ),
        )
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(t.text_secondary))
                .child(layout_pair),
        )
        .child(actions)
        .into_any_element()
}
