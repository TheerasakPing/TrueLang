//! Settings view: General, Global Shortcuts, Smart Rules, Backup JSON, and App Control.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px, rgb};

use crate::models::{
    HudPosition, LayoutId, LayoutSwitchTrigger, SwitchSensitivity, ThemeMode, UiLanguage,
    hotkey_conflicts,
};
use crate::ui::components::{
    action_button, hotkey_keycaps, keycap, section_header, sub_pill_button, telemetry_card,
    text_input_box, toggle_switch,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::updater::{CURRENT_VERSION, UpdateStatus};
use crate::ui::{ActiveInput, HotkeyPreset, HotkeyTarget, TrueLangView};

/// Renders the Settings page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_general_section(view, t, cx))
        .child(render_hotkeys_section(view, t, cx))
        .child(render_smart_rules_section(view, t, cx))
        .child(render_updates_section(view, t, cx))
        .child(render_backup_section(view, t, cx))
        .child(render_app_control_section(view, t, cx))
        .into_any_element()
}

fn setting_row(
    label: &'static str,
    description: &'static str,
    control: AnyElement,
    t: ThemeTokens,
) -> AnyElement {
    div()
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
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(div().text_xs().text_color(rgb(t.text_primary)).child(label))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(t.text_muted))
                        .child(description),
                ),
        )
        .child(control)
        .into_any_element()
}

fn render_ui_language_pills(
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(sub_pill_button(
            "set-lang-en",
            "English",
            lang == UiLanguage::En,
            t,
            cx.listener(|this, _ev, _win, cx| {
                if this.config.ui_language != UiLanguage::En {
                    this.config.ui_language = UiLanguage::En;
                    this.persist_config();
                    cx.notify();
                }
            }),
        ))
        .child(sub_pill_button(
            "set-lang-th",
            "ไทย",
            lang == UiLanguage::Th,
            t,
            cx.listener(|this, _ev, _win, cx| {
                if this.config.ui_language != UiLanguage::Th {
                    this.config.ui_language = UiLanguage::Th;
                    this.persist_config();
                    cx.notify();
                }
            }),
        ))
        .into_any_element()
}

fn render_thai_layout_pills(
    active: LayoutId,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let options = [
        (
            "set-thai-kedmanee",
            tr(lang, "Kedmanee", "เกษมณี"),
            LayoutId::ThKedmanee,
        ),
        (
            "set-thai-pattachote",
            tr(lang, "Pattachote", "ปัตตะโชติ"),
            LayoutId::ThPattachote,
        ),
        (
            "set-thai-manoonchai",
            tr(lang, "Manoonchai", "มนูญชัย"),
            LayoutId::ThManoonchai,
        ),
    ];

    div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .children(options.into_iter().map(|(id, label, layout)| {
            sub_pill_button(
                id,
                label,
                active == layout,
                t,
                cx.listener(move |this, _ev, _win, cx| {
                    if this.config.active_thai_layout != layout {
                        this.config.active_thai_layout = layout;
                        this.recompute_scratchpad();
                        this.persist_config();
                        cx.notify();
                    }
                }),
            )
        }))
        .into_any_element()
}

fn render_hud_position_pills(
    position: HudPosition,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(sub_pill_button(
            "set-hud-bottom-right",
            tr(lang, "Bottom-Right", "มุมขวาล่าง"),
            position == HudPosition::BottomRight,
            t,
            cx.listener(|this, _ev, _win, cx| {
                if this.config.hud_position != HudPosition::BottomRight {
                    this.config.hud_position = HudPosition::BottomRight;
                    this.persist_config();
                    cx.notify();
                }
            }),
        ))
        .child(sub_pill_button(
            "set-hud-near-caret",
            tr(lang, "Near Caret", "ใกล้เคอร์เซอร์"),
            position == HudPosition::NearCaret,
            t,
            cx.listener(|this, _ev, _win, cx| {
                if this.config.hud_position != HudPosition::NearCaret {
                    this.config.hud_position = HudPosition::NearCaret;
                    this.persist_config();
                    cx.notify();
                }
            }),
        ))
        .into_any_element()
}

