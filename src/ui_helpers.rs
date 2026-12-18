use crate::library::truncate;
use base64::Engine as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable, progress::Progress, select::SearchableVec, tag::Tag,
    text::TextView,
};
use gpui_kit::*;

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bg: Hsla,
    pub fg: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
}

pub const THEME_PRESETS: &[(&str, &str)] = &[
    ("Light", "Light"),
    ("Sepia", "Sepia"),
    ("Dark", "Dark"),
    ("OLED Black", "OLED"),
    ("Nord", "Nord"),
    ("Solarized", "Solarized"),
    ("Solarized Dark", "Sol. Dark"),
    ("E-Ink", "E-Ink"),
    ("Custom", "Custom"),
];

#[derive(Clone, Copy)]
pub struct ReadingProfile {
    pub id: &'static str,
    pub label: &'static str,
    pub theme: &'static str,
    pub font_family: &'static str,
    pub font_size: f32,
    pub line_height: f32,
    pub max_width: f32,
    pub hyphenation: bool,
    pub bionic_reading: bool,
}

pub const READING_PROFILES: &[ReadingProfile] = &[
    ReadingProfile {
        id: "novel",
        label: "Novel",
        theme: "Sepia",
        font_family: "serif",
        font_size: 19.0,
        line_height: 1.65,
        max_width: 720.0,
        hyphenation: true,
        bionic_reading: false,
    },
    ReadingProfile {
        id: "academic",
        label: "Academic",
        theme: "Light",
        font_family: "sans-serif",
        font_size: 16.0,
        line_height: 1.5,
        max_width: 880.0,
        hyphenation: false,
        bionic_reading: false,
    },
    ReadingProfile {
        id: "night",
        label: "Night",
        theme: "OLED Black",
        font_family: "sans-serif",
        font_size: 18.0,
        line_height: 1.6,
        max_width: 760.0,
        hyphenation: false,
        bionic_reading: false,
    },
    ReadingProfile {
        id: "speed",
        label: "Focus",
        theme: "Nord",
        font_family: "sans-serif",
        font_size: 18.0,
        line_height: 1.5,
        max_width: 680.0,
        hyphenation: false,
        bionic_reading: true,
    },
];

pub fn highlight_swatch_color(color: &str) -> Hsla {
    match color {
        "green" => rgb(0x4caf50).into(),
        "blue" => rgb(0x2196f3).into(),
        "pink" => rgb(0xe91e63).into(),
        "purple" => rgb(0x9c27b0).into(),
        _ => rgb(0xffd54f).into(),
    }
}

pub fn highlight_dot(
    id: String,
    color: &str,
    selected: bool,
    ring_color: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let focus_handle = window
        .use_keyed_state(SharedString::from(format!("hd:{id}")), cx, |_, cx| {
            cx.focus_handle().tab_stop(true)
        })
        .read(cx)
        .clone();
    let is_focused = focus_handle.is_focused(window);
    let swatch = highlight_swatch_color(color);
    let on_click = std::rc::Rc::new(on_click);
    let on_key = on_click.clone();
    let mut outer = div()
        .id(id)
        .test_support()
        .track_focus(&focus_handle)
        .w(rems(1.375))
        .h(rems(1.375))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .border_2()
        .border_color(if selected {
            ring_color
        } else if is_focused {
            cx.theme().ring
        } else {
            gpui_kit::transparent_black()
        })
        .on_key_down(move |ev: &KeyDownEvent, window, cx| {
            let k = ev.keystroke.key.as_str();
            if k == "enter" || k == "space" || k == " " {
                on_key(&ClickEvent::default(), window, cx);
            }
        })
        .on_click(move |ev, window, cx| on_click(ev, window, cx));
    outer = outer.child(
        div()
            .w(rems(0.875))
            .h(rems(0.875))
            .rounded_full()
            .bg(swatch),
    );
    outer.into_any_element()
}

