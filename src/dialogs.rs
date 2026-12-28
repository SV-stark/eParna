use std::cell::Cell;

use gpui_kit::base::{SelectableText, h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    chart::RadialBarChart,
    dialog::DialogButtonProps,
    input::{Input, InputState},
    scroll::ScrollableElement as _,
    tag::Tag,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Entity, Focusable as _, ImageSource, InteractiveElement as _, IntoElement as _,
    ObjectFit, ParentElement as _, Styled as _, StyledImage as _, Window, div, img, px, rems,
};

use crate::export::is_supported_output_format;
use crate::ui_helpers::{ThemePalette, empty_state};

pub fn open_text_dialog(title: &str, body: String, window: &mut Window, cx: &mut App) {
    let title = title.to_string();
    window.open_dialog(cx, move |dialog, window, cx| {
        dialog
            .title(title.clone())
            .w(window.rem_size() * 45.0)
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Close")
                    .ok_variant(ButtonVariant::Secondary),
            )
            .child(
                div()
                    .id("modal-body-scroll")
                    .max_h(rems(28.0))
                    .overflow_y_scrollbar()
                    .p_3()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .font_family(crate::renderer::resolve_font_family("monospace"))
                    .text_color(cx.theme().foreground)
                    .child(SelectableText::new("modal-body-text", body.clone())),
            )
    });
}

pub fn open_image_dialog(
    src: String,
    image_cache: crate::renderer::ImageCache,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, window, _| {
        let content = if let Some(im) = crate::renderer::decode_data_uri_image(&src, &image_cache) {
            div()
                .max_h(rems(28.0))
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(
                    img(ImageSource::Image(im))
                        .max_w(rems(41.0))
                        .max_h(rems(26.0))
                        .object_fit(ObjectFit::ScaleDown),
                )
                .into_any_element()
        } else {
            div()
                .max_h(rems(28.0))
                .child(
                    gpui_kit::component::text::TextView::html(
                        "modal-image",
                        format!(
                            "<img src='{}' style='max-width:100%' />",
                            src.replace('\'', "&#39;")
                        ),
                    )
                    .scrollable(true),
                )
                .into_any_element()
        };
        dialog
            .title("Image")
            .w(window.rem_size() * 45.0)
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Close")
                    .ok_variant(ButtonVariant::Secondary),
            )
            .child(content)
    });
}

pub fn open_passphrase_dialog<V: 'static>(
    view: Entity<V>,
    input: Entity<InputState>,
    err: String,
    on_submit: impl Fn(&mut V, &mut Window, &mut Context<V>) + Clone + 'static,
    on_cancel: impl Fn(&mut V, &mut Context<V>) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let initial_focus = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            input.focus_handle(cx).focus(window, cx);
        }
        let view_ok = view.clone();
        let view_cancel = view.clone();
        let on_submit_c = on_submit.clone();
        let on_cancel_c = on_cancel.clone();
        dialog
            .title("Passphrase required")
            .w(window.rem_size() * 26.0)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .ok_text("Open")
                    .on_ok(move |_, window, cx| {
                        view_ok.update(cx, |v, cx| on_submit_c(v, window, cx));
                        true
                    })
                    .on_cancel(move |_, _, cx| {
                        view_cancel.update(cx, |v, cx| on_cancel_c(v, cx));
                        true
                    }),
            )
            .child(
                v_flex()
                    .gap_2()
                    .when(!err.is_empty(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(err.clone()),
                        )
                    })
                    .child(Input::new(&input)),
            )
    });
}