fn render_general_section(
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
        .gap(px(2.0))
        .child(section_header(tr(lang, "General", "ทั่วไป"), None, t))
        .child(setting_row(
            tr(lang, "UI Language", "ภาษาหน้าจอ"),
            tr(
                lang,
                "Switch display language between English and Thai",
                "สลับภาษาของหน้าจอระหว่างอังกฤษและไทย",
            ),
            render_ui_language_pills(lang, t, cx),
            t,
        ))
        .child(setting_row(
            tr(lang, "Enable TrueLang", "เปิดใช้งาน TrueLang"),
            tr(
                lang,
                "Pause or resume keyboard monitoring",
                "หยุดชั่วคราวหรือกลับมาตรวจจับการพิมพ์",
            ),
            toggle_switch(
                "set-enable-toggle",
                !view.engine_paused,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.toggle_engine_paused(cx);
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "Paired Thai layout", "แป้นพิมพ์ไทยที่จับคู่"),
            tr(
                lang,
                "Target Thai layout for EN <-> TH conversion",
                "แป้นพิมพ์ไทยเป้าหมายสำหรับสลับ EN <-> TH",
            ),
            render_thai_layout_pills(view.config.active_thai_layout, lang, t, cx),
            t,
        ))
        .child(render_appearance_rows(view, t, cx))
        .child(render_feedback_and_startup_rows(view, t, cx))
        .into_any_element()
}

