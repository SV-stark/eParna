use std::cell::Cell;

use gpui_kit::base::{SelectableText, h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant},
    dialog::DialogButtonProps,
    input::{Input, InputState},
    scroll::ScrollableElement as _,
    tag::Tag,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Entity, Focusable as _, ImageSource, InteractiveElement as _, IntoElement as _,
    ObjectFit, ParentElement as _, Styled as _, StyledImage as _, Window, div, img, rems,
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
                        format!("<img src='{}' style='max-width:100%' />", src),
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
