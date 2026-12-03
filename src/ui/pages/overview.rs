//! Overview view: 4-column KPI card, Language & Source Breakdown, Engine & Quick Controls, and Recent Activity.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div, px, relative,
    rgb,
};

use crate::engine::lexicon;
use crate::models::{CorrectionEvent, CorrectionSource, DictionaryKind, LayoutId, UiLanguage};
use crate::ui::components::{
    KpiItem, SegmentItem, StatusTone, action_button, kpi_stat_strip, quiet_meta, section_header,
    segmented_bar, segmented_legend_2col, status_badge, telemetry_card, toggle_switch,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{NavTab, TrueLangView, WorkbenchSubTab};

/// Renders the Overview telemetry page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    let lang = view.config.ui_language;
    let active_rules_count = view.config.app_rules.iter().filter(|r| r.enabled).count();
    let (en_lex, th_lex) = lexicon::counts();
    let total_lex = en_lex + th_lex;

    let kpis = vec![
        KpiItem {
            label: tr(lang, "Words fixed", "คำที่แก้แล้ว").into(),
            value: view.stats.total_conversions.to_string().into(),
            detail: format!(
                "{} {}",
                view.stats.auto_switches,
                tr(lang, "auto", "อัตโนมัติ")
            )
            .into(),
            value_color: Some(t.series_amber()),
        },
        KpiItem {
            label: tr(lang, "Keys saved", "ปุ่มที่ประหยัด").into(),
            value: view.stats.chars_converted.to_string().into(),
            detail: format!("{} {}", view.stats.undos, tr(lang, "undone", "เลิกทำ")).into(),
            value_color: Some(t.series_emerald()),
        },
        KpiItem {
            label: tr(lang, "Active rules", "กฎที่ใช้งาน").into(),
            value: active_rules_count.to_string().into(),
            detail: format!(
                "{} {}",
                view.config.app_rules.len(),
                tr(lang, "total", "ทั้งหมด")
            )
            .into(),
            value_color: Some(t.series_cobalt()),
        },
        KpiItem {
            label: tr(lang, "Lexicon", "คลังคำศัพท์").into(),
            value: format_compact_count(total_lex).into(),
            detail: format!(
                "{} {}",
                view.config.dictionary.len(),
                tr(lang, "custom", "กำหนดเอง")
            )
            .into(),
            value_color: Some(t.text_primary),
        },
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(kpi_stat_strip(kpis, t))
        .child(render_breakdown_card(view, t))
        .child(render_engine_controls_card(view, en_lex, th_lex, t, cx))
        .child(render_recent_activity_card(view, t, cx))
        .into_any_element()
}

fn format_compact_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn render_breakdown_card(view: &TrueLangView, t: ThemeTokens) -> AnyElement {
    let lang = view.config.ui_language;
    let mut en_to_th: u64 = 0;
    let mut th_to_en: u64 = 0;
    let mut capslock: u64 = 0;
    let mut shortcuts: u64 = 0;

    for ev in &view.stats.recent_history {
        if ev.from_layout == LayoutId::EnUs && ev.to_layout != LayoutId::EnUs {
            en_to_th += 1;
        } else if ev.from_layout != LayoutId::EnUs && ev.to_layout == LayoutId::EnUs {
            th_to_en += 1;
        }
        match ev.source {
            CorrectionSource::CapsLockFix => capslock += 1,
            CorrectionSource::HotkeyLastWord | CorrectionSource::HotkeySelection => {
                shortcuts += 1;
            }
            _ => {}
        }
    }

    let ignored_count = view
        .config
        .dictionary
        .iter()
        .filter(|d| d.kind == DictionaryKind::Ignore)
        .count() as u64;

    let segments = vec![
        SegmentItem {
            label: "EN → TH".into(),
            value: en_to_th,
            color: t.series_cobalt(),
        },
        SegmentItem {
            label: "TH → EN".into(),
            value: th_to_en,
            color: t.series_emerald(),
        },
        SegmentItem {
            label: "CapsLock".into(),
            value: capslock,
            color: t.series_amber(),
        },
        SegmentItem {
            label: tr(lang, "Shortcuts", "คีย์ลัด").into(),
            value: shortcuts,
            color: t.series_violet(),
        },
        SegmentItem {
            label: tr(lang, "Undone", "เลิกทำ").into(),
            value: view.stats.undos,
            color: t.series_rose(),
        },
        SegmentItem {
            label: tr(lang, "Ignored", "ยกเว้น").into(),
            value: ignored_count,
            color: t.text_muted,
        },
    ];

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
                .child(section_header(
                    tr(lang, "Language & source breakdown", "สัดส่วนภาษาและแหล่งที่มา"),
                    None,
                    t,
                ))
                .child(quiet_meta(
                    format!(
                        "{} {}",
                        view.stats.recent_history.len(),
                        tr(lang, "events", "รายการ")
                    ),
                    t,
                )),
        )
        .child(segmented_bar(&segments, 8.0, t))
        .child(segmented_legend_2col(&segments, t))
        .into_any_element()
}