fn render_appearance_rows(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let theme_label = match view.config.theme {
        ThemeMode::Dark => tr(lang, "Dark", "มืด"),
        ThemeMode::Light => tr(lang, "Light", "สว่าง"),
    };
    div()
        .flex()
        .flex_col()
        .child(setting_row(
            tr(lang, "Theme", "ธีมสี"),
            tr(
                lang,
                "Switch between dark matte and light mode",
                "สลับระหว่างโหมดมืดและโหมดสว่าง",
            ),
            action_button(
                "set-theme-toggle",
                theme_label,
                false,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.theme = match this.config.theme {
                        ThemeMode::Dark => ThemeMode::Light,
                        ThemeMode::Light => ThemeMode::Dark,
                    };
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "Floating HUD", "ป้ายสถานะลอย (HUD)"),
            tr(
                lang,
                "Show compact badge on layout switch",
                "แสดงป้ายเล็กๆ เมื่อสลับภาษาอัตโนมัติ",
            ),
            toggle_switch(
                "set-hud-toggle",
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
        .child(setting_row(
            tr(lang, "HUD position", "ตำแหน่งป้ายสถานะลอย"),
            tr(
                lang,
                "Choose bottom-right corner or near text caret",
                "เลือกแสดงมุมขวาล่างหรือใกล้ตำแหน่งเคอร์เซอร์",
            ),
            render_hud_position_pills(view.config.hud_position, lang, t, cx),
            t,
        ))
        .into_any_element()
}

fn render_feedback_and_startup_rows(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .flex()
        .flex_col()
        .child(setting_row(
            tr(lang, "Sound feedback", "เสียงแจ้งเตือน"),
            tr(
                lang,
                "Play a quiet click on layout conversion",
                "เล่นเสียงคลิกเบาๆ เมื่อแก้ไขคำอัตโนมัติ",
            ),
            toggle_switch(
                "set-sound-toggle",
                view.config.sound_feedback,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.sound_feedback = !this.config.sound_feedback;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "Launch on startup", "เปิดพร้อม Windows"),
            tr(
                lang,
                "Start TrueLang when signing into Windows",
                "เปิด TrueLang อัตโนมัติเมื่อเข้าสู่ระบบ",
            ),
            toggle_switch(
                "set-startup-toggle",
                view.config.launch_on_startup,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.toggle_launch_on_startup(cx);
                }),
            ),
            t,
        ))
        .into_any_element()
}

fn hotkey_rows(
    view: &TrueLangView,
    lang: UiLanguage,
) -> [(&'static str, &'static str, &str, bool, HotkeyTarget); 8] {
    [
        (
            tr(lang, "Last word", "แปลงคำล่าสุด"),
            tr(lang, "Fix most recently typed word", "แก้ไขคำที่เพิ่งพิมพ์ผิดล่าสุด"),
            &view.config.hotkey_last_word.display,
            view.config.hotkey_last_word.is_enabled(),
            HotkeyTarget::LastWord,
        ),
        (
            tr(lang, "Selection", "แปลงข้อความที่เลือก"),
            tr(lang, "Convert highlighted text", "แก้ไขข้อความที่ลากคลุมไว้"),
            &view.config.hotkey_selection.display,
            view.config.hotkey_selection.is_enabled(),
            HotkeyTarget::Selection,
        ),
        (
            tr(lang, "Paste & Fix", "วางและแก้ไข"),
            tr(
                lang,
                "Convert clipboard text and paste immediately",
                "แปลงภาษาข้อความในคลิปบอร์ดแล้ววางทันที",
            ),
            &view.config.hotkey_paste_fix.display,
            view.config.hotkey_paste_fix.is_enabled(),
            HotkeyTarget::PasteFix,
        ),
        (
            tr(lang, "Toggle pause", "หยุด/เริ่มการทำงาน"),
            tr(
                lang,
                "Pause or resume background hook",
                "หยุดชั่วคราวหรือกลับมาตรวจจับคีย์บอร์ด",
            ),
            &view.config.hotkey_toggle_pause.display,
            view.config.hotkey_toggle_pause.is_enabled(),
            HotkeyTarget::TogglePause,
        ),
        (
            tr(lang, "Switch layout", "สลับภาษาด้วยตนเอง"),
            tr(
                lang,
                "Cycle EN and paired Thai layout",
                "สลับระหว่าง EN และแป้นพิมพ์ไทยที่ตั้งไว้",
            ),
            &view.config.hotkey_switch_layout.display,
            view.config.hotkey_switch_layout.is_enabled(),
            HotkeyTarget::SwitchLayout,
        ),
        (
            tr(lang, "Undo last", "เลิกทำการสลับล่าสุด"),
            tr(
                lang,
                "Revert last auto fix & ignore word",
                "ย้อนกลับคำที่แก้ล่าสุดและเพิ่มลงรายการยกเว้น",
            ),
            &view.config.hotkey_undo_last.display,
            view.config.hotkey_undo_last.is_enabled(),
            HotkeyTarget::UndoLast,
        ),
        (
            tr(lang, "Case cycle", "สลับตัวพิมพ์ใหญ่-เล็ก"),
            tr(
                lang,
                "Cycle clipboard text UPPER / lower / Title",
                "สลับรูปแบบตัวพิมพ์ในคลิปบอร์ด (ใหญ่ / เล็ก / คำ)",
            ),
            &view.config.hotkey_case_cycle.display,
            view.config.hotkey_case_cycle.is_enabled(),
            HotkeyTarget::CaseCycle,
        ),
        (
            tr(lang, "Command palette", "แผงคำสั่งด่วน"),
            tr(
                lang,
                "Open quick convert, snippets & actions",
                "เปิดแผงแปลงภาษาด่วน สไนปเป็ต และคำสั่ง",
            ),
            &view.config.hotkey_command_palette.display,
            view.config.hotkey_command_palette.is_enabled(),
            HotkeyTarget::CommandPalette,
        ),
    ]
}

fn slot_label(slot: &str, lang: UiLanguage) -> &'static str {
    match slot {
        "last_word" => tr(lang, "Last word", "แปลงคำล่าสุด"),
        "selection" => tr(lang, "Selection", "แปลงข้อความที่เลือก"),
        "paste_fix" => tr(lang, "Paste & Fix", "วางและแก้ไข"),
        "toggle_pause" => tr(lang, "Toggle pause", "หยุด/เริ่มการทำงาน"),
        "switch_layout" => tr(lang, "Switch layout", "สลับภาษา"),
        "undo_last" => tr(lang, "Undo last", "เลิกทำการสลับล่าสุด"),
        "case_cycle" => tr(lang, "Case cycle", "สลับตัวพิมพ์"),
        "command_palette" => tr(lang, "Command palette", "แผงคำสั่งด่วน"),
        _ => "Shortcut",
    }
}