#[allow(clippy::too_many_arguments)]
pub fn theme_swatch(
    id: String,
    short_label: &str,
    swatch_palette: ThemePalette,
    selected: bool,
    accent_border: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let focus_handle = window
        .use_keyed_state(SharedString::from(format!("ts:{id}")), cx, |_, cx| {
            cx.focus_handle().tab_stop(true)
        })
        .read(cx)
        .clone();
    let is_focused = focus_handle.is_focused(window);
    let on_click = std::rc::Rc::new(on_click);
    let on_key = on_click.clone();
    v_flex()
        .id(id)
        .test_support()
        .track_focus(&focus_handle)
        .w(rems(6.125))
        .px_2()
        .py_1p5()
        .gap_1()
        .items_center()
        .rounded_md()
        .bg(swatch_palette.bg)
        .text_color(swatch_palette.fg)
        .border_2()
        .border_color(if selected {
            accent_border
        } else if is_focused {
            cx.theme().ring
        } else {
            swatch_palette.border
        })
        .hover(|s| {
            if selected {
                s
            } else {
                s.border_color(swatch_palette.muted)
            }
        })
        .on_key_down(move |ev: &KeyDownEvent, window, cx| {
            let k = ev.keystroke.key.as_str();
            if k == "enter" || k == "space" || k == " " {
                on_key(&ClickEvent::default(), window, cx);
            }
        })
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(div().w(rems(0.75)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Aa"),
                )
                .child(if selected {
                    div().w(rems(0.75)).flex().justify_end().child(
                        Icon::new(IconName::Check)
                            .xsmall()
                            .text_color(accent_border),
                    )
                } else {
                    div().w(rems(0.75))
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(swatch_palette.muted)
                .child(short_label.to_string()),
        )
        .into_any_element()
}

pub fn is_dark_theme(theme: &str) -> bool {
    matches!(theme, "Dark" | "OLED Black" | "Nord" | "Solarized Dark")
}

pub fn parse_hex_color(s: &str) -> Option<Hsla> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(rgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)).into())
}

pub fn theme_palette_for(theme: &str, custom_bg: &str, custom_fg: &str) -> ThemePalette {
    match theme {
        "Dark" => ThemePalette {
            bg: rgb(0x1e1e1e).into(),
            fg: rgb(0xe0e0e0).into(),
            surface: rgb(0x262626).into(),
            border: rgb(0x3a3a3a).into(),
            muted: rgb(0x9ca3af).into(),
        },
        "OLED Black" => ThemePalette {
            bg: rgb(0x000000).into(),
            fg: rgb(0xd4d4d4).into(),
            surface: rgb(0x121212).into(),
            border: rgb(0x262626).into(),
            muted: rgb(0x888888).into(),
        },
        "Sepia" => ThemePalette {
            bg: rgb(0xf4ecd8).into(),
            fg: rgb(0x5b4636).into(),
            surface: rgb(0xebe0c6).into(),
            border: rgb(0xd5c6a8).into(),
            muted: rgb(0x826c58).into(),
        },
        "Nord" => ThemePalette {
            bg: rgb(0x2e3440).into(),
            fg: rgb(0xeceff4).into(),
            surface: rgb(0x3b4252).into(),
            border: rgb(0x4c566a).into(),
            muted: rgb(0xa3b1c6).into(),
        },
        "Solarized" => ThemePalette {
            bg: rgb(0xfdf6e3).into(),
            fg: rgb(0x657b83).into(),
            surface: rgb(0xeee8d5).into(),
            border: rgb(0xd8d0b8).into(),
            muted: rgb(0x839496).into(),
        },
        "Solarized Dark" => ThemePalette {
            bg: rgb(0x002b36).into(),
            fg: rgb(0x839496).into(),
            surface: rgb(0x073642).into(),
            border: rgb(0x1b4b57).into(),
            muted: rgb(0x657b83).into(),
        },
        "E-Ink" => ThemePalette {
            bg: rgb(0xffffff).into(),
            fg: rgb(0x000000).into(),
            surface: rgb(0xf5f5f5).into(),
            border: rgb(0x222222).into(),
            muted: rgb(0x444444).into(),
        },
        "Custom" => {
            let bg = parse_hex_color(custom_bg).unwrap_or(rgb(0xffffff).into());
            let fg = parse_hex_color(custom_fg).unwrap_or(rgb(0x202020).into());
            ThemePalette {
                bg,
                fg,
                surface: bg,
                border: rgb(0x888888).into(),
                muted: rgb(0x777777).into(),
            }
        }
        _ => ThemePalette {
            bg: rgb(0xffffff).into(),
            fg: rgb(0x202020).into(),
            surface: rgb(0xf7f7f8).into(),
            border: rgb(0xe2e2e6).into(),
            muted: rgb(0x6b7280).into(),
        },
    }
}