fn render_lexicon_coverage(
    en_lex: usize,
    th_lex: usize,
    lang: UiLanguage,
    t: ThemeTokens,
) -> AnyElement {
    let total_lex = (en_lex + th_lex).max(1);
    #[allow(clippy::cast_precision_loss)]
    let en_ratio = (en_lex as f32 / total_lex as f32).clamp(0.1, 0.9);
    #[allow(clippy::cast_precision_loss)]
    let th_ratio = (th_lex as f32 / total_lex as f32).clamp(0.1, 0.9);

    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(rgb(t.text_secondary)).child(tr(
                    lang,
                    "Built-in Lexicon Coverage",
                    "ความครอบคลุมคลังคำศัพท์ในตัว",
                )))
                .child(quiet_meta(
                    format!(
                        "{} EN / {} TH",
                        format_compact_count(en_lex),
                        format_compact_count(th_lex)
                    ),
                    t,
                )),
        )
        .child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(rgb(t.bg_elevated))
                .overflow_hidden()
                .flex()
                .child(
                    div()
                        .w(relative(en_ratio))
                        .h_full()
                        .bg(rgb(t.series_cobalt())),
                )
                .child(
                    div()
                        .w(relative(th_ratio))
                        .h_full()
                        .bg(rgb(t.series_emerald())),
                ),
        )
        .into_any_element()
}

