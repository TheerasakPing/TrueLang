//! Analytics view: time range pills, 2x3 KPI card, Activity Trend, Top Applications, and Daily Summary.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, Utc};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, px, relative, rgb,
};

use crate::models::{CorrectionEvent, CorrectionSource, UiLanguage};
use crate::ui::components::{
    SegmentItem, action_button, quiet_meta, section_header, segmented_bar, sub_pill_button,
    telemetry_card,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{AnalyticsRange, TrueLangView};

/// Renders the Analytics telemetry page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    let lang = view.config.ui_language;
    let filtered_events = filter_events_by_range(&view.stats.recent_history, view.analytics_range);

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_range_toolbar(view, filtered_events.len(), t, cx))
        .child(render_2x3_kpi_card(view, &filtered_events, t))
        .child(render_activity_trend_card(&filtered_events, lang, t))
        .child(render_top_apps_card(&filtered_events, lang, t))
        .child(render_daily_summary_card(&filtered_events, lang, t))
        .into_any_element()
}

fn filter_events_by_range(
    history: &[CorrectionEvent],
    range: AnalyticsRange,
) -> Vec<&CorrectionEvent> {
    let now = Utc::now();
    let cutoff = match range {
        AnalyticsRange::Today => Some(now - Duration::hours(24)),
        AnalyticsRange::Days7 => Some(now - Duration::days(7)),
        AnalyticsRange::Days30 => Some(now - Duration::days(30)),
        AnalyticsRange::All => None,
    };

    history
        .iter()
        .filter(|ev| cutoff.is_none_or(|c| ev.timestamp >= c))
        .collect()
}

fn render_range_toolbar(
    view: &TrueLangView,
    event_count: usize,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let ranges = [
        (AnalyticsRange::Today, tr(lang, "Today", "วันนี้")),
        (AnalyticsRange::Days7, tr(lang, "7d", "7 วัน")),
        (AnalyticsRange::Days30, tr(lang, "30d", "30 วัน")),
        (AnalyticsRange::All, tr(lang, "All", "ทั้งหมด")),
    ];

    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(div().flex().items_center().gap(px(2.0)).children(
            ranges.into_iter().enumerate().map(|(idx, (range, label))| {
                let active = view.analytics_range == range;
                sub_pill_button(
                    ("analytics-range", idx),
                    label,
                    active,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.analytics_range = range;
                        cx.notify();
                    }),
                )
            }),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(quiet_meta(
                    format!("{event_count} {}", tr(lang, "events", "รายการ")),
                    t,
                ))
                .child(action_button(
                    "analytics-clear-btn",
                    tr(lang, "Clear", "ล้างข้อมูล"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.clear_stats(cx);
                    }),
                )),
        )
        .into_any_element()
}

struct AnalyticsSummary {
    total: u64,
    auto_count: u64,
    hotkey_count: u64,
    caps_count: u64,
    test_count: u64,
    undone_count: u64,
    chars_saved: u64,
    time_saved: String,
    unique_apps: usize,
    auto_pct: u64,
    undo_pct: u64,
    keep_pct: u64,
}

fn summarize_events(view: &TrueLangView, events: &[&CorrectionEvent]) -> AnalyticsSummary {
    let total = if view.analytics_range == AnalyticsRange::All {
        view.stats.total_conversions.max(events.len() as u64)
    } else {
        events.len() as u64
    };
    let auto_count = events
        .iter()
        .filter(|e| e.source == CorrectionSource::AutoSwitch)
        .count() as u64;
    let hotkey_count = events
        .iter()
        .filter(|e| {
            matches!(
                e.source,
                CorrectionSource::HotkeyLastWord | CorrectionSource::HotkeySelection
            )
        })
        .count() as u64;
    let caps_count = events
        .iter()
        .filter(|e| e.source == CorrectionSource::CapsLockFix)
        .count() as u64;
    let test_count = events
        .iter()
        .filter(|e| e.source == CorrectionSource::Scratchpad)
        .count() as u64;
    let undone_count = if view.analytics_range == AnalyticsRange::All {
        view.stats.undos
    } else {
        events.iter().filter(|e| e.undone).count() as u64
    };
    let chars_saved = if view.analytics_range == AnalyticsRange::All {
        view.stats.chars_converted
    } else {
        events
            .iter()
            .map(|e| e.original.chars().count() as u64)
            .sum()
    };
    let est_seconds = chars_saved / 4;
    let time_saved = if est_seconds >= 60 {
        format!("{}m {}s", est_seconds / 60, est_seconds % 60)
    } else {
        format!("{est_seconds}s")
    };
    let unique_apps = events
        .iter()
        .filter_map(|e| e.app_process.as_deref())
        .collect::<BTreeSet<&str>>()
        .len();
    let denom = total.max(1);
    let auto_pct = (auto_count * 100) / denom;
    let undo_pct = (undone_count * 100) / denom;
    let keep_pct = 100_u64.saturating_sub(undo_pct);

    AnalyticsSummary {
        total,
        auto_count,
        hotkey_count,
        caps_count,
        test_count,
        undone_count,
        chars_saved,
        time_saved,
        unique_apps,
        auto_pct,
        undo_pct,
        keep_pct,
    }
}

