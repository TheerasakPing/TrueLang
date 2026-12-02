//! Reusable GPUI UI primitives adhering to a strict 4px grid and dark matte telemetry craft.

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, relative, rgb,
};

use super::i18n::t as tr;
use super::theme::ThemeTokens;
use crate::models::UiLanguage;

/// Semantic tone for [`status_badge`] and [`pill_badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Accent,
    Ok,
    Warn,
    Err,
    Violet,
    Cyan,
}

/// Single metric cell inside [`kpi_stat_strip`].
pub struct KpiItem {
    pub label: SharedString,
    pub value: SharedString,
    pub detail: SharedString,
    pub value_color: Option<u32>,
}

/// Single segment in [`segmented_bar`] and [`segmented_legend_2col`].
#[derive(Debug, Clone)]
pub struct SegmentItem {
    pub label: SharedString,
    pub value: u64,
    pub color: u32,
}

/// Renders a tactile keycap badge (`1px` border + subtle bottom edge) for layout codes and hotkeys.
#[must_use]
pub fn keycap(label: impl Into<SharedString>, active: bool, t: ThemeTokens) -> Div {
    tactile_keycap(label, active, t)
}

/// Renders a tactile keycap badge with explicit bottom-edge contrast.
#[must_use]
pub fn tactile_keycap(label: impl Into<SharedString>, active: bool, t: ThemeTokens) -> Div {
    let bg = if active { t.accent } else { t.keycap_bg() };
    let border = if active { t.accent } else { t.keycap_edge() };
    let text = if active {
        t.on_accent()
    } else {
        t.text_primary
    };

    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(rgb(bg))
        .border_1()
        .border_b_2()
        .border_color(rgb(border))
        .text_xs()
        .text_color(rgb(text))
        .child(label.into())
}

/// Renders a hotkey string such as `"Alt+Shift+R"` as a row of tactile keycaps.
#[must_use]
pub fn hotkey_keycaps(display: &str, t: ThemeTokens) -> Div {
    let parts: Vec<String> = display
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .children(parts.into_iter().map(|part| tactile_keycap(part, false, t)))
}

/// Renders a crisp status badge.
#[must_use]
pub fn status_badge(label: impl Into<SharedString>, tone: StatusTone, t: ThemeTokens) -> Div {
    let (bg, border, text) = match tone {
        StatusTone::Neutral => (t.bg_elevated, t.border_hairline, t.text_secondary),
        StatusTone::Accent => (t.accent_subtle(), t.accent, t.accent),
        StatusTone::Ok => (t.status_ok_bg(), t.border_hairline, t.status_ok),
        StatusTone::Warn => (t.status_warn_bg(), t.border_hairline, t.status_warn),
        StatusTone::Err => (t.status_err_bg(), t.border_hairline, t.status_err()),
        StatusTone::Violet => (t.status_violet_bg(), t.border_hairline, t.series_violet()),
        StatusTone::Cyan => (t.status_cyan_bg(), t.border_hairline, t.series_cyan()),
    };

    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_xs()
        .text_color(rgb(text))
        .flex_shrink_0()
        .child(label.into())
}

/// Renders the warm amber-tinted live status pill (`Active · Auto` / `Active · Manual`) or muted `Paused` pill.
#[must_use]
pub fn live_status_pill(paused: bool, auto_switch: bool, lang: UiLanguage, t: ThemeTokens) -> Div {
    if paused {
        div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(999.0))
            .bg(rgb(t.bg_elevated))
            .border_1()
            .border_color(rgb(t.border_hairline))
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_xs()
            .text_color(rgb(t.text_muted))
            .child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(rgb(t.text_muted)),
            )
            .child(tr(lang, "Paused", "หยุดชั่วคราว"))
    } else {
        let mode_label = if auto_switch {
            tr(lang, "Active · Auto", "ทำงาน · อัตโนมัติ")
        } else {
            tr(lang, "Active · Manual", "ทำงาน · กำหนดเอง")
        };
        div()
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(999.0))
            .bg(rgb(t.live_pill_bg()))
            .border_1()
            .border_color(rgb(t.live_pill_border()))
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_xs()
            .text_color(rgb(t.live_pill_text()))
            .child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(rgb(t.live_pill_text())),
            )
            .child(mode_label)
    }
}

/// Renders a segmented pill tab button (`#152238` fill + `1px` `#2563EB` border when active).
pub fn pill_tab_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    let (bg, border, text) = if active {
        (
            t.pill_active_bg(),
            t.pill_active_border(),
            if t.is_dark() { 0x00ff_ffff } else { t.accent },
        )
    } else {
        (t.bg_canvas, t.bg_canvas, t.text_secondary)
    };

    div()
        .id(element_id)
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(rgb(t.bg_elevated)).text_color(rgb(t.text_primary))
            }
        })
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