fn render_quick_toggles_row1(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(quick_toggle_cell(
            tr(lang, "Auto-switch", "สลับอัตโนมัติ"),
            toggle_switch(
                "overview-autoswitch-toggle",
                view.config.auto_switch_enabled,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.auto_switch_enabled = !this.config.auto_switch_enabled;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(quick_toggle_cell(
            tr(lang, "Mid-word", "สลับกลางคำ"),
            toggle_switch(
                "overview-midword-toggle",
                view.config.smart_rules.instant_mid_word_switch,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.smart_rules.instant_mid_word_switch =
                        !this.config.smart_rules.instant_mid_word_switch;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .into_any_element()
}

fn render_quick_toggles_grid(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .pt(px(4.0))
        .border_t_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_quick_toggles_row1(view, t, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(quick_toggle_cell(
                    "Space+BS",
                    toggle_switch(
                        "overview-spacebs-toggle",
                        view.config.smart_rules.space_backspace_convert,
                        t,
                        cx.listener(|this, _ev, _win, cx| {
                            this.config.smart_rules.space_backspace_convert =
                                !this.config.smart_rules.space_backspace_convert;
                            this.persist_config();
                            cx.notify();
                        }),
                    ),
                    t,
                ))
                .child(quick_toggle_cell(
                    "Shift+BS",
                    toggle_switch(
                        "overview-shiftbs-toggle",
                        view.config.smart_rules.shift_backspace_convert,
                        t,
                        cx.listener(|this, _ev, _win, cx| {
                            this.config.smart_rules.shift_backspace_convert =
                                !this.config.smart_rules.shift_backspace_convert;
                            this.persist_config();
                            cx.notify();
                        }),
                    ),
                    t,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.0))
                .child(quick_toggle_cell(
                    tr(lang, "Floating HUD", "ป้ายลอย HUD"),
                    toggle_switch(
                        "overview-hud-toggle",
                        view.config.show_floating_hud,
                        t,
                        cx.listener(|this, _ev, _win, cx| {
                            this.config.show_floating_hud = !this.config.show_floating_hud;
                            this.persist_config();
                            cx.notify();
                        }),
                    ),
                    t,
                ))
                .child(quick_toggle_cell(
                    tr(lang, "IDE mode", "โหมด IDE"),
                    toggle_switch(
                        "overview-ide-toggle",
                        view.config.smart_rules.ide_smart_mode,
                        t,
                        cx.listener(|this, _ev, _win, cx| {
                            this.config.smart_rules.ide_smart_mode =
                                !this.config.smart_rules.ide_smart_mode;
                            this.persist_config();
                            cx.notify();
                        }),
                    ),
                    t,
                )),
        )
        .into_any_element()
}

fn render_engine_controls_card(
    view: &TrueLangView,
    en_lex: usize,
    th_lex: usize,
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
                .child(section_header(
                    tr(lang, "Engine & quick controls", "ระบบและการควบคุมด่วน"),
                    None,
                    t,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(quiet_meta(
                            format!(
                                "{}: EN ↔ {}",
                                tr(lang, "Pair", "คู่ภาษา"),
                                view.config.active_thai_layout.short_code()
                            ),
                            t,
                        ))
                        .child(action_button(
                            "overview-open-scratchpad",
                            tr(lang, "Scratchpad", "กระดานทดลอง"),
                            false,
                            t,
                            cx.listener(|this, _ev, _win, cx| {
                                this.active_tab = NavTab::Workbench;
                                this.workbench_tab = WorkbenchSubTab::Scratchpad;
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(render_lexicon_coverage(en_lex, th_lex, lang, t))
        .child(render_quick_toggles_grid(view, t, cx))
        .into_any_element()
}

fn quick_toggle_cell(label: &'static str, control: AnyElement, t: ThemeTokens) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .text_xs()
                .text_color(rgb(t.text_secondary))
                .child(label),
        )
        .child(control)
        .into_any_element()
}

fn render_recent_activity_card(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let recent: Vec<_> = view
        .stats
        .recent_history
        .iter()
        .rev()
        .take(4)
        .cloned()
        .collect();

    let mut card = telemetry_card(t)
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
                .child(section_header(
                    tr(lang, "Recent activity", "กิจกรรมล่าสุด"),
                    None,
                    t,
                ))
                .child(action_button(
                    "overview-view-history",
                    tr(lang, "View all", "ดูทั้งหมด"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.active_tab = NavTab::History;
                        cx.notify();
                    }),
                )),
        );

    if recent.is_empty() {
        card = card.child(
            div()
                .py(px(6.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(tr(
                    lang,
                    "No corrections recorded yet — type anywhere or test in Scratchpad.",
                    "ยังไม่มีประวัติการแก้ไข — ลองพิมพ์ใช้งานจริงหรือทดสอบในกระดานทดลอง",
                )),
        );
    } else {
        card = card.children(
            recent
                .into_iter()
                .enumerate()
                .map(|(idx, ev)| render_recent_row(idx, &ev, lang, t)),
        );
    }

    card.into_any_element()
}

#[must_use]
pub fn source_pill_meta(
    source: CorrectionSource,
    undone: bool,
    lang: UiLanguage,
) -> (&'static str, StatusTone) {
    if undone {
        return (tr(lang, "Undo", "เลิกทำ"), StatusTone::Err);
    }
    match source {
        CorrectionSource::AutoSwitch => (tr(lang, "Auto", "อัตโนมัติ"), StatusTone::Accent),
        CorrectionSource::HotkeyLastWord => (tr(lang, "Hotkey", "คีย์ลัด"), StatusTone::Violet),
        CorrectionSource::HotkeySelection => (tr(lang, "Selection", "ที่เลือก"), StatusTone::Cyan),
        CorrectionSource::Scratchpad => (tr(lang, "Test", "ทดสอบ"), StatusTone::Ok),
        CorrectionSource::CapsLockFix => ("CapsLock", StatusTone::Warn),
    }
}

fn render_recent_row(
    idx: usize,
    ev: &CorrectionEvent,
    lang: UiLanguage,
    t: ThemeTokens,
) -> AnyElement {
    let (badge_label, badge_tone) = source_pill_meta(ev.source, ev.undone, lang);
    let time_str = ev.timestamp.format("%H:%M").to_string();

    div()
        .id(("overview-recent-row", idx))
        .min_h(px(20.0))
        .py(px(1.5))
        .border_t_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .min_w(px(0.0))
                .flex_1()
                .child(status_badge(badge_label, badge_tone, t))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(ev.original.clone()),
                )
                .child(div().text_xs().text_color(rgb(t.text_muted)).child("→"))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(ev.converted.clone()),
                ),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(time_str),
        )
        .into_any_element()
}