pub fn collect_font_families(cx: &App) -> SearchableVec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for generic in ["sans-serif", "serif", "monospace", "system-ui"] {
        let s = generic.to_string();
        if seen.insert(s.to_ascii_lowercase()) {
            items.push(s);
        }
    }
    let mut system_fonts = cx.text_system().all_font_names();
    system_fonts.sort_by_key(|a| a.to_ascii_lowercase());
    for font in system_fonts {
        let trimmed = font.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
            items.push(trimmed.to_string());
        }
    }
    SearchableVec::new(items)
}

pub fn section_heading(text: &str) -> AnyElement {
    div()
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_string())
        .into_any_element()
}

pub fn empty_state(
    icon: IconName,
    title: &str,
    description: &str,
    palette: ThemePalette,
) -> AnyElement {
    v_flex()
        .w_full()
        .p_6()
        .gap_2()
        .items_center()
        .rounded_lg()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .child(
            div()
                .p_2()
                .rounded_full()
                .bg(palette.bg)
                .border_1()
                .border_color(palette.border)
                .child(Icon::new(icon).text_color(palette.muted)),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.fg)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_xs()
                .text_color(palette.muted)
                .text_align(TextAlign::Center)
                .child(description.to_string()),
        )
        .into_any_element()
}

pub fn app_icon_data_uri() -> &'static str {
    static URI: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URI.get_or_init(|| {
        let bytes = include_bytes!("../assets/icons/64x64.png");
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        format!("data:image/png;base64,{b64}")
    })
}

pub fn cover_art(
    id: String,
    cover: Option<String>,
    title: &str,
    format: &str,
    palette: ThemePalette,
    w: f32,
    h: f32,
) -> AnyElement {
    match cover {
        Some(uri) => {
            let child = if uri.starts_with("data:") {
                TextView::html(
                    id,
                    format!("<img src=\"{uri}\" width=\"{w}\" height=\"{h}\"/>"),
                )
                .into_any_element()
            } else {
                img(std::path::PathBuf::from(uri))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            };
            div()
                .w(px(w))
                .h(px(h))
                .rounded_md()
                .border_1()
                .border_color(palette.border)
                .shadow_sm()
                .overflow_hidden()
                .child(child)
                .into_any_element()
        }
        None => {
            let fmt_label = if format.is_empty() {
                "EBOOK".to_string()
            } else {
                format.to_uppercase()
            };
            let is_mini = w < 90.0;
            h_flex()
                .w(px(w))
                .h(px(h))
                .rounded_md()
                .bg(palette.bg)
                .border_1()
                .border_color(palette.border)
                .shadow_sm()
                .overflow_hidden()
                .child(
                    div()
                        .w(px(if is_mini { 4.0 } else { 6.0 }))
                        .h_full()
                        .bg(palette.border),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .h_full()
                        .p(px(if is_mini { 5.0 } else { 10.0 }))
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(if is_mini { 9.0 } else { 12.0 }))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.fg)
                                .child(truncate(title, if is_mini { 18 } else { 42 })),
                        )
                        .child(if is_mini {
                            div()
                                .text_size(px(8.0))
                                .text_color(palette.muted)
                                .child(fmt_label)
                                .into_any_element()
                        } else {
                            div()
                                .child(Tag::secondary().xsmall().child(fmt_label))
                                .into_any_element()
                        }),
                )
                .into_any_element()
        }
    }
}

pub struct BookTileMeta {
    pub id: String,
    pub cover: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub format: String,
    pub pct: f32,
}

pub fn grid_tile(
    meta: BookTileMeta,
    palette: ThemePalette,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    actions: AnyElement,
) -> AnyElement {
    let BookTileMeta {
        id,
        cover,
        title,
        subtitle,
        format,
        pct,
    } = meta;
    v_flex()
        .w(rems(11.0))
        .gap_2()
        .p_2p5()
        .rounded_lg()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .hover(|s| s.border_color(palette.muted))
        .child(
            v_flex()
                .id(format!("{id}-body"))
                .gap_2()
                .on_click(on_open)
                .child(cover_art(
                    format!("{id}-c"),
                    cover,
                    &title,
                    &format,
                    palette,
                    156.0,
                    210.0,
                ))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(truncate(&title, 30)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.muted)
                        .child(truncate(&subtitle, 34)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(Progress::new(format!("{id}-p")).value(pct)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .child(format!("{pct:.0}%")),
                        ),
                ),
        )
        .child(actions)
        .into_any_element()
}