fn build_analytics_segments(
    s: &AnalyticsSummary,
    lang: UiLanguage,
    t: ThemeTokens,
) -> Vec<SegmentItem> {
    vec![
        SegmentItem {
            label: tr(lang, "Auto", "อัตโนมัติ").into(),
            value: s.auto_count,
            color: t.series_cobalt(),
        },
        SegmentItem {
            label: tr(lang, "Hotkey", "คีย์ลัด").into(),
            value: s.hotkey_count,
            color: t.series_violet(),
        },
        SegmentItem {
            label: "Caps".into(),
            value: s.caps_count,
            color: t.series_amber(),
        },
        SegmentItem {
            label: tr(lang, "Test", "ทดสอบ").into(),
            value: s.test_count,
            color: t.series_emerald(),
        },
        SegmentItem {
            label: tr(lang, "Undone", "เลิกทำ").into(),
            value: s.undone_count,
            color: t.series_rose(),
        },
    ]
}

fn render_2x3_kpi_card(
    view: &TrueLangView,
    events: &[&CorrectionEvent],
    t: ThemeTokens,
) -> AnyElement {
    let lang = view.config.ui_language;
    let s = summarize_events(view, events);
    let segments = build_analytics_segments(&s, lang, t);

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .child(kpi_cell(
                    tr(lang, "Total fixes", "แก้ไขทั้งหมด"),
                    s.total.to_string(),
                    tr(lang, "100% volume", "ปริมาณทั้งหมด"),
                    t.series_amber(),
                    false,
                    t,
                ))
                .child(kpi_cell(
                    tr(lang, "Auto-switched", "สลับอัตโนมัติ"),
                    s.auto_count.to_string(),
                    format!("{}% {}", s.auto_pct, tr(lang, "share", "สัดส่วน")),
                    t.series_cobalt(),
                    true,
                    t,
                ))
                .child(kpi_cell(
                    tr(lang, "Keys saved", "ปุ่มที่ประหยัด"),
                    s.chars_saved.to_string(),
                    tr(lang, "retypes avoided", "ไม่ต้องพิมพ์ซ้ำ"),
                    t.series_emerald(),
                    true,
                    t,
                )),
        )
        .child(
            div()
                .pt(px(3.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .flex()
                .child(kpi_cell(
                    tr(lang, "Time saved", "เวลาที่ประหยัด"),
                    s.time_saved,
                    tr(lang, "@ 4 chars/sec", "@ 4 ตัวอักษร/วินาที"),
                    t.text_primary,
                    false,
                    t,
                ))
                .child(kpi_cell(
                    tr(lang, "Accuracy", "ความแม่นยำ"),
                    format!("{}%", s.keep_pct),
                    format!(
                        "{} {} ({}%)",
                        s.undone_count,
                        tr(lang, "undone", "เลิกทำ"),
                        s.undo_pct
                    ),
                    t.series_violet(),
                    true,
                    t,
                ))
                .child(kpi_cell(
                    tr(lang, "Active apps", "แอปที่ใช้งาน"),
                    s.unique_apps.to_string(),
                    tr(lang, "processes", "โปรเซส"),
                    t.series_cyan(),
                    true,
                    t,
                )),
        )
        .child(
            div()
                .pt(px(2.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(segmented_bar(&segments, 6.0, t))
                .child(quiet_meta(
                    format!(
                        "{} {} · {} {} · Caps {} · {} {} · {} {}",
                        tr(lang, "Auto", "อัตโนมัติ"),
                        s.auto_count,
                        tr(lang, "Hotkey", "คีย์ลัด"),
                        s.hotkey_count,
                        s.caps_count,
                        tr(lang, "Test", "ทดสอบ"),
                        s.test_count,
                        tr(lang, "Undo", "เลิกทำ"),
                        s.undone_count
                    ),
                    t,
                )),
        )
        .into_any_element()
}

fn kpi_cell(
    label: &'static str,
    value: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    value_color: u32,
    border_left: bool,
    t: ThemeTokens,
) -> AnyElement {
    let mut cell = div()
        .flex_1()
        .px(px(6.0))
        .py(px(4.0))
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(div().text_xs().text_color(rgb(t.text_muted)).child(label))
        .child(
            div()
                .text_base()
                .text_color(rgb(value_color))
                .child(value.into()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(t.text_secondary))
                .child(detail.into()),
        );

    if border_left {
        cell = cell.border_l_1().border_color(rgb(t.border_hairline));
    }
    cell.into_any_element()
}

fn render_activity_trend_card(
    events: &[&CorrectionEvent],
    lang: UiLanguage,
    t: ThemeTokens,
) -> AnyElement {
    let mut buckets = [0_u64; 12];
    if !events.is_empty() {
        let len = events.len();
        for (idx, _ev) in events.iter().enumerate() {
            let bucket = (idx * 12) / len.max(1);
            buckets[bucket.min(11)] += 1;
        }
    }
    let max_bucket = buckets.iter().copied().max().unwrap_or(1).max(1);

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
                    tr(lang, "Activity trend", "แนวโน้มการใช้งาน"),
                    None,
                    t,
                ))
                .child(quiet_meta(
                    format!("{} {max_bucket}/bin", tr(lang, "Peak", "สูงสุด")),
                    t,
                )),
        )
        .child(if events.is_empty() {
            div()
                .py(px(4.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(tr(
                    lang,
                    "No trend data in this time range.",
                    "ไม่มีข้อมูลแนวโน้มในช่วงเวลานี้",
                ))
        } else {
            div()
                .h(px(40.0))
                .pt(px(2.0))
                .flex()
                .items_end()
                .gap(px(2.0))
                .children(buckets.into_iter().map(|count| {
                    #[allow(clippy::cast_precision_loss)]
                    let h_px = if count == 0 {
                        4.0
                    } else {
                        ((count as f32 / max_bucket as f32) * 38.0).clamp(5.0, 38.0)
                    };
                    let bar_color = if count == 0 {
                        t.bg_elevated
                    } else {
                        t.series_cobalt()
                    };
                    div()
                        .flex_1()
                        .h(px(h_px))
                        .rounded(px(3.0))
                        .bg(rgb(bar_color))
                }))
        })
        .into_any_element()
}

fn render_top_apps_card(
    events: &[&CorrectionEvent],
    lang: UiLanguage,
    t: ThemeTokens,
) -> AnyElement {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for ev in events {
        let key = ev
            .app_process
            .clone()
            .unwrap_or_else(|| String::from(tr(lang, "System", "ระบบ")));
        *counts.entry(key).or_insert(0) += 1;
    }
    let mut rows: Vec<(String, u64)> = counts.into_iter().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.1));
    rows.truncate(5);

    let max_val = rows.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);
    let total_val: u64 = rows.iter().map(|(_, c)| *c).sum::<u64>().max(1);
    let palette = [
        t.series_cobalt(),
        t.series_emerald(),
        t.series_amber(),
        t.series_violet(),
        t.series_cyan(),
    ];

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
                    tr(lang, "Top applications", "แอปพลิเคชันยอดนิยม"),
                    None,
                    t,
                ))
                .child(quiet_meta(
                    format!("{} {}", rows.len(), tr(lang, "apps", "แอป")),
                    t,
                )),
        );

    if rows.is_empty() {
        card = card.child(
            div()
                .py(px(6.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(tr(
                    lang,
                    "No application activity recorded yet.",
                    "ยังไม่มีข้อมูลการใช้งานตามแอปพลิเคชัน",
                )),
        );
    } else {
        card = card.children(rows.into_iter().enumerate().map(|(idx, (label, count))| {
            #[allow(clippy::cast_precision_loss)]
            let ratio = (count as f32 / max_val as f32).clamp(0.06, 1.0);
            let pct = (count * 100) / total_val;
            let bar_color = palette[idx % palette.len()];

            div()
                .pt(px(2.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().text_color(rgb(t.text_primary)).child(label))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .child(format!("{count} ({pct}%)")),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(3.0))
                        .bg(rgb(t.bg_elevated))
                        .overflow_hidden()
                        .child(div().w(relative(ratio)).h_full().bg(rgb(bar_color))),
                )
        }));
    }

    card.into_any_element()
}