pub fn open_export_dialog<V: 'static>(
    view: Entity<V>,
    on_export_as: impl Fn(&mut V, &str, &str, &mut Window, &mut Context<V>) + Clone + 'static,
    on_custom_dialog: impl Fn(&mut V, &mut Window, &mut Context<V>) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    const EXPORT_GROUPS: &[(&str, &[(&str, &str)])] = &[
        (
            "E-Readers",
            &[
                ("EPUB 3", "epub"),
                ("Kobo KEPUB", "kepub.epub"),
                ("Amazon KFX", "kfx"),
                ("Kindle MOBI", "mobi"),
                ("Kindle AZW3", "azw3"),
            ],
        ),
        (
            "Documents",
            &[
                ("PDF", "pdf"),
                ("Word DOCX", "docx"),
                ("OpenDocument ODT", "odt"),
                ("Rich Text RTF", "rtf"),
                ("PowerPoint PPTX", "pptx"),
                ("FictionBook 2", "fb2"),
            ],
        ),
        (
            "Markup & Web",
            &[
                ("Markdown", "md"),
                ("Plain Text", "txt"),
                ("HTML5", "html"),
                ("HTMLZ", "htmlz"),
                ("TXTZ", "txtz"),
                ("OEB Package", "oeb"),
                ("ZIP Bundle", "zip"),
            ],
        ),
        (
            "Academic & Technical",
            &[
                ("LaTeX (.tex)", "tex"),
                ("Typst (.typ)", "typ"),
                ("AsciiDoc (.adoc)", "adoc"),
                ("Org-mode (.org)", "org"),
                ("reST (.rst)", "rst"),
            ],
        ),
        (
            "Legacy & AI",
            &[
                ("Microsoft Reader (.lit)", "lit"),
                ("PalmDB (.pdb)", "pdb"),
                ("PMLZ", "pmlz"),
                ("Rocket eBook (.rb)", "rb"),
                ("Psion TCR", "tcr"),
                ("RAG Chunks (.json)", "json"),
                ("WebPub Manifest (.webpub.json)", "webpub.json"),
            ],
        ),
    ];

    window.open_dialog(cx, move |dialog, window, cx| {
        let mut groups_col = v_flex().gap_3();
        for &(group_name, formats) in EXPORT_GROUPS {
            let mut row = h_flex().gap_2().flex_wrap();
            for &(label, ext) in formats {
                if !is_supported_output_format(ext) {
                    continue;
                }
                let lbl = label.to_string();
                let ext_s = ext.to_string();
                let view_c = view.clone();
                let on_exp = on_export_as.clone();
                row = row.child(
                    Button::new(format!("exp-fmt-{ext}"))
                        .outline()
                        .label(label)
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            view_c.update(cx, |v, cx| on_exp(v, &lbl, &ext_s, window, cx));
                        }),
                );
            }
            groups_col = groups_col.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .text_color(cx.theme().muted_foreground)
                            .child(group_name.to_uppercase()),
                    )
                    .child(row),
            );
        }

        let view_custom = view.clone();
        let on_custom = on_custom_dialog.clone();
        dialog
            .title("Export / Convert book")
            .w(window.rem_size() * 40.0)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .cancel_text("Cancel")
                    .ok_text("Custom filename\u{2026}")
                    .ok_variant(ButtonVariant::Secondary)
                    .on_ok(move |_, window, cx| {
                        view_custom.update(cx, |v, cx| on_custom(v, window, cx));
                        true
                    }),
            )
            .child(
                div()
                    .id("exp-modal-scroll")
                    .max_h(rems(28.0))
                    .overflow_y_scrollbar()
                    .child(groups_col),
            )
    });
}

