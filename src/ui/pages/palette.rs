//! Quick Command Palette modal overlay (`Ctrl+K` / `Esc`): live conversion, snippets, and quick actions.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::engine::{
    LayoutEngine, cycle_text_case, expand_snippet_variables, normalize_thai_typography,
    toggle_thai_digits,
};
use crate::models::{DictionaryKind, LayoutId, UiLanguage};
use crate::ui::components::{StatusTone, keycap, section_header, status_badge, text_input_box};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{ActiveInput, NavTab, TrueLangView};

#[derive(Clone, Copy)]
enum PaletteAction {
    ToggleAutoSwitch,
    SwitchLayout,
    CycleCase,
    FixThai,
    ToggleThaiDigits,
    CheckUpdates,
    HideToTray,
    JumpTab(NavTab),
}

struct ActionDef {
    id: &'static str,
    en: &'static str,
    th: &'static str,
    hint_en: &'static str,
    hint_th: &'static str,
    action: PaletteAction,
}

const ACTIONS: [ActionDef; 12] = [
    ActionDef {
        id: "pal-act-autoswitch",
        en: "Toggle Auto-Switch",
        th: "สลับการแก้ไขอัตโนมัติ",
        hint_en: "Toggle",
        hint_th: "สลับ",
        action: PaletteAction::ToggleAutoSwitch,
    },
    ActionDef {
        id: "pal-act-layout",
        en: "Switch Layout",
        th: "สลับแป้นพิมพ์",
        hint_en: "EN <-> TH",
        hint_th: "EN <-> TH",
        action: PaletteAction::SwitchLayout,
    },
    ActionDef {
        id: "pal-act-case",
        en: "Cycle Case",
        th: "สลับตัวพิมพ์ใหญ่-เล็ก",
        hint_en: "Clipboard / Scratchpad",
        hint_th: "คลิปบอร์ด / กระดานทดลอง",
        action: PaletteAction::CycleCase,
    },
    ActionDef {
        id: "pal-act-fix-thai",
        en: "Fix Thai",
        th: "แก้คำไทย",
        hint_en: "Typography",
        hint_th: "จัดรูปสระ-วรรณยุกต์",
        action: PaletteAction::FixThai,
    },
    ActionDef {
        id: "pal-act-digits",
        en: "1↔๑ Digits",
        th: "1↔๑ ตัวเลข",
        hint_en: "Thai <-> Arabic",
        hint_th: "ไทย <-> อารบิก",
        action: PaletteAction::ToggleThaiDigits,
    },
    ActionDef {
        id: "pal-act-updates",
        en: "Check Updates",
        th: "ตรวจสอบอัปเดต",
        hint_en: "GitHub",
        hint_th: "GitHub",
        action: PaletteAction::CheckUpdates,
    },
    ActionDef {
        id: "pal-act-tray",
        en: "Hide to Tray",
        th: "ซ่อนไปที่ถาดระบบ",
        hint_en: "Tray",
        hint_th: "ถาดระบบ",
        action: PaletteAction::HideToTray,
    },
    ActionDef {
        id: "pal-tab-overview",
        en: "Go to Overview",
        th: "ไปที่หน้าภาพรวม",
        hint_en: "Tab",
        hint_th: "แท็บ",
        action: PaletteAction::JumpTab(NavTab::Overview),
    },
    ActionDef {
        id: "pal-tab-analytics",
        en: "Go to Analytics",
        th: "ไปที่หน้าสถิติ",
        hint_en: "Tab",
        hint_th: "แท็บ",
        action: PaletteAction::JumpTab(NavTab::Analytics),
    },
    ActionDef {
        id: "pal-tab-history",
        en: "Go to History",
        th: "ไปที่หน้าประวัติ",
        hint_en: "Tab",
        hint_th: "แท็บ",
        action: PaletteAction::JumpTab(NavTab::History),
    },
    ActionDef {
        id: "pal-tab-workbench",
        en: "Go to Workbench",
        th: "ไปที่หน้าเครื่องมือ",
        hint_en: "Tab",
        hint_th: "แท็บ",
        action: PaletteAction::JumpTab(NavTab::Workbench),
    },
    ActionDef {
        id: "pal-tab-settings",
        en: "Go to Settings",
        th: "ไปที่หน้าตั้งค่า",
        hint_en: "Tab",
        hint_th: "แท็บ",
        action: PaletteAction::JumpTab(NavTab::Settings),
    },
];

