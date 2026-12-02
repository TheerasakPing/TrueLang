//! Dictionary view: filter toolbar, custom entries table, and built-in lexicon for 480px width.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px, rgb,
};

use crate::engine::lexicon;
use crate::models::{DictionaryKind, LayoutId, UiLanguage};
use crate::ui::components::{
    StatusTone, action_button, keycap, quiet_meta, section_header, status_badge, table_header,
    table_row, telemetry_card, text_input_box, toggle_switch,
};
use crate::ui::i18n::t as tr;
use crate::ui::theme::ThemeTokens;
use crate::ui::{ActiveInput, DictFilter, TrueLangView};

/// Renders the Dictionary sub-page.
pub fn render(view: &TrueLangView, t: ThemeTokens, cx: &mut Context<TrueLangView>) -> AnyElement {
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(render_add_entry_panel(view, t, cx))
        .child(render_entries_panel(view, t, cx));

    if matches!(view.dict_filter, DictFilter::All | DictFilter::Builtin) {
        root = root.child(render_builtin_lexicon_panel(view, t, cx));
    }

    root.into_any_element()
}

fn render_add_entry_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let kinds = [
        (DictionaryKind::Ignore, tr(lang, "Ignored", "ยกเว้น")),
        (DictionaryKind::Snippet, tr(lang, "Snippet", "ข้อความย่อ")),
    ];

    let mut inputs_col = div().flex().flex_col().gap(px(4.0)).child(text_input_box(
        "dict-trigger-input",
        &view.dict_trigger_input,
        tr(
            lang,
            "Word or trigger (e.g. tmux, ;addr)",
            "คำหรือคีย์ลัด (เช่น tmux, ;addr)",
        ),
        view.active_input == ActiveInput::DictTrigger,
        false,
        t,
        cx.listener(|this, _ev, win, cx| {
            this.focus_input(ActiveInput::DictTrigger, win, cx);
        }),
    ));

    if view.dict_kind_draft != DictionaryKind::Ignore {
        inputs_col = inputs_col.child(text_input_box(
            "dict-replacement-input",
            &view.dict_replacement_input,
            tr(lang, "Expanded phrase", "ข้อความเต็มที่จะแทนที่"),
            view.active_input == ActiveInput::DictReplacement,
            false,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::DictReplacement, win, cx);
            }),
        ));
    }

    telemetry_card(t)
        .px(px(8.0))
        .py(px(5.0))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(section_header(
            tr(lang, "Add dictionary entry", "เพิ่มรายการพจนานุกรม"),
            Some(
                tr(
                    lang,
                    "Ignored words skip auto-switch; snippets expand triggers",
                    "คำยกเว้นจะไม่ถูกสลับภาษา; ข้อความย่อจะขยายคำอัตโนมัติ",
                )
                .into(),
            ),
            t,
        ))
        .child(inputs_col)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(div().flex().items_center().gap(px(2.0)).children(
                    kinds.into_iter().enumerate().map(|(idx, (kind, label))| {
                        let active = view.dict_kind_draft == kind;
                        div()
                            .id(("dict-kind-pick", idx))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _ev, _win, cx| {
                                this.dict_kind_draft = kind;
                                cx.notify();
                            }))
                            .child(keycap(label, active, t))
                    }),
                ))
                .child(action_button(
                    "dict-add-btn",
                    tr(lang, "Add entry", "เพิ่มรายการ"),
                    true,
                    t,
                    cx.listener(|this, _ev, _win, cx| {
                        this.add_dictionary_entry(cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_entries_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let query = view.dict_search.trim().to_lowercase();
    let show_user_entries = view.dict_filter != DictFilter::Builtin;
    let filtered: Vec<(usize, _)> = if show_user_entries {
        view.config
            .dictionary
            .iter()
            .enumerate()
            .filter(|(_, entry)| match view.dict_filter {
                DictFilter::All => true,
                DictFilter::Ignore => entry.kind == DictionaryKind::Ignore,
                DictFilter::Snippet => entry.kind == DictionaryKind::Snippet,
                DictFilter::Builtin => false,
            })
            .filter(|(_, entry)| {
                query.is_empty()
                    || entry.trigger.to_lowercase().contains(&query)
                    || entry
                        .replacement
                        .as_ref()
                        .is_some_and(|r| r.to_lowercase().contains(&query))
            })
            .collect()
    } else {
        Vec::new()
    };

    let subtitle = if show_user_entries {
        format!(
            "{} {}",
            filtered.len(),
            tr(lang, "matching entries", "รายการที่ตรงกัน")
        )
    } else {
        String::from(tr(
            lang,
            "Browsing built-in EN / TH lexicon below",
            "กำลังดูคลังคำศัพท์ EN / TH ในตัวด้านล่าง",
        ))
    };

    let mut panel = telemetry_card(t).flex().flex_col().overflow_hidden().child(
        div()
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
                        tr(lang, "Dictionary entries", "รายการพจนานุกรม"),
                        None,
                        t,
                    ))
                    .child(quiet_meta(subtitle, t)),
            )
            .child(render_entries_toolbar(view, t, cx)),
    );

    if show_user_entries {
        if filtered.is_empty() {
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
                        "No dictionary entries match the current filter.",
                        "ไม่มีรายการพจนานุกรมที่ตรงกับตัวกรองนี้",
                    )),
            );
        } else {
            panel = panel
                .child(table_header(
                    &[
                        (tr(lang, "Type", "ประเภท"), Some(68.0)),
                        (tr(lang, "Trigger", "คำหลัก"), Some(112.0)),
                        (tr(lang, "Expansion", "คำขยาย"), None),
                        (tr(lang, "Controls", "ควบคุม"), Some(96.0)),
                    ],
                    t,
                ))
                .children(
                    filtered
                        .into_iter()
                        .map(|(idx, entry)| render_entry_row(idx, entry, lang, t, cx)),
                );
        }
    }

    panel.into_any_element()
}