pub fn open_quick_look_sheet<V: 'static>(
    view: Entity<V>,
    book: crate::models::RecentBook,
    cover: Option<String>,
    palette: ThemePalette,
    on_open: impl Fn(&mut V, std::path::PathBuf, &mut Window, &mut Context<V>) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let title = crate::library::book_title(&book);
    let subtitle = crate::library::book_subtitle(&book);
    let pct = crate::library::book_pct(&book);
    let fmt = if book.format.is_empty() {
        "EBOOK".to_string()
    } else {
        book.format.to_uppercase()
    };
    let path_str = book.path.clone();
    let exists = std::path::Path::new(&book.path).exists();
    let mins = book.reading_time_secs / 60;
    let total_secs = book.total;
    let current_sec = if total_secs > 0 { book.section + 1 } else { 0 };
    let status_label = match book.status.as_str() {
        "finished" => "Finished",
        "want" => "Want to read",
        _ => "Reading",
    };

    window.open_sheet(cx, move |sheet, _, cx| {
        let view_open = view.clone();
        let on_open_c = on_open.clone();
        let open_path = std::path::PathBuf::from(&path_str);
        let sheet_id = format!("ql-{:x}", crate::library::simple_hash(&path_str));
        sheet
            .title(title.clone())
            .size(rems(25.0))
            .child(
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_4()
                            .items_start()
                            .child(crate::ui_helpers::cover_art(
                                sheet_id,
                                cover.clone(),
                                &title,
                                &book.format,
                                palette,
                                96.0,
                                136.0,
                            ))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(subtitle.clone()),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .pt_1()
                                            .flex_wrap()
                                            .child(Tag::secondary().xsmall().child(fmt.clone()))
                                            .child(Tag::secondary().xsmall().child(status_label)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .p_3()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().secondary)
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .text_xs()
                                    .child(
                                        div()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Progress"),
                                    )
                                    .child(format!("{pct:.0}% (Sec {current_sec}/{total_secs})")),
                            )
                            .child(
                                h_flex()
                                    .justify_between()
                                    .text_xs()
                                    .child(
                                        div()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Time read"),
                                    )
                                    .child(format!("{mins} min")),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .pt_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("File path"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().foreground)
                                            .child(path_str.clone()),
                                    ),
                            ),
                    ),
            )
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("ql-close")
                            .outline()
                            .label("Close")
                            .on_click(|_, window, cx| window.close_sheet(cx)),
                    )
                    .when(exists, |f| {
                        f.child(
                            Button::new("ql-open")
                                .primary()
                                .icon(IconName::BookOpen)
                                .label(if current_sec > 1 {
                                    "Resume book"
                                } else {
                                    "Open book"
                                })
                                .on_click(move |_, window, cx| {
                                    window.close_sheet(cx);
                                    view_open.update(cx, |v, cx| {
                                        on_open_c(v, open_path.clone(), window, cx)
                                    });
                                }),
                        )
                    }),
            )
    });
}