/// Renders the centered Command Palette modal overlay (~420px wide).
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    let lang = view.config.ui_language;
    let query = view.palette_query.trim();
    let query_lower = query.to_ascii_lowercase();

    let mut modal = div()
        .id("command-palette-modal")
        .w(px(420.0))
        .max_h(px(540.0))
        .rounded(px(8.0))
        .bg(rgb(t.bg_surface))
        .border_1()
        .border_color(rgb(t.pill_active_border()))
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .on_click(cx.listener(|_this, _ev, _win, cx| {
            cx.stop_propagation();
        }))
        .child(render_palette_header(lang, t, cx))
        .child(text_input_box(
            "palette-search-input",
            &view.palette_query,
            tr(
                lang,
                "Type to convert layout, or search snippets & actions...",
                "พิมพ์เพื่อแปลงภาษา หรือค้นหาสไนปเป็ตและคำสั่ง...",
            ),
            view.active_input == ActiveInput::PaletteSearch,
            false,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::PaletteSearch, win, cx);
            }),
        ));

    if !query.is_empty() {
        modal = modal.child(render_live_conversion(view, query, t, cx));
    }

    let list_body = div()
        .id("palette-results-scroll")
        .max_h(px(340.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_snippets_section(view, &query_lower, lang, t, cx))
        .child(render_actions_section(&query_lower, lang, t, cx));

    modal = modal.child(list_body).child(render_palette_footer(lang, t));

    div()
        .id("command-palette-backdrop")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gpui::rgba(0x0000_0088))
        .flex()
        .items_start()
        .justify_center()
        .pt(px(48.0))
        .on_click(cx.listener(|this, _ev, _win, cx| {
            this.close_command_palette(cx);
        }))
        .child(modal)
        .into_any_element()
}

fn render_palette_header(
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(section_header(
            tr(lang, "Command Palette", "แผงคำสั่งด่วน"),
            None,
            t,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(keycap("Esc", false, t))
                .child(
                    div()
                        .id("palette-close-btn")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .cursor_pointer()
                        .hover(move |s| s.bg(rgb(t.bg_hover())))
                        .on_click(cx.listener(|this, _ev, _win, cx| {
                            this.close_command_palette(cx);
                        }))
                        .child("×"),
                ),
        )
        .into_any_element()
}

fn render_live_conversion(
    view: &TrueLangView,
    query: &str,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let thai = view.config.active_thai_layout;
    let target = view.engine.detect_intended_layout(query, thai).unwrap_or(
        if view.active_layout == LayoutId::EnUs {
            thai
        } else {
            LayoutId::EnUs
        },
    );
    let from = if target == LayoutId::EnUs {
        thai
    } else {
        LayoutId::EnUs
    };
    let converted = view.engine.convert(query, from, target);
    let badge_label = format!("{} -> {}", from.short_code(), target.short_code());
    let copy_value = converted.clone();
    let copied_notice = tr(lang, "Copied converted text", "คัดลอกข้อความที่แปลงแล้ว");

    div()
        .id("palette-live-convert")
        .px(px(6.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(rgb(t.pill_active_bg()))
        .border_1()
        .border_color(rgb(t.pill_active_border()))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(t.bg_hover())))
        .on_click(cx.listener(move |this, _ev, _win, cx| {
            this.copy_to_clipboard(copy_value.clone(), copied_notice, cx);
            this.close_command_palette(cx);
        }))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(tr(
                    lang,
                    "Instant conversion (click to copy)",
                    "แปลงภาษาทันที (คลิกเพื่อคัดลอก)",
                )))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(t.text_primary))
                        .truncate()
                        .child(converted),
                ),
        )
        .child(status_badge(badge_label, StatusTone::Accent, t))
        .into_any_element()
}