/// Renders a compact inner sub-pill button (used in Workbench and Analytics range filters).
pub fn sub_pill_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    let (bg, border, text) = if active {
        (
            t.pill_active_bg(),
            t.pill_active_border(),
            if t.is_dark() { 0x00ff_ffff } else { t.accent },
        )
    } else {
        (t.bg_elevated, t.border_hairline, t.text_secondary)
    };

    div()
        .id(element_id)
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(rgb(t.bg_hover())).text_color(rgb(t.text_primary))
            }
        })
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

/// Renders quiet muted metadata text.
#[must_use]
pub fn quiet_meta(label: impl Into<SharedString>, t: ThemeTokens) -> Div {
    div()
        .text_xs()
        .text_color(rgb(t.text_muted))
        .child(label.into())
}

/// Renders a quiet section header with an optional secondary description.
#[must_use]
pub fn section_header(
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    t: ThemeTokens,
) -> Div {
    let mut col = div().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_sm()
            .text_color(rgb(t.text_primary))
            .child(title.into()),
    );

    if let Some(sub) = subtitle {
        col = col.child(div().text_xs().text_color(rgb(t.text_muted)).child(sub));
    }
    col
}

/// Renders a dark matte telemetry card (`1px` border `#262B35`, `6px` radius).
#[must_use]
pub fn telemetry_card(t: ThemeTokens) -> Div {
    div()
        .rounded(px(6.0))
        .bg(rgb(t.bg_surface))
        .border_1()
        .border_color(rgb(t.border_hairline))
}

/// Alias for [`telemetry_card`] for callers using `enterprise_panel`.
#[must_use]
pub fn enterprise_panel(t: ThemeTokens) -> Div {
    telemetry_card(t)
}

/// Renders a 4-column (or N-column) hairline-divided KPI card with colored bold values.
#[must_use]
pub fn kpi_stat_strip(items: Vec<KpiItem>, t: ThemeTokens) -> Div {
    let mut strip = telemetry_card(t).w_full().flex();

    for (idx, item) in items.into_iter().enumerate() {
        let val_color = item.value_color.unwrap_or(t.text_primary);
        let mut cell = div()
            .flex_1()
            .px(px(6.0))
            .py(px(4.0))
            .flex()
            .flex_col()
            .gap(px(1.0))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child(item.label),
            )
            .child(div().text_lg().text_color(rgb(val_color)).child(item.value))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(t.text_secondary))
                    .child(item.detail),
            );

        if idx > 0 {
            cell = cell.border_l_1().border_color(rgb(t.border_hairline));
        }
        strip = strip.child(cell);
    }

    strip
}

/// Renders a horizontal segmented multi-color proportion bar.
#[must_use]
pub fn segmented_bar(segments: &[SegmentItem], height: f32, t: ThemeTokens) -> Div {
    let total: u64 = segments.iter().map(|s| s.value).sum();
    let mut track = div()
        .w_full()
        .h(px(height))
        .rounded(px(height / 2.0))
        .bg(rgb(t.bg_elevated))
        .overflow_hidden()
        .flex()
        .items_center();

    if total == 0 {
        return track;
    }

    for seg in segments {
        if seg.value == 0 {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let ratio = (seg.value as f32 / total as f32).clamp(0.02, 1.0);
        track = track.child(div().w(relative(ratio)).h_full().bg(rgb(seg.color)));
    }

    track
}

/// Renders a 2-column key/value legend with colored square indicators.
#[must_use]
pub fn segmented_legend_2col(segments: &[SegmentItem], t: ThemeTokens) -> Div {
    let mut grid = div().w_full().flex().flex_col().gap(px(2.0));
    for pair in segments.chunks(2) {
        let mut row = div().w_full().flex().items_center().gap(px(4.0));
        for seg in pair {
            row = row.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .rounded(px(2.0))
                                    .bg(rgb(seg.color))
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(t.text_secondary))
                                    .child(seg.label.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.text_primary))
                            .child(seg.value.to_string()),
                    ),
            );
        }
        if pair.len() == 1 {
            row = row.child(div().flex_1());
        }
        grid = grid.child(row);
    }
    grid
}