fn render_entries_toolbar(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let filters = [
        (DictFilter::All, tr(lang, "All", "ทั้งหมด")),
        (DictFilter::Ignore, tr(lang, "Ignored", "ยกเว้น")),
        (DictFilter::Snippet, tr(lang, "Snippets", "ข้อความย่อ")),
        (DictFilter::Builtin, tr(lang, "Built-in", "ในระบบ")),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(text_input_box(
            "dict-search-input",
            &view.dict_search,
            tr(
                lang,
                "Search custom & built-in words...",
                "ค้นหาคำกำหนดเองและคำศัพท์ในระบบ...",
            ),
            view.active_input == ActiveInput::DictSearch,
            false,
            t,
            cx.listener(|this, _ev, win, cx| {
                this.focus_input(ActiveInput::DictSearch, win, cx);
            }),
        ))
        .child(div().flex().items_center().gap(px(4.0)).children(
            filters.into_iter().enumerate().map(|(idx, (f, label))| {
                let active = view.dict_filter == f;
                div()
                    .id(("dict-filter-chip", idx))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _ev, _win, cx| {
                        this.dict_filter = f;
                        cx.notify();
                    }))
                    .child(keycap(label, active, t))
            }),
        ))
        .into_any_element()
}

fn render_builtin_lexicon_panel(
    view: &TrueLangView,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let lang = view.config.ui_language;
    let query = view.dict_search.trim();
    let (en_count, th_count) = lexicon::counts();
    let matches = lexicon::search(query, 30);

    let subtitle = if query.is_empty() {
        format!(
            "{} {} {} {} EN + {} TH",
            tr(lang, "First", "แสดง"),
            matches.len(),
            tr(lang, "of", "จาก"),
            en_count,
            th_count
        )
    } else {
        format!(
            "{} {} \"{query}\"",
            matches.len(),
            tr(lang, "matches for", "ผลลัพธ์สำหรับ")
        )
    };

    let mut panel = telemetry_card(t).flex().flex_col().overflow_hidden().child(
        div()
            .px(px(8.0))
            .py(px(5.0))
            .flex()
            .items_center()
            .justify_between()
            .child(section_header(
                tr(lang, "Built-in lexicon", "คลังคำศัพท์ในตัว"),
                None,
                t,
            ))
            .child(quiet_meta(subtitle, t)),
    );

    if matches.is_empty() {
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
                    "No built-in lexicon words match the search query.",
                    "ไม่พบคำศัพท์ในคลังที่ตรงกับคำค้นหา",
                )),
        );
    } else {
        panel = panel
            .child(table_header(
                &[
                    (tr(lang, "Lang", "ภาษา"), Some(52.0)),
                    (tr(lang, "Term", "คำศัพท์"), None),
                    (tr(lang, "Action", "จัดการ"), Some(68.0)),
                ],
                t,
            ))
            .children(
                matches
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (word, layout))| {
                        render_lexicon_row(idx, word, layout, lang, t, cx)
                    }),
            );
    }

    panel.into_any_element()
}

