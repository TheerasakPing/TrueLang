//! Settings view: General, Global Shortcuts, Smart Rules, Backup JSON, and App Control.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, px, rgb};

use crate::models::{HudPosition, LayoutId, ThemeMode, UiLanguage};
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
) -> [(&'static str, &'static str, &str, HotkeyTarget); 6] {
    [
        (
            tr(lang, "Convert last word", "แปลงคำล่าสุด"),
            tr(lang, "Fix most recently typed word", "แก้ไขคำที่เพิ่งพิมพ์ผิดล่าสุด"),
            &view.config.hotkey_last_word.display,
            HotkeyTarget::LastWord,
        ),
        (
            tr(lang, "Convert selection", "แปลงข้อความที่เลือก"),
            tr(lang, "Convert highlighted text", "แก้ไขข้อความที่ลากคลุมไว้"),
            &view.config.hotkey_selection.display,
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
            HotkeyTarget::TogglePause,
        ),
        (
            tr(lang, "Manual layout switch", "สลับภาษาด้วยตนเอง"),
            tr(
                lang,
                "Cycle EN and paired Thai layout",
                "สลับระหว่าง EN และแป้นพิมพ์ไทยที่ตั้งไว้",
            ),
            &view.config.hotkey_switch_layout.display,
            HotkeyTarget::SwitchLayout,
        ),
        (
            tr(lang, "Undo last auto-switch", "เลิกทำการสลับล่าสุด"),
            tr(
                lang,
                "Revert last auto fix & ignore word",
                "ย้อนกลับคำที่แก้ล่าสุดและเพิ่มลงรายการยกเว้น",
            ),
            &view.config.hotkey_undo_last.display,
            HotkeyTarget::UndoLast,
        ),
    ]
}

fn render_hotkeys_section(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let rows = hotkey_rows(view, lang);

    let preset_row = div()
        .flex()
        .items_center()
        .gap(px(6.0))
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

    for (idx, (label, desc, display, target)) in rows.into_iter().enumerate() {
        let is_capturing = view.capturing_hotkey == Some(target);
        let control = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .flex_shrink_0()
            .child(if is_capturing {
                keycap(tr(lang, "Press keys", "กดปุ่ม..."), true, t)
            } else {
                hotkey_keycaps(display, t)
            })
            .child(action_button(
                ("hotkey-change", idx),
                if is_capturing {
                    tr(lang, "Cancel", "ยกเลิก")
                } else {
                    tr(lang, "Edit", "แก้ไข")
                },
                false,
                t,
                cx.listener(move |this, _ev, win, cx| {
                    this.toggle_hotkey_capture(target, win, cx);
                }),
            ))
            .into_any_element();

        panel = panel.child(setting_row(label, desc, control, t));
    }

    panel.into_any_element()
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