/// Renders a fixed-height data table header row with aligned columns.
#[must_use]
pub fn table_header(columns: &[(&'static str, Option<f32>)], t: ThemeTokens) -> Div {
    let mut row = div()
        .w_full()
        .h(px(20.0))
        .px(px(8.0))
        .bg(rgb(t.bg_elevated))
        .border_t_1()
        .border_b_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .items_center()
        .gap(px(2.0));

    for &(label, width) in columns {
        let mut cell = div().text_xs().text_color(rgb(t.text_muted)).child(label);
        if let Some(w) = width {
            cell = cell.w(px(w)).flex_shrink_0();
        } else {
            cell = cell.flex_1();
        }
        row = row.child(cell);
    }

    row
}

/// Renders a data table row with hover highlight.
pub fn table_row(id: impl Into<ElementId>, t: ThemeTokens) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(20.0))
        .px(px(8.0))
        .py(px(1.5))
        .border_b_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .items_center()
        .gap(px(2.0))
        .hover(move |s| s.bg(rgb(t.bg_row_hover())))
}

/// Renders a toolbar / filter bar header inside a panel.
#[must_use]
pub fn toolbar_bar(left: AnyElement, right: AnyElement, t: ThemeTokens) -> Div {
    div()
        .w_full()
        .px(px(8.0))
        .py(px(4.0))
        .border_b_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(left)
        .child(right)
}

/// Interactive button with primary (cobalt accent) or secondary (surface) styling.
pub fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    let (bg, border, text) = if primary {
        (t.accent, t.accent, t.on_accent())
    } else {
        (t.bg_elevated, t.border_hairline, t.text_primary)
    };

    div()
        .id(element_id)
        .h(px(20.0))
        .px(px(6.0))
        .rounded(px(4.0))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .text_xs()
        .text_color(rgb(text))
        .cursor_pointer()
        .hover(move |s| {
            if primary {
                s.opacity(0.9)
            } else {
                s.bg(rgb(t.bg_hover()))
            }
        })
        .on_click(on_click)
        .child(label.into())
        .into_any_element()
}

/// Interactive toggle switch rendered as a compact pill track.
pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    let track_bg = if checked { t.accent } else { t.bg_elevated };
    let border = if checked { t.accent } else { t.border_hairline };
    let knob_bg = if checked { t.on_accent() } else { t.text_muted };

    let base = div()
        .id(element_id)
        .w(px(34.0))
        .h(px(18.0))
        .p(px(2.0))
        .rounded(px(9.0))
        .bg(rgb(track_bg))
        .border_1()
        .border_color(rgb(border))
        .flex()
        .items_center()
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(on_click);

    let positioned = if checked {
        base.justify_end()
    } else {
        base.justify_start()
    };

    positioned
        .child(
            div()
                .w(px(12.0))
                .h(px(12.0))
                .rounded(px(6.0))
                .bg(rgb(knob_bg)),
        )
        .into_any_element()
}

/// Interactive single-line or multi-line text input surface.
pub fn text_input_box(
    id: impl Into<ElementId>,
    value: &str,
    placeholder: &str,
    focused: bool,
    multiline: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    let border = if focused { t.accent } else { t.border_hairline };
    let is_empty = value.is_empty();
    let display = if is_empty {
        if focused {
            String::from("|")
        } else {
            placeholder.to_owned()
        }
    } else if focused {
        format!("{value}|")
    } else {
        value.to_owned()
    };
    let text_color = if is_empty && !focused {
        t.text_muted
    } else {
        t.text_primary
    };

    let mut box_div = div()
        .id(element_id)
        .w_full()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .bg(rgb(t.bg_canvas))
        .border_1()
        .border_color(rgb(border))
        .text_xs()
        .text_color(rgb(text_color))
        .cursor_pointer()
        .on_click(on_click);

    if multiline {
        box_div = box_div.min_h(px(48.0));
    } else {
        box_div = box_div.h(px(22.0)).flex().items_center();
    }

    box_div.child(display).into_any_element()
}

/// Minimal headerless window control button (`—`, `□`, `×`).
pub fn window_control_button(
    id: impl Into<ElementId>,
    glyph: &'static str,
    is_close: bool,
    t: ThemeTokens,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let element_id: ElementId = id.into();
    div()
        .id(element_id)
        .w(px(46.0))
        .h(px(36.0))
        .rounded_none()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .text_color(rgb(t.text_secondary))
        .cursor_pointer()
        .hover(move |s| {
            if is_close {
                s.bg(rgb(0x00E8_1123)).text_color(rgb(0x00FF_FFFF))
            } else {
                s.bg(rgb(t.bg_hover())).text_color(rgb(t.text_primary))
            }
        })
        .on_click(on_click)
        .child(glyph)
        .into_any_element()
}