fn render_hotkeys_section(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let rows = hotkey_rows(view, lang);
    let conflicts = hotkey_conflicts(&view.config);

    let preset_row = div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .child(action_button(
            "hotkey-preset-classic",
            tr(lang, "Classic", "คลาสสิก"),
            false,
            t,
            cx.listener(|this, _ev, _win, cx| {
                this.apply_hotkey_preset(HotkeyPreset::Classic, cx);
            }),
        ))
        .child(action_button(
            "hotkey-preset-laptop",
            tr(lang, "Laptop", "โน้ตบุ๊ก"),
            false,
            t,
            cx.listener(|this, _ev, _win, cx| {
                this.apply_hotkey_preset(HotkeyPreset::Laptop, cx);
            }),
        ));

    let mut panel = telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .pb(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(section_header(
                    tr(lang, "Global shortcuts", "คีย์ลัดส่วนกลาง"),
                    None,
                    t,
                ))
                .child(preset_row),
        );

    if !conflicts.is_empty() {
        let pairs: Vec<String> = conflicts
            .iter()
            .map(|(a, b)| format!("{} <-> {}", slot_label(a, lang), slot_label(b, lang)))
            .collect();
        panel = panel.child(
            div()
                .px(px(6.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .bg(rgb(t.status_warn_bg()))
                .border_1()
                .border_color(rgb(t.status_warn))
                .text_xs()
                .text_color(rgb(t.status_warn))
                .child(format!(
                    "{}: {}",
                    tr(lang, "Shortcut conflict", "คีย์ลัดซ้ำกัน"),
                    pairs.join(", ")
                )),
        );
    }

    for (idx, (label, desc, display, enabled, target)) in rows.into_iter().enumerate() {
        panel = panel.child(render_hotkey_row(
            view, idx, label, desc, display, enabled, target, lang, t, cx,
        ));
    }

    panel.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_hotkey_row(
    view: &TrueLangView,
    idx: usize,
    label: &'static str,
    desc: &'static str,
    display: &str,
    enabled: bool,
    target: HotkeyTarget,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let is_capturing = view.capturing_hotkey == Some(target);
    let control = div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .flex_shrink_0()
        .child(if is_capturing {
            keycap(tr(lang, "Press keys", "กดปุ่ม..."), true, t)
        } else if !enabled {
            keycap(tr(lang, "Disabled", "ปิดใช้งาน"), false, t)
        } else {
            hotkey_keycaps(display, t)
        })
        .child(action_button(
            ("hotkey-change", idx),
            if is_capturing {
                tr(lang, "Cancel", "ยกเลิก")
            } else {
                tr(lang, "Change", "เปลี่ยน")
            },
            false,
            t,
            cx.listener(move |this, _ev, win, cx| {
                this.toggle_hotkey_capture(target, win, cx);
            }),
        ))
        .child(action_button(
            ("hotkey-reset", idx),
            tr(lang, "Reset", "รีเซ็ต"),
            false,
            t,
            cx.listener(move |this, _ev, _win, cx| {
                this.reset_hotkey(target, cx);
            }),
        ))
        .child(action_button(
            ("hotkey-clear", idx),
            tr(lang, "Clear", "ล้าง"),
            false,
            t,
            cx.listener(move |this, _ev, _win, cx| {
                this.clear_hotkey(target, cx);
            }),
        ))
        .into_any_element();

    setting_row(label, desc, control, t)
}

fn render_layout_trigger_pills(
    active: LayoutSwitchTrigger,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let options = [
        (
            "set-trigger-off",
            tr(lang, "Off", "ปิด"),
            LayoutSwitchTrigger::None,
        ),
        (
            "set-trigger-capslock",
            tr(lang, "CapsLock", "CapsLock"),
            LayoutSwitchTrigger::CapsLockTap,
        ),
        (
            "set-trigger-rshift",
            tr(lang, "Right Shift", "Shift ขวา"),
            LayoutSwitchTrigger::RightShiftTap,
        ),
        (
            "set-trigger-dctrl",
            tr(lang, "Double-Ctrl", "Ctrl สองครั้ง"),
            LayoutSwitchTrigger::DoubleCtrlTap,
        ),
    ];

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .flex_shrink_0()
        .children(options.into_iter().map(|(id, label, trigger)| {
            sub_pill_button(
                id,
                label,
                active == trigger,
                t,
                cx.listener(move |this, _ev, _win, cx| {
                    if this.config.smart_rules.layout_switch_trigger != trigger {
                        this.config.smart_rules.layout_switch_trigger = trigger;
                        this.persist_config();
                        cx.notify();
                    }
                }),
            )
        }))
        .into_any_element()
}

fn render_sensitivity_pills(
    active: SwitchSensitivity,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let options = [
        (
            "set-sens-conservative",
            tr(lang, "Conservative", "ระมัดระวัง"),
            SwitchSensitivity::Conservative,
        ),
        (
            "set-sens-balanced",
            tr(lang, "Balanced", "สมดุล"),
            SwitchSensitivity::Balanced,
        ),
        (
            "set-sens-aggressive",
            tr(lang, "Aggressive", "รวดเร็ว"),
            SwitchSensitivity::Aggressive,
        ),
    ];

    div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .flex_shrink_0()
        .children(options.into_iter().map(|(id, label, sensitivity)| {
            sub_pill_button(
                id,
                label,
                active == sensitivity,
                t,
                cx.listener(move |this, _ev, _win, cx| {
                    if this.config.smart_rules.sensitivity != sensitivity {
                        this.config.smart_rules.sensitivity = sensitivity;
                        this.persist_config();
                        cx.notify();
                    }
                }),
            )
        }))
        .into_any_element()
}

fn render_smart_rules_section(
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
        .gap(px(2.0))
        .child(section_header(tr(lang, "Smart rules", "กฎอัจฉริยะ"), None, t))
        .child(setting_row(
            tr(lang, "Auto-switch on word boundary", "สลับภาษาอัตโนมัติเมื่อจบคำ"),
            tr(
                lang,
                "Convert mistyped words on space or punctuation",
                "แก้คำที่พิมพ์ผิดภาษาเมื่อกดเว้นวรรคหรือเครื่องหมายวรรคตอน",
            ),
            toggle_switch(
                "set-autoswitch-toggle",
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
        .child(setting_row(
            tr(lang, "Instant mid-word switch", "สลับทันทีกลางคำ"),
            tr(
                lang,
                "Switch layout while typing without Spacebar",
                "สลับภาษาทันทีระหว่างพิมพ์โดยไม่ต้องรอเว้นวรรค",
            ),
            toggle_switch(
                "set-instant-midword-toggle",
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
        .child(render_backspace_smart_rules(view, t, cx))
        .child(setting_row(
            tr(lang, "Layout trigger", "ปุ่มลัดสลับภาษา"),
            tr(
                lang,
                "Dedicated single/double-tap key to switch layout",
                "ปุ่มกดเดี่ยวหรือสองครั้งเพื่อสลับภาษาทันที",
            ),
            render_layout_trigger_pills(view.config.smart_rules.layout_switch_trigger, lang, t, cx),
            t,
        ))
        .child(setting_row(
            tr(lang, "Sensitivity", "ความไวการตรวจจับ"),
            tr(
                lang,
                "How aggressively mid-word auto-switch triggers",
                "ระดับความไวในการสลับภาษาอัตโนมัติระหว่างพิมพ์",
            ),
            render_sensitivity_pills(view.config.smart_rules.sensitivity, lang, t, cx),
            t,
        ))
        .child(render_extra_smart_rules(view, t, cx))
        .into_any_element()
}

fn render_backspace_smart_rules(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .flex()
        .flex_col()
        .child(setting_row(
            tr(
                lang,
                "Space + Backspace convert",
                "แปลงด้วย Space + Backspace",
            ),
            tr(
                lang,
                "Hold Space + Backspace to convert last word",
                "กด Space ค้างแล้วกด Backspace เพื่อแปลงคำล่าสุด",
            ),
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .child(hotkey_keycaps("Space+BS", t))
                .child(toggle_switch(
                    "set-space-backspace-toggle",
                    view.config.smart_rules.space_backspace_convert,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.config.smart_rules.space_backspace_convert =
                            !this.config.smart_rules.space_backspace_convert;
                        this.persist_config();
                        cx.notify();
                    }),
                ))
                .into_any_element(),
            t,
        ))
        .child(setting_row(
            tr(
                lang,
                "Shift + Backspace convert",
                "แปลงด้วย Shift + Backspace",
            ),
            tr(
                lang,
                "Press Shift + Backspace to convert last word",
                "กด Shift + Backspace เพื่อแปลงคำล่าสุด",
            ),
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .child(hotkey_keycaps("Shift+BS", t))
                .child(toggle_switch(
                    "set-shift-backspace-toggle",
                    view.config.smart_rules.shift_backspace_convert,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.config.smart_rules.shift_backspace_convert =
                            !this.config.smart_rules.shift_backspace_convert;
                        this.persist_config();
                        cx.notify();
                    }),
                ))
                .into_any_element(),
            t,
        ))
        .into_any_element()
}

fn render_extra_smart_rules(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .flex()
        .flex_col()
        .child(setting_row(
            tr(
                lang,
                "Fix CapsLock inversion",
                "แก้ตัวพิมพ์ใหญ่-เล็กสลับ (CapsLock)",
            ),
            tr(
                lang,
                "Normalize inverted casing like hELLO -> Hello",
                "ปรับตัวอักษรกลับด้านอัตโนมัติ เช่น hELLO -> Hello",
            ),
            toggle_switch(
                "set-capslock-toggle",
                view.config.smart_rules.fix_capslock_inversion,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.smart_rules.fix_capslock_inversion =
                        !this.config.smart_rules.fix_capslock_inversion;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "Double-Shift toggle", "กด Shift สองครั้งเพื่อสลับภาษา"),
            tr(
                lang,
                "Tap Shift twice quickly to switch layout",
                "แตะปุ่ม Shift สองครั้งติดกันเพื่อสลับภาษา",
            ),
            toggle_switch(
                "set-doubleshift-toggle",
                view.config.smart_rules.double_shift_toggle,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.smart_rules.double_shift_toggle =
                        !this.config.smart_rules.double_shift_toggle;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "Auto-capitalize", "ขึ้นต้นประโยคด้วยตัวพิมพ์ใหญ่"),
            tr(
                lang,
                "Capitalize first letter after sentence punctuation",
                "ปรับตัวอักษรแรกหลังจบประโยคให้เป็นพิมพ์ใหญ่อัตโนมัติ",
            ),
            toggle_switch(
                "set-autocap-toggle",
                view.config.smart_rules.auto_capitalize,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.config.smart_rules.auto_capitalize =
                        !this.config.smart_rules.auto_capitalize;
                    this.persist_config();
                    cx.notify();
                }),
            ),
            t,
        ))
        .child(setting_row(
            tr(lang, "IDE smart mode", "โหมดอัจฉริยะสำหรับ IDE"),
            tr(
                lang,
                "Skip auto-switching camelCase, snake_case, flags, and hex tokens",
                "ข้ามการสลับภาษาอัตโนมัติสำหรับคำสั่งโค้ด เช่น camelCase, snake_case",
            ),
            toggle_switch(
                "set-ide-smart-toggle",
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
        ))
        .into_any_element()
}

fn render_updates_section(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let status = view.current_update_status();
    let is_checking = status == UpdateStatus::Checking;
    let status_text = match &status {
        UpdateStatus::Idle | UpdateStatus::UpToDate => format!(
            "{} (v{CURRENT_VERSION})",
            tr(lang, "Up to date", "เป็นเวอร์ชันล่าสุดแล้ว")
        ),
        UpdateStatus::Checking => String::from(tr(
            lang,
            "Checking GitHub Releases...",
            "กำลังตรวจสอบอัปเดต...",
        )),
        UpdateStatus::UpdateAvailable { latest_tag, .. } => format!(
            "{}: {latest_tag}",
            tr(lang, "Update available", "มีเวอร์ชันใหม่")
        ),
        UpdateStatus::Error(err) => {
            format!("{}: {err}", tr(lang, "Check failed", "ตรวจสอบไม่สำเร็จ"))
        }
    };
    let status_color = match status {
        UpdateStatus::UpdateAvailable { .. } => t.accent,
        UpdateStatus::Error(_) => t.status_err(),
        _ => t.text_muted,
    };

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(section_header(tr(lang, "Updates", "อัปเดต"), None, t))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(status_color))
                        .truncate()
                        .child(status_text),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(action_button(
                    "set-check-updates",
                    if is_checking {
                        tr(lang, "Checking...", "กำลังตรวจ...")
                    } else {
                        tr(lang, "Check for updates", "ตรวจสอบอัปเดต")
                    },
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.check_for_updates(cx);
                    }),
                ))
                .child(action_button(
                    "set-open-release",
                    tr(lang, "Open Release", "เปิดหน้าดาวน์โหลด"),
                    matches!(status, UpdateStatus::UpdateAvailable { .. }),
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.open_release_page(cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_backup_section(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let reset_controls = if view.confirm_reset_defaults {
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(action_button(
                "set-reset-confirm",
                tr(lang, "Confirm", "ยืนยัน"),
                true,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.reset_defaults(cx);
                }),
            ))
            .child(action_button(
                "set-reset-cancel",
                tr(lang, "Cancel", "ยกเลิก"),
                false,
                t,
                cx.listener(|this, _ev, _win, cx| {
                    this.cancel_reset_defaults(cx);
                }),
            ))
            .into_any_element()
    } else {
        action_button(
            "set-reset-defaults",
            tr(lang, "Reset Defaults", "คืนค่าเริ่มต้น"),
            false,
            t,
            cx.listener(|this, _ev, _win, cx| {
                this.reset_defaults(cx);
            }),
        )
    };

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(section_header(
            tr(lang, "Backup & defaults", "สำรองข้อมูลและค่าเริ่มต้น"),
            None,
            t,
        ))
        .child(render_backup_row(view, t, cx))
        .child(setting_row(
            tr(lang, "Factory defaults", "ค่าเริ่มต้นจากโรงงาน"),
            tr(
                lang,
                "Restore all settings, hotkeys, and rules",
                "รีเซ็ตการตั้งค่า คีย์ลัด และกฎทั้งหมดกลับเป็นค่าเริ่มต้น",
            ),
            reset_controls,
            t,
        ))
        .into_any_element()
}

fn render_backup_row(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(text_input_box(
            "set-backup-input",
            &view.backup_path_input,
            tr(lang, "Backup JSON file path", "พาธไฟล์สำรอง JSON"),
            view.active_input == ActiveInput::BackupPath,
            false,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::BackupPath, win, cx);
            }),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(action_button(
                    "set-export-json",
                    tr(lang, "Export JSON", "ส่งออก JSON"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.export_backup_json(cx);
                    }),
                ))
                .child(action_button(
                    "set-import-json",
                    tr(lang, "Import JSON", "นำเข้า JSON"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.import_backup_json(cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_app_control_section(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(section_header(
            tr(lang, "TrueLang background service", "บริการพื้นหลัง TrueLang"),
            Some(
                tr(
                    lang,
                    "Hide window to tray or exit completely",
                    "ซ่อนหน้าต่างลงถาดระบบหรือออกจากโปรแกรม",
                )
                .into(),
            ),
            t,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(action_button(
                    "set-hide-tray",
                    tr(lang, "Hide to tray", "ซ่อนลงถาด"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.hide_to_tray(cx);
                    }),
                ))
                .child(action_button(
                    "set-quit-app",
                    tr(lang, "Quit", "ออก"),
                    true,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.request_quit(cx);
                    }),
                )),
        )
        .into_any_element()
}