pub fn wide_tile(
    meta: BookTileMeta,
    palette: ThemePalette,
    on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    actions: AnyElement,
) -> AnyElement {
    let BookTileMeta {
        id,
        cover,
        title,
        subtitle,
        format,
        pct,
    } = meta;
    h_flex()
        .w(rems(22.5))
        .gap_3()
        .p_3()
        .rounded_lg()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .hover(|s| s.border_color(palette.muted))
        .child(
            div()
                .id(format!("{id}-cov"))
                .on_click(on_open)
                .child(cover_art(
                    format!("{id}-c"),
                    cover,
                    &title,
                    &format,
                    palette,
                    74.0,
                    104.0,
                )),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(truncate(&title, 38)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.muted)
                        .child(truncate(&subtitle, 44)),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .child(Progress::new(format!("{id}-p")).value(pct)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.muted)
                                .child(format!("{pct:.0}%")),
                        ),
                )
                .child(actions),
        )
        .into_any_element()
}

pub fn busy_toast(message: &str, palette: ThemePalette) -> AnyElement {
    h_flex()
        .gap_2()
        .items_center()
        .absolute()
        .bottom(rems(3.0))
        .right(rems(1.0))
        .px_3()
        .py_2()
        .rounded_md()
        .bg(palette.surface)
        .border_1()
        .border_color(palette.border)
        .shadow_md()
        .text_xs()
        .text_color(palette.fg)
        .child(gpui_kit::component::spinner::Spinner::new().small())
        .child(message.to_string())
        .into_any_element()
}

pub fn setting_row(label: &str, value: String, minus: AnyElement, plus: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .justify_between()
        .items_center()
        .gap_3()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(label.to_string()),
        )
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .child(minus)
                .child(
                    div()
                        .w(rems(4.0))
                        .text_xs()
                        .text_align(TextAlign::Center)
                        .child(value),
                )
                .child(plus),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn test_theme_helpers_and_custom_hex() {
        assert!(is_dark_theme("Dark"));
        assert!(is_dark_theme("OLED Black"));
        assert!(!is_dark_theme("Light"));
        assert!(!is_dark_theme("Sepia"));

        assert!(parse_hex_color("#1e1e1e").is_some());
        assert!(parse_hex_color("abcdef").is_some());
        assert!(parse_hex_color("bad").is_none());

        let custom = theme_palette_for("Custom", "#112233", "#eeeeee");
        assert_ne!(custom.bg, custom.fg);

        let yellow = highlight_swatch_color("yellow");
        let green = highlight_swatch_color("green");
        assert_ne!(yellow, green);
    }
}

#[cfg(test)]
mod gpui_tests {
    use super::{highlight_dot, theme_palette_for, theme_swatch};
    use gpui_kit::base::v_flex;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, rgb,
    };

    struct SwatchTestView {
        selected_theme: &'static str,
        selected_color: &'static str,
    }

    impl Render for SwatchTestView {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let dark_palette = theme_palette_for("Dark", "", "");
            let view_theme = cx.entity().clone();
            let view_color = cx.entity().clone();
            v_flex()
                .gap_2()
                .p_2()
                .child(theme_swatch(
                    "swatch-dark".to_string(),
                    "Dark",
                    dark_palette,
                    self.selected_theme == "Dark",
                    rgb(0x3b82f6).into(),
                    move |_, _, cx| {
                        view_theme.update(cx, |this, cx| {
                            this.selected_theme = "Dark";
                            cx.notify();
                        });
                    },
                    window,
                    cx,
                ))
                .child(highlight_dot(
                    "dot-green".to_string(),
                    "green",
                    self.selected_color == "green",
                    rgb(0x4caf50).into(),
                    move |_, _, cx| {
                        view_color.update(cx, |this, cx| {
                            this.selected_color = "green";
                            cx.notify();
                        });
                    },
                    window,
                    cx,
                ))
        }
    }

    #[gpui_kit::test]
    async fn test_theme_swatch_and_highlight_dot_headless_clicks(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (view, window) = cx.add_window_view(|_, _| SwatchTestView {
            selected_theme: "Light",
            selected_color: "yellow",
        });

        window.update(|window, cx| {
            window.render_frame(cx);
            window.click("swatch-dark", cx);
            window.click("dot-green", cx);
        });

        view.read_with(cx, |this, _| {
            assert_eq!(this.selected_theme, "Dark");
            assert_eq!(this.selected_color, "green");
        });
    }
}