fn render_snippets_section(
    view: &TrueLangView,
    query_lower: &str,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let matches: Vec<(String, String)> = view
        .config
        .dictionary
        .iter()
        .filter(|entry| entry.enabled && entry.kind == DictionaryKind::Snippet)
        .filter_map(|entry| {
            let replacement = entry
                .replacement
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&entry.trigger);
            if query_lower.is_empty()
                || entry.trigger.to_ascii_lowercase().contains(query_lower)
                || replacement.to_ascii_lowercase().contains(query_lower)
            {
                Some((entry.trigger.clone(), replacement.to_owned()))
            } else {
                None
            }
        })
        .take(5)
        .collect();

    if matches.is_empty() {
        return div().into_any_element();
    }

    let copied_notice = tr(lang, "Copied snippet", "คัดลอกสไนปเป็ตแล้ว");
    let mut section = div().flex().flex_col().gap(px(2.0)).child(
        div().text_xs().text_color(rgb(t.text_muted)).child(tr(
            lang,
            "Snippets (click to copy)",
            "สไนปเป็ต (คลิกเพื่อคัดลอก)",
        )),
    );

    for (idx, (trigger, replacement)) in matches.into_iter().enumerate() {
        let copy_text = replacement.clone();
        section = section.child(
            div()
                .id(("pal-snippet", idx))
                .min_h(px(22.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(rgb(t.bg_elevated))
                .border_1()
                .border_color(rgb(t.border_hairline))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(t.bg_hover())))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
                    let expanded = expand_snippet_variables(&copy_text, clipboard.as_deref());
                    this.copy_to_clipboard(expanded, copied_notice, cx);
                    this.close_command_palette(cx);
                }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.accent))
                        .flex_shrink_0()
                        .child(trigger),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .truncate()
                        .child(replacement),
                ),
        );
    }

    section.into_any_element()
}

fn render_actions_section(
    query_lower: &str,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let filtered: Vec<&ActionDef> = ACTIONS
        .iter()
        .filter(|item| {
            query_lower.is_empty()
                || item.en.to_ascii_lowercase().contains(query_lower)
                || item.th.to_ascii_lowercase().contains(query_lower)
        })
        .collect();

    let mut section = div().flex().flex_col().gap(px(2.0)).child(
        div()
            .text_xs()
            .text_color(rgb(t.text_muted))
            .child(tr(lang, "Quick actions", "คำสั่งด่วน")),
    );

    if filtered.is_empty() {
        return section
            .child(
                div()
                    .px(px(6.0))
                    .py(px(4.0))
                    .text_xs()
                    .text_color(rgb(t.text_muted))
                    .child(tr(lang, "No matching actions", "ไม่พบคำสั่งที่ตรงกัน")),
            )
            .into_any_element();
    }

    for item in filtered {
        let action = item.action;
        section = section.child(
            div()
                .id(item.id)
                .min_h(px(22.0))
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .bg(rgb(t.bg_elevated))
                .border_1()
                .border_color(rgb(t.border_hairline))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(t.bg_hover())))
                .on_click(cx.listener(move |this, _ev, _win, cx| {
                    execute_palette_action(this, action, cx);
                }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_primary))
                        .child(tr(lang, item.en, item.th)),
                )
                .child(div().text_xs().text_color(rgb(t.text_muted)).child(tr(
                    lang,
                    item.hint_en,
                    item.hint_th,
                ))),
        );
    }

    section.into_any_element()
}