fn render_daily_summary_card(
    events: &[&CorrectionEvent],
    lang: UiLanguage,
    t: ThemeTokens,
) -> AnyElement {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for ev in events {
        let day = ev.timestamp.format("%m/%d").to_string();
        *counts.entry(day).or_insert(0) += 1;
    }
    let mut items: Vec<(String, u64)> = counts.into_iter().collect();
    if items.len() > 7 {
        items = items.split_off(items.len() - 7);
    }

    let max_val = items.iter().map(|(_, c)| *c).max().unwrap_or(1).max(1);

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
                    tr(lang, "Daily summary", "สรุปรายวัน"),
                    None,
                    t,
                ))
                .child(quiet_meta(
                    tr(lang, "Last 7 active days", "7 วันล่าสุดที่ใช้งาน"),
                    t,
                )),
        );

    if items.is_empty() {
        card = card.child(
            div()
                .py(px(6.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .text_xs()
                .text_color(rgb(t.text_muted))
                .child(tr(
                    lang,
                    "No daily activity recorded yet.",
                    "ยังไม่มีข้อมูลกิจกรรมรายวัน",
                )),
        );
    } else {
        card = card.child(
            div()
                .pt(px(4.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .h(px(68.0))
                .flex()
                .items_end()
                .gap(px(3.0))
                .children(items.into_iter().map(|(day, count)| {
                    #[allow(clippy::cast_precision_loss)]
                    let bar_h = ((count as f32 / max_val as f32) * 42.0).clamp(6.0, 42.0);
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_end()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .child(count.to_string()),
                        )
                        .child(
                            div()
                                .w(px(18.0))
                                .h(px(bar_h))
                                .rounded(px(4.0))
                                .bg(rgb(t.series_emerald())),
                        )
                        .child(div().text_xs().text_color(rgb(t.text_muted)).child(day))
                })),
        );
    }

    card.into_any_element()
}