pub fn open_reading_stats_dialog<V: 'static>(
    view: Entity<V>,
    stats: crate::models::ReadingStats,
    on_adjust_goal: impl Fn(&mut V, i32, &mut Context<V>) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let total_mins = stats.total_reading_secs / 60;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    let time_str = if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    };
    window.open_dialog(cx, move |dialog, window, cx| {
        let v_dec = view.clone();
        let v_inc = view.clone();
        let on_dec = on_adjust_goal.clone();
        let on_inc = on_adjust_goal.clone();

        let stat_card = |label: &'static str, value: String, cx: &App| {
            v_flex()
                .flex_1()
                .min_w(rems(7.0))
                .p_2p5()
                .gap_0p5()
                .rounded(cx.theme().radius)
                .bg(cx.theme().secondary)
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(value),
                )
        };

        let goal_max = stats.daily_goal_mins.max(1) as f64;
        let goal_data = vec![
            (
                "Total",
                (total_mins as f64).min(goal_max),
                cx.theme().primary,
            ),
            (
                "Reading",
                stats.reading_count as f64 / stats.total_books.max(1) as f64 * goal_max,
                cx.theme().chart_2,
            ),
            (
                "Finished",
                stats.finished_count as f64 / stats.total_books.max(1) as f64 * goal_max,
                cx.theme().chart_3,
            ),
        ];

        let mut body = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .p_2p5()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div().w(px(92.0)).h(px(92.0)).flex_shrink_0().child(
                            RadialBarChart::new(goal_data)
                                .id("reading-stats-radial-goal")
                                .accessibility_label(format!(
                                    "Reading progress: {total_mins} min read, daily goal {} min",
                                    stats.daily_goal_mins
                                ))
                                .value(|(_, v, _)| *v)
                                .max_value(goal_max)
                                .color(|(_, _, c)| *c)
                                .interactive(false),
                        ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(format!("Daily goal: {} min", stats.daily_goal_mins)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "Total read: {time_str} · {} reading · {} finished",
                                        stats.reading_count, stats.finished_count
                                    )),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(stat_card("Books", stats.total_books.to_string(), cx))
                    .child(stat_card("Reading", stats.reading_count.to_string(), cx))
                    .child(stat_card("Finished", stats.finished_count.to_string(), cx))
                    .child(stat_card("Want", stats.want_count.to_string(), cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(stat_card("Total time", time_str.clone(), cx))
                    .child(stat_card(
                        "Annotations",
                        stats.total_annotations.to_string(),
                        cx,
                    ))
                    .child(stat_card(
                        "Bookmarks",
                        stats.total_bookmarks.to_string(),
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .p_2p5()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .child(format!("Daily reading goal: {} min", stats.daily_goal_mins)),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("goal-dec")
                                    .xsmall()
                                    .outline()
                                    .label("-10m")
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        v_dec.update(cx, |v, cx| on_dec(v, -10, cx));
                                    }),
                            )
                            .child(
                                Button::new("goal-inc")
                                    .xsmall()
                                    .outline()
                                    .label("+10m")
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        v_inc.update(cx, |v, cx| on_inc(v, 10, cx));
                                    }),
                            ),
                    ),
            );

        if !stats.top_books.is_empty() {
            let mut top_col = v_flex().gap_1p5().child(
                div()
                    .text_xs()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child("MOST READ"),
            );
            for (title, secs, pct) in &stats.top_books {
                let b_mins = secs / 60;
                top_col = top_col.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(crate::library::truncate(title, 44)),
                        )
                        .child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{b_mins}m \u{00b7} {pct}%")),
                        ),
                );
            }
            body = body.child(top_col);
        }

        dialog
            .title("Reading stats")
            .w(window.rem_size() * 36.0)
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Close")
                    .ok_variant(ButtonVariant::Secondary),
            )
            .child(body)
    });
}

pub fn open_xray_dialog<V: 'static>(
    view: Entity<V>,
    xray: ebook_rs::XRayIndex,
    palette: ThemePalette,
    on_jump: impl Fn(&mut V, usize, &mut Context<V>) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let mut list = v_flex().gap_2();
        if xray.entities.is_empty() {
            list = list.child(empty_state(
                IconName::Search,
                "No recurring entities",
                "No recurring characters, places, or key terms were detected in this book.",
                palette,
            ));
        } else {
            for (i, entity) in xray.entities.iter().enumerate() {
                let mut ch_row = h_flex().gap_1().flex_wrap().items_center();
                for &sec_idx in entity.chapters.iter().take(6) {
                    let view_c = view.clone();
                    let on_jump_c = on_jump.clone();
                    ch_row = ch_row.child(
                        Button::new(format!("xray-{i}-sec-{sec_idx}"))
                            .xsmall()
                            .outline()
                            .label(format!("Sec {}", sec_idx + 1))
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                view_c.update(cx, |v, cx| on_jump_c(v, sec_idx, cx));
                            }),
                    );
                }
                let mut card = v_flex()
                    .w_full()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                            .child(entity.name.clone()),
                                    )
                                    .child(Tag::secondary().xsmall().child(entity.kind.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} mentions", entity.count)),
                            ),
                    );
                let excerpt = entity.first_appearance.excerpt.trim();
                if !excerpt.is_empty() {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("\"{excerpt}\"")),
                    );
                }
                if !entity.chapters.is_empty() {
                    card = card.child(ch_row);
                }
                list = list.child(card);
            }
        }
        dialog
            .title(format!("X-Ray entities ({})", xray.entities.len()))
            .w(window.rem_size() * 42.0)
            .button_props(
                DialogButtonProps::default()
                    .ok_text("Close")
                    .ok_variant(ButtonVariant::Secondary),
            )
            .child(
                div()
                    .id("xray-scroll")
                    .max_h(rems(28.0))
                    .overflow_y_scrollbar()
                    .child(list),
            )
    });
}