fn render_lexicon_row(
    idx: usize,
    word: &'static str,
    layout: LayoutId,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let (badge, tone) = match layout {
        LayoutId::EnUs => ("EN", StatusTone::Neutral),
        LayoutId::ThKedmanee | LayoutId::ThPattachote | LayoutId::ThManoonchai => {
            ("TH", StatusTone::Accent)
        }
    };
    let copied_notice = tr(lang, "Copied lexicon word", "คัดลอกคำศัพท์แล้ว");

    table_row(("lexicon-row", idx), t)
        .child(
            div()
                .w(px(52.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(status_badge(badge, tone, t)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_xs()
                .text_color(rgb(t.text_primary))
                .child(word),
        )
        .child(
            div()
                .w(px(68.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(action_button(
                    ("lexicon-copy", idx),
                    tr(lang, "Copy", "คัดลอก"),
                    false,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.copy_to_clipboard(word.to_owned(), copied_notice, cx);
                    }),
                )),
        )
        .into_any_element()
}

fn render_entry_row(
    idx: usize,
    entry: &crate::models::DictionaryEntry,
    lang: UiLanguage,
    t: ThemeTokens,
    cx: &mut Context<TrueLangView>,
) -> AnyElement {
    let (kind_label, kind_tone) = match entry.kind {
        DictionaryKind::Ignore => (tr(lang, "Ignored", "ยกเว้น"), StatusTone::Neutral),
        DictionaryKind::Snippet => (tr(lang, "Snippet", "ข้อความย่อ"), StatusTone::Accent),
        DictionaryKind::CustomMapping => (tr(lang, "Mapping", "กำหนดเอง"), StatusTone::Ok),
    };
    let rep_text = entry.replacement.as_deref().unwrap_or("—").to_owned();

    table_row(("dict-row", idx), t)
        .child(
            div()
                .w(px(68.0))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(status_badge(kind_label, kind_tone, t)),
        )
        .child(
            div()
                .w(px(112.0))
                .flex_shrink_0()
                .min_w(px(0.0))
                .text_xs()
                .text_color(rgb(t.text_primary))
                .child(entry.trigger.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_xs()
                .text_color(rgb(t.text_secondary))
                .child(rep_text),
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
                    ("dict-toggle", idx),
                    entry.enabled,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.toggle_dictionary_entry(idx, cx);
                    }),
                ))
                .child(action_button(
                    ("dict-remove", idx),
                    tr(lang, "Del", "ลบ"),
                    false,
                    t,
                    cx.listener(move |this, _ev, _win, cx| {
                        this.remove_dictionary_entry(idx, cx);
                    }),
                )),
        )
        .into_any_element()
}