fn execute_palette_action(
    view: &mut TrueLangView,
    action: PaletteAction,
    cx: &mut Context<TrueLangView>,
) {
    let lang = view.config.ui_language;
    match action {
        PaletteAction::ToggleAutoSwitch => {
            view.config.auto_switch_enabled = !view.config.auto_switch_enabled;
            view.persist_config();
            view.status_notice = Some(String::from(if view.config.auto_switch_enabled {
                tr(lang, "Auto-switch enabled", "เปิดการสลับภาษาอัตโนมัติแล้ว")
            } else {
                tr(lang, "Auto-switch disabled", "ปิดการสลับภาษาอัตโนมัติแล้ว")
            }));
        }
        PaletteAction::SwitchLayout => {
            let next = if view.active_layout == LayoutId::EnUs {
                view.config.active_thai_layout
            } else {
                LayoutId::EnUs
            };
            view.switch_active_layout(next, cx);
        }
        PaletteAction::CycleCase => {
            transform_scratchpad_or_clipboard(
                view,
                cx,
                cycle_text_case,
                tr(lang, "Cycled case & copied", "สลับตัวพิมพ์และคัดลอกแล้ว"),
                tr(
                    lang,
                    "Cycled clipboard text case",
                    "สลับตัวพิมพ์ข้อความในคลิปบอร์ดแล้ว",
                ),
            );
        }
        PaletteAction::FixThai => {
            transform_scratchpad_or_clipboard(
                view,
                cx,
                normalize_thai_typography,
                tr(lang, "Fixed Thai & copied", "แก้คำไทยและคัดลอกแล้ว"),
                tr(
                    lang,
                    "Fixed Thai typography in clipboard",
                    "แก้คำไทยในคลิปบอร์ดแล้ว",
                ),
            );
        }
        PaletteAction::ToggleThaiDigits => {
            transform_scratchpad_or_clipboard(
                view,
                cx,
                toggle_thai_digits,
                tr(
                    lang,
                    "Toggled digits & copied",
                    "สลับตัวเลขไทย-อารบิกและคัดลอกแล้ว",
                ),
                tr(
                    lang,
                    "Toggled digits in clipboard",
                    "สลับตัวเลขไทย-อารบิกในคลิปบอร์ดแล้ว",
                ),
            );
        }
        PaletteAction::CheckUpdates => {
            view.check_for_updates(cx);
            view.active_tab = NavTab::Settings;
        }
        PaletteAction::HideToTray => {
            view.close_command_palette(cx);
            view.hide_to_tray(cx);
            return;
        }
        PaletteAction::JumpTab(tab) => {
            view.active_tab = tab;
        }
    }
    view.close_command_palette(cx);
    cx.notify();
}

fn transform_scratchpad_or_clipboard(
    view: &mut TrueLangView,
    cx: &mut Context<TrueLangView>,
    transform: fn(&str) -> String,
    scratchpad_notice: &str,
    clipboard_notice: &str,
) {
    let lang = view.config.ui_language;
    if !view.scratchpad_input.trim().is_empty() {
        let updated = transform(&view.scratchpad_input);
        view.set_scratchpad_text(updated.clone(), cx);
        view.copy_to_clipboard(updated, scratchpad_notice, cx);
    } else if let Some(item) = cx.read_from_clipboard()
        && let Some(text) = item.text()
    {
        let updated = transform(&text);
        view.copy_to_clipboard(updated, clipboard_notice, cx);
    } else {
        view.status_notice = Some(String::from(tr(
            lang,
            "Clipboard is empty",
            "คลิปบอร์ดว่างเปล่า",
        )));
    }
}

fn render_palette_footer(lang: UiLanguage, t: ThemeTokens) -> AnyElement {
    div()
        .pt(px(2.0))
        .border_t_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .text_color(rgb(t.text_muted))
        .child(tr(
            lang,
            "Ctrl+K toggle · Esc close",
            "Ctrl+K เปิด/ปิด · Esc ปิด",
        ))
        .child(tr(lang, "Click item to run or copy", "คลิกเพื่อทำงานหรือคัดลอก"))
        .into_any_element()
}
