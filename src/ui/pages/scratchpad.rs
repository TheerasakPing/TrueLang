//! Scratchpad view: stacked vertical translation tester cards for compact 480px width.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::engine::lexicon;
use crate::models::{LayoutId, UiLanguage};
use crate::ui::components::{
    StatusTone, action_button, keycap, section_header, status_badge, telemetry_card, text_input_box,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{ActiveInput, TrueLangView};

const SAMPLES: [(&str, &str); 3] = [("l;ylfu", "สวัสดี"), ("้ำสสน", "hello"), ("hELLO", "Hello")];

fn lexicon_match_for_token(token: &str) -> Option<&'static str> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    if lexicon::is_thai_word(token) || lexicon::is_thai_compound(token) {
        Some("Matched TH lexicon")
    } else if lexicon::is_english_word(token) {
        Some("Matched EN lexicon")
    } else {
        None
    }
}

/// Returns a quiet status label if the converted output (or raw input) matches the built-in EN/TH lexicon.
#[must_use]
pub fn lexicon_match_label(input: &str, output: &str) -> Option<&'static str> {
    let check = |text: &str| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        lexicon_match_for_token(trimmed).or_else(|| {
            trimmed
                .split_whitespace()
                .last()
                .and_then(lexicon_match_for_token)
        })
    };

    check(output).or_else(|| check(input))
}

/// Renders the Scratchpad stacked translation workbench.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_input_panel(view, t, cx))
        .child(render_output_panel(view, t, cx))
        .into_any_element()
}

fn render_input_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let detected_label = view
        .scratchpad_detected
        .map_or(tr(lang, "Waiting", "รอข้อความ"), LayoutId::short_code);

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
                    tr(lang, "Source input", "ข้อความต้นทาง"),
                    Some(
                        tr(
                            lang,
                            "Type or paste mistyped text",
                            "พิมพ์หรือวางข้อความที่พิมพ์ผิดภาษา",
                        )
                        .into(),
                    ),
                    t,
                ))
                .child(div().flex().items_center().gap(px(6.0)).child(keycap(
                    detected_label,
                    view.scratchpad_detected.is_some(),
                    t,
                ))),
        )
        .child(text_input_box(
            "scratchpad-input-box",
            &view.scratchpad_input,
            tr(
                lang,
                "Type or paste mistyped text (e.g. l;ylfu)",
                "พิมพ์หรือวางข้อความที่พิมพ์ผิดภาษา (เช่น l;ylfu)",
            ),
            view.active_input == ActiveInput::Scratchpad,
            true,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::Scratchpad, win, cx);
            }),
        ))
        .child(render_samples_bar(lang, t, cx))
        .into_any_element()
}

fn render_samples_bar(
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    div()
        .pt(px(4.0))
        .border_t_1()
        .border_color(rgb(t.border_hairline))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .children(
                    SAMPLES
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (raw, expected))| {
                            div()
                                .id(("sample-chip", idx))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(rgb(t.bg_elevated))
                                .border_1()
                                .border_color(rgb(t.border_hairline))
                                .text_xs()
                                .text_color(rgb(t.text_secondary))
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgb(t.bg_hover())))
                                .on_click(cx.listener(move |this, _ev, _win, cx| {
                                    this.set_scratchpad_text(raw.to_owned(), cx);
                                }))
                                .child(format!("{raw}->{expected}"))
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(action_button(
                    "scratchpad-fix-thai",
                    tr(lang, "Fix Thai", "แก้คำไทย"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        let fixed =
                            crate::engine::normalize_thai_typography(&this.scratchpad_input);
                        this.set_scratchpad_text(fixed, cx);
                    }),
                ))
                .child(action_button(
                    "scratchpad-digits",
                    "1↔๑",
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        let toggled = crate::engine::toggle_thai_digits(&this.scratchpad_input);
                        this.set_scratchpad_text(toggled, cx);
                    }),
                ))
                .child(action_button(
                    "scratchpad-case",
                    tr(lang, "Case", "ตัวพิมพ์"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        let cycled = crate::engine::cycle_text_case(&this.scratchpad_input);
                        this.set_scratchpad_text(cycled, cx);
                    }),
                ))
                .child(action_button(
                    "scratchpad-paste",
                    tr(lang, "Paste", "วาง"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        if let Some(item) = cx.read_from_clipboard()
                            && let Some(text) = item.text()
                        {
                            this.set_scratchpad_text(text, cx);
                        }
                    }),
                ))
                .child(action_button(
                    "scratchpad-clear",
                    tr(lang, "Clear", "ล้าง"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.set_scratchpad_text(String::new(), cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_output_header(
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let copied_notice = tr(lang, "Copied scratchpad output", "คัดลอกผลลัพธ์แล้ว");
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(section_header(
            tr(lang, "Converted output", "ผลลัพธ์ที่แปลงแล้ว"),
            None,
            t,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(action_button(
                    "scratchpad-record",
                    tr(lang, "Record", "บันทึก"),
                    false,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.record_scratchpad_conversion(cx);
                    }),
                ))
                .child(action_button(
                    "scratchpad-copy",
                    tr(lang, "Copy", "คัดลอก"),
                    true,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        let out = this.scratchpad_output.clone();
                        this.copy_to_clipboard(out, copied_notice, cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_output_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let output_text = if view.scratchpad_output.is_empty() {
        String::from(tr(
            lang,
            "Converted output appears here",
            "ผลลัพธ์ที่แปลงแล้วจะแสดงที่นี่",
        ))
    } else {
        view.scratchpad_output.clone()
    };
    let output_color = if view.scratchpad_output.is_empty() {
        t.text_muted
    } else {
        t.text_primary
    };
    let lexicon_match = lexicon_match_label(&view.scratchpad_input, &view.scratchpad_output).map(
        |label| match label {
            "Matched TH lexicon" => tr(lang, "Matched TH lexicon", "ตรงกับคลังคำไทย"),
            "Matched EN lexicon" => tr(lang, "Matched EN lexicon", "ตรงกับคลังคำอังกฤษ"),
            other => other,
        },
    );

    let footer_left = if let Some(match_label) = lexicon_match {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(status_badge(match_label, StatusTone::Ok, t))
            .child(div().text_xs().text_color(rgb(t.text_muted)).child(tr(
                lang,
                "Verified",
                "ยืนยันแล้ว",
            )))
            .into_any_element()
    } else {
        div()
            .text_xs()
            .text_color(rgb(t.text_muted))
            .child(format!(
                "{}: {}",
                tr(lang, "Paired Thai", "แป้นพิมพ์ไทยที่จับคู่"),
                view.config.active_thai_layout.short_code()
            ))
            .into_any_element()
    };

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(render_output_header(lang, t, cx))
        .child(
            div()
                .w_full()
                .min_h(px(48.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(rgb(t.bg_canvas))
                .border_1()
                .border_color(rgb(t.border_hairline))
                .text_sm()
                .text_color(rgb(output_color))
                .child(output_text),
        )
        .child(
            div()
                .pt(px(4.0))
                .border_t_1()
                .border_color(rgb(t.border_hairline))
                .flex()
                .items_center()
                .justify_between()
                .child(footer_left),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::lexicon_match_label;

    #[test]
    fn scratchpad_lexicon_match_detects_thai_and_english() {
        assert_eq!(
            lexicon_match_label("l;ylfu", "สวัสดี"),
            Some("Matched TH lexicon")
        );
        assert_eq!(
            lexicon_match_label("้ำสสน", "hello"),
            Some("Matched EN lexicon")
        );
        assert_eq!(lexicon_match_label("", ""), None);
    }
}
