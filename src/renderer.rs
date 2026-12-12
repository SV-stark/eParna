use crate::css_cascade::{
    CssRuleSet, ElemSnap, extract_style_blocks, insert_soft_hyphens, serialize_dom_node_xml,
    to_subscript, to_superscript,
};
use crate::models::Annotation;
use crate::ui_helpers::{ThemePalette, highlight_swatch_color};
use base64::Engine as _;
use ebook_rs::{DomNode, EbookDomTree, SyntaxHighlightEngine, decode_html_entities};
use gpui_kit::base::{
    TextSelectionHandle, TextSelectionRegistration, TextSelectionRun, h_flex, v_flex,
};
use gpui_kit::*;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};

pub type LinkClickCallback = Arc<dyn Fn(&str, &mut Window, &mut App) + Send + Sync>;
pub type ImageCache = Arc<Mutex<HashMap<u64, Arc<Image>>>>;
pub type SelectionAnchorSlot = Arc<Mutex<Option<SelectionAnchor>>>;
pub type LinkPosSlot = Arc<Mutex<Option<Point<Pixels>>>>;

#[derive(Clone, Debug)]
pub struct SelectionAnchor {
    pub bounds: Bounds<Pixels>,
    pub block_index: usize,
    pub char_range: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatDir {
    Left,
    Right,
}

/// Render configuration for a single reading column.
pub struct RenderConfig<'a> {
    pub id_prefix: &'a str,
    pub order_base: u64,
    pub theme: &'a str,
    pub palette: ThemePalette,
    pub base_font_size: f32,
    pub line_height: f32,
    pub font_family: &'a str,
    pub text_align: &'a str,
    pub rtl_mode: bool,
    pub hyphenation: bool,
    pub book_lang: &'a str,
    pub column_px: f32,
    pub annotations: &'a [Annotation],
    pub active_search: Option<&'a str>,
    pub tts_highlight: Option<&'a str>,
    pub image_cache: &'a ImageCache,
    pub on_link_click: LinkClickCallback,
    pub selection_anchor: &'a SelectionAnchorSlot,
    pub last_link_pos: &'a LinkPosSlot,
}

#[derive(Clone, Debug, Default)]
pub struct CssBoxStyle {
    pub display_none: bool,
    pub visibility_hidden: bool,
    pub color: Option<Hsla>,
    pub background_color: Option<Hsla>,
    pub font_size_px: Option<f32>,
    pub font_weight: Option<FontWeight>,
    pub font_style: Option<FontStyle>,
    pub font_family: Option<String>,
    pub text_align: Option<TextAlign>,
    pub underline: bool,
    pub line_through: bool,
    pub small_caps: bool,
    pub text_transform: Option<TextTransform>,
    pub text_indent_px: Option<f32>,
    pub line_height_px: Option<f32>,
    /// [top, right, bottom, left]
    pub margin: [Option<f32>; 4],
    /// [top, right, bottom, left]
    pub padding: [Option<f32>; 4],
    /// [top, right, bottom, left]
    pub border_widths: [f32; 4],
    /// [top, right, bottom, left]
    pub border_colors: [Option<Hsla>; 4],
    pub border_radius: Option<f32>,
    pub width_px: Option<f32>,
    pub max_width_px: Option<f32>,
    pub height_px: Option<f32>,
    pub rtl: Option<bool>,
    pub float_dir: Option<FloatDir>,
    pub drop_cap: bool,
    pub keep_with_next: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextTransform {
    Uppercase,
    Lowercase,
    Capitalize,
}

impl CssBoxStyle {
    /// Inheritable properties passed from parent container to children.
    fn inherited_only(&self) -> Self {
        Self {
            color: self.color,
            font_size_px: self.font_size_px,
            font_weight: self.font_weight,
            font_style: self.font_style,
            font_family: self.font_family.clone(),
            text_align: self.text_align,
            underline: self.underline,
            line_through: self.line_through,
            small_caps: self.small_caps,
            text_transform: self.text_transform,
            line_height_px: self.line_height_px,
            rtl: self.rtl,
            ..Default::default()
        }
    }
}

fn is_dark_theme(theme: &str) -> bool {
    matches!(theme, "Dark" | "OLED Black" | "Nord" | "Solarized Dark")
}

pub fn hsla_luminance(c: Hsla) -> f32 {
    let rgba: Rgba = c.into();
    0.2126 * rgba.r + 0.7152 * rgba.g + 0.0722 * rgba.b
}

pub fn is_palette_dark(theme: &str, palette: &ThemePalette) -> bool {
    is_dark_theme(theme) || (theme == "Custom" && hsla_luminance(palette.bg) < 0.45)
}

fn adapt_fg_for_theme(color: Hsla, theme: &str, palette: &ThemePalette) -> Hsla {
    if is_palette_dark(theme, palette) {
        if hsla_luminance(color) < 0.25 {
            return palette.fg;
        }
    } else if matches!(theme, "Sepia" | "Solarized" | "E-Ink" | "Custom")
        && hsla_luminance(color) < 0.15
    {
        return palette.fg;
    }
    color
}

fn adapt_bg_for_theme(color: Hsla, theme: &str, palette: &ThemePalette) -> Option<Hsla> {
    if color.a < 0.01 {
        return None;
    }
    if is_palette_dark(theme, palette) && hsla_luminance(color) > 0.80 {
        return None;
    }
    if matches!(theme, "Sepia" | "Solarized" | "E-Ink") && hsla_luminance(color) > 0.90 {
        return None;
    }
    Some(color)
}

fn adapt_border_for_theme(color: Hsla, theme: &str, palette: &ThemePalette) -> Hsla {
    if is_palette_dark(theme, palette) && hsla_luminance(color) < 0.22 {
        return palette.border;
    }
    color
}

pub fn parse_css_length(val: &str, font_size: f32, container_px: f32) -> Option<f32> {
    let v = val.trim().to_ascii_lowercase();
    if v == "0" || v == "0px" || v == "0em" || v == "0rem" || v == "0pt" {
        return Some(0.0);
    }
    if let Some(num) = v.strip_suffix("px") {
        return num.trim().parse::<f32>().ok();
    }
    if let Some(num) = v.strip_suffix("pt") {
        return num.trim().parse::<f32>().ok().map(|n| n * 1.333_333);
    }
    if let Some(num) = v.strip_suffix("rem") {
        return num.trim().parse::<f32>().ok().map(|n| n * font_size);
    }
    if let Some(num) = v.strip_suffix("em") {
        return num.trim().parse::<f32>().ok().map(|n| n * font_size);
    }
    if let Some(num) = v.strip_suffix('%') {
        return num
            .trim()
            .parse::<f32>()
            .ok()
            .map(|n| (n / 100.0) * container_px);
    }
    None
}

pub fn parse_css_color(val: &str) -> Option<Hsla> {
    let v = val.trim().to_ascii_lowercase();
    if v == "transparent" {
        return Some(transparent_black());
    }
    if let Some(hex) = v.strip_prefix('#') {
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                let packed = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                return Some(rgb(packed).into());
            }
            6 => {
                let packed = u32::from_str_radix(hex, 16).ok()?;
                return Some(rgb(packed).into());
            }
            8 => {
                let packed = u32::from_str_radix(hex, 16).ok()?;
                return Some(rgba(packed).into());
            }
            _ => return None,
        }
    }
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 3 {
            let r = parts[0].trim().parse::<u8>().ok()?;
            let g = parts[1].trim().parse::<u8>().ok()?;
            let b = parts[2].trim().parse::<u8>().ok()?;
            return Some(rgb(((r as u32) << 16) | ((g as u32) << 8) | (b as u32)).into());
        }
    }
    if let Some(inner) = v.strip_prefix("rgba(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 4 {
            let r = parts[0].trim().parse::<u8>().ok()?;
            let g = parts[1].trim().parse::<u8>().ok()?;
            let b = parts[2].trim().parse::<u8>().ok()?;
            let a = (parts[3].trim().parse::<f32>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u32;
            return Some(
                rgba(((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | a).into(),
            );
        }
    }
    let named = match v.as_str() {
        "black" => Some(0x000000),
        "white" => Some(0xffffff),
        "red" => Some(0xff0000),
        "green" => Some(0x008000),
        "blue" => Some(0x0000ff),
        "yellow" => Some(0xffff00),
        "orange" => Some(0xffa500),
        "purple" => Some(0x800080),
        "pink" => Some(0xffc0cb),
        "brown" => Some(0xa52a2a),
        "gray" | "grey" => Some(0x808080),
        "silver" => Some(0xc0c0c0),
        "darkgray" | "darkgrey" => Some(0xa9a9a9),
        "lightgray" | "lightgrey" => Some(0xd3d3d3),
        "navy" => Some(0x000080),
        "teal" => Some(0x008080),
        "maroon" => Some(0x800000),
        "olive" => Some(0x808000),
        "cyan" | "aqua" => Some(0x00ffff),
        "magenta" | "fuchsia" => Some(0xff00ff),
        _ => None,
    };
    named.map(|c| rgb(c).into())
}

fn parse_four_lengths(val: &str, font_size: f32, container_px: f32) -> [Option<f32>; 4] {
    let parts: Vec<&str> = val.split_whitespace().collect();
    let p = |s: &str| parse_css_length(s, font_size, container_px);
    match parts.len() {
        1 => {
            let v = p(parts[0]);
            [v, v, v, v]
        }
        2 => {
            let tb = p(parts[0]);
            let lr = p(parts[1]);
            [tb, lr, tb, lr]
        }
        3 => {
            let t = p(parts[0]);
            let lr = p(parts[1]);
            let b = p(parts[2]);
            [t, lr, b, lr]
        }
        4 => [p(parts[0]), p(parts[1]), p(parts[2]), p(parts[3])],
        _ => [None; 4],
    }
}

fn parse_border_shorthand(val: &str, font_size: f32) -> (f32, Option<Hsla>) {
    let lower = val.trim().to_ascii_lowercase();
    if lower == "none" || lower == "0" {
        return (0.0, None);
    }
    let mut width = 1.0_f32;
    let mut color = None;
    for tok in val.split_whitespace() {
        let tl = tok.to_ascii_lowercase();
        if tl == "thin" {
            width = 1.0;
        } else if tl == "medium" {
            width = 2.0;
        } else if tl == "thick" {
            width = 3.0;
        } else if matches!(
            tl.as_str(),
            "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset"
        ) {
            continue;
        } else if let Some(w) = parse_css_length(tok, font_size, font_size) {
            width = w.max(0.0);
        } else if let Some(c) = parse_css_color(tok) {
            color = Some(c);
        }
    }
    (width, color)
}

fn apply_inline_css(
    style: &mut CssBoxStyle,
    css: &str,
    base_font_size: f32,
    column_px: f32,
    theme: &str,
    palette: &ThemePalette,
) {
    for decl in css.split(';') {
        let decl = decl.trim();
        if decl.is_empty() {
            continue;
        }
        let Some((raw_k, raw_v)) = decl.split_once(':') else {
            continue;
        };
        let prop = raw_k.trim().to_ascii_lowercase();
        let val = raw_v.trim().trim_end_matches("!important").trim();
        if val.is_empty() {
            continue;
        }
        apply_css_declaration(style, &prop, val, base_font_size, column_px, theme, palette);
    }
}

fn apply_css_declaration(
    style: &mut CssBoxStyle,
    prop: &str,
    val: &str,
    base_font_size: f32,
    column_px: f32,
    theme: &str,
    palette: &ThemePalette,
) {
    let current_fs = style.font_size_px.unwrap_or(base_font_size);
    match prop {
        "display" if val.eq_ignore_ascii_case("none") => style.display_none = true,
        "visibility" if val.eq_ignore_ascii_case("hidden") => style.visibility_hidden = true,
        "color" => {
            if let Some(c) = parse_css_color(val) {
                style.color = Some(adapt_fg_for_theme(c, theme, palette));
            }
        }
        "background-color" | "background" => {
            for tok in val.split_whitespace() {
                if let Some(c) = parse_css_color(tok) {
                    style.background_color = adapt_bg_for_theme(c, theme, palette);
                    break;
                }
            }
        }
        "font-size" => {
            let vl = val.to_ascii_lowercase();
            let fs = match vl.as_str() {
                "xx-small" => Some(base_font_size * 0.6),
                "x-small" => Some(base_font_size * 0.75),
                "small" | "smaller" => Some(current_fs * 0.85),
                "medium" => Some(base_font_size),
                "large" | "larger" => Some(current_fs * 1.2),
                "x-large" => Some(base_font_size * 1.5),
                "xx-large" => Some(base_font_size * 2.0),
                _ => parse_css_length(val, current_fs, current_fs),
            };
            if let Some(px_val) = fs {
                style.font_size_px = Some(px_val.clamp(8.0, 96.0));
            }
        }
        "font-weight" => {
            let vl = val.to_ascii_lowercase();
            style.font_weight = match vl.as_str() {
                "bold" | "bolder" | "700" | "800" | "900" => Some(FontWeight::BOLD),
                "600" => Some(FontWeight::SEMIBOLD),
                "500" => Some(FontWeight::MEDIUM),
                "normal" | "400" => Some(FontWeight::NORMAL),
                "light" | "lighter" | "300" | "200" | "100" => Some(FontWeight::LIGHT),
                _ => None,
            };
        }
        "font-style" => {
            let vl = val.to_ascii_lowercase();
            style.font_style = match vl.as_str() {
                "italic" | "oblique" => Some(FontStyle::Italic),
                "normal" => Some(FontStyle::Normal),
                _ => None,
            };
        }
        "font-family" => {
            let lower = val.to_ascii_lowercase();
            if lower.contains("mono") || lower.contains("consolas") || lower.contains("courier") {
                style.font_family = Some(resolve_font_family("monospace"));
            } else if let Some(first) = val.split(',').next() {
                let clean = first.trim().trim_matches(['"', '\'']).trim();
                let cl = clean.to_ascii_lowercase();
                if !clean.is_empty()
                    && !matches!(
                        cl.as_str(),
                        "serif" | "sans-serif" | "inherit" | "initial" | "unset" | "default"
                    )
                {
                    style.font_family = Some(clean.to_string());
                }
            }
        }
        "text-align" => {
            style.text_align = match val.to_ascii_lowercase().as_str() {
                "center" => Some(TextAlign::Center),
                "right" | "end" => Some(TextAlign::Right),
                "left" | "start" | "justify" => Some(TextAlign::Left),
                _ => None,
            };
        }
        "text-decoration" | "text-decoration-line" => {
            let vl = val.to_ascii_lowercase();
            if vl.contains("underline") {
                style.underline = true;
            }
            if vl.contains("line-through") {
                style.line_through = true;
            }
            if vl == "none" {
                style.underline = false;
                style.line_through = false;
            }
        }
        "text-transform" => {
            style.text_transform = match val.to_ascii_lowercase().as_str() {
                "uppercase" => Some(TextTransform::Uppercase),
                "lowercase" => Some(TextTransform::Lowercase),
                "capitalize" => Some(TextTransform::Capitalize),
                "none" => None,
                _ => style.text_transform,
            };
        }
        "text-indent" => {
            if let Some(ind) = parse_css_length(val, current_fs, column_px) {
                style.text_indent_px = Some(ind.max(0.0));
            }
        }
        "line-height" => {
            if let Ok(mult) = val.parse::<f32>() {
                style.line_height_px = Some((mult * current_fs).clamp(10.0, 120.0));
            } else if let Some(lh) = parse_css_length(val, current_fs, current_fs) {
                style.line_height_px = Some(lh.clamp(10.0, 120.0));
            }
        }
        "margin" => {
            let m = parse_four_lengths(val, current_fs, column_px);
            for i in 0..4 {
                if m[i].is_some() {
                    style.margin[i] = m[i];
                }
            }
        }
        "margin-top" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.margin[0] = Some(v);
            }
        }
        "margin-right" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.margin[1] = Some(v);
            }
        }
        "margin-bottom" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.margin[2] = Some(v);
            }
        }
        "margin-left" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.margin[3] = Some(v);
            }
        }
        "padding" => {
            let p = parse_four_lengths(val, current_fs, column_px);
            for i in 0..4 {
                if p[i].is_some() {
                    style.padding[i] = p[i];
                }
            }
        }
        "padding-top" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.padding[0] = Some(v);
            }
        }
        "padding-right" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.padding[1] = Some(v);
            }
        }
        "padding-bottom" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.padding[2] = Some(v);
            }
        }
        "padding-left" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.padding[3] = Some(v);
            }
        }
        "border" => {
            let (w, c) = parse_border_shorthand(val, current_fs);
            let c = c.map(|col| adapt_border_for_theme(col, theme, palette));
            style.border_widths = [w, w, w, w];
            style.border_colors = [c, c, c, c];
        }
        "border-top" => {
            let (w, c) = parse_border_shorthand(val, current_fs);
            style.border_widths[0] = w;
            style.border_colors[0] = c.map(|col| adapt_border_for_theme(col, theme, palette));
        }
        "border-right" => {
            let (w, c) = parse_border_shorthand(val, current_fs);
            style.border_widths[1] = w;
            style.border_colors[1] = c.map(|col| adapt_border_for_theme(col, theme, palette));
        }
        "border-bottom" => {
            let (w, c) = parse_border_shorthand(val, current_fs);
            style.border_widths[2] = w;
            style.border_colors[2] = c.map(|col| adapt_border_for_theme(col, theme, palette));
        }
        "border-left" => {
            let (w, c) = parse_border_shorthand(val, current_fs);
            style.border_widths[3] = w;
            style.border_colors[3] = c.map(|col| adapt_border_for_theme(col, theme, palette));
        }
        "border-color" => {
            if let Some(c) = parse_css_color(val) {
                let c = adapt_border_for_theme(c, theme, palette);
                style.border_colors = [Some(c), Some(c), Some(c), Some(c)];
            }
        }
        "border-radius" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.border_radius = Some(v.max(0.0));
            }
        }
        "width" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.width_px = Some(v.max(0.0));
            }
        }
        "max-width" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.max_width_px = Some(v.max(0.0));
            }
        }
        "height" => {
            if let Some(v) = parse_css_length(val, current_fs, column_px) {
                style.height_px = Some(v.max(0.0));
            }
        }
        "direction" => {
            if val.eq_ignore_ascii_case("rtl") {
                style.rtl = Some(true);
            } else if val.eq_ignore_ascii_case("ltr") {
                style.rtl = Some(false);
            }
        }
        "font-variant" => {
            if val.to_ascii_lowercase().contains("small-caps") {
                style.small_caps = true;
            }
        }
        "float" => match val.to_ascii_lowercase().as_str() {
            "left" => style.float_dir = Some(FloatDir::Left),
            "right" => style.float_dir = Some(FloatDir::Right),
            "none" => style.float_dir = None,
            _ => {}
        },
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_node_style<K, V, S>(
    tag: &str,
    attrs: &HashMap<K, V, S>,
    parent: &CssBoxStyle,
    cfg: &RenderConfig<'_>,
    css_rules: &CssRuleSet,
    ancestors: &[ElemSnap],
    prev_sibling: Option<&ElemSnap>,
    current_snap: &ElemSnap,
    is_first_child: bool,
) -> CssBoxStyle
where
    K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
    V: AsRef<str>,
    S: std::hash::BuildHasher,
{
    let mut style = parent.inherited_only();
    let base_fs = cfg.base_font_size;

    // Tag defaults
    match tag {
        "h1" => {
            style.font_size_px = Some(base_fs * 1.9);
            style.font_weight = Some(FontWeight::BOLD);
            style.margin[0] = Some(base_fs * 0.8);
            style.margin[2] = Some(base_fs * 0.45);
            style.keep_with_next = true;
        }
        "h2" => {
            style.font_size_px = Some(base_fs * 1.55);
            style.font_weight = Some(FontWeight::BOLD);
            style.margin[0] = Some(base_fs * 0.7);
            style.margin[2] = Some(base_fs * 0.4);
            style.keep_with_next = true;
        }
        "h3" => {
            style.font_size_px = Some(base_fs * 1.3);
            style.font_weight = Some(FontWeight::BOLD);
            style.margin[0] = Some(base_fs * 0.6);
            style.margin[2] = Some(base_fs * 0.35);
            style.keep_with_next = true;
        }
        "h4" => {
            style.font_size_px = Some(base_fs * 1.15);
            style.font_weight = Some(FontWeight::SEMIBOLD);
            style.margin[0] = Some(base_fs * 0.5);
            style.margin[2] = Some(base_fs * 0.3);
            style.keep_with_next = true;
        }
        "h5" => {
            style.font_size_px = Some(base_fs * 1.0);
            style.font_weight = Some(FontWeight::SEMIBOLD);
            style.margin[0] = Some(base_fs * 0.4);
            style.margin[2] = Some(base_fs * 0.25);
            style.keep_with_next = true;
        }
        "h6" => {
            style.font_size_px = Some(base_fs * 0.9);
            style.font_weight = Some(FontWeight::SEMIBOLD);
            style.margin[0] = Some(base_fs * 0.35);
            style.margin[2] = Some(base_fs * 0.2);
            style.keep_with_next = true;
        }
        "p" => {
            style.margin[2] = Some(base_fs * 0.65);
        }
        "blockquote" => {
            style.margin = [
                Some(base_fs * 0.6),
                Some(0.0),
                Some(base_fs * 0.6),
                Some(0.0),
            ];
            style.padding = [Some(4.0), Some(0.0), Some(4.0), Some(14.0)];
            style.border_widths = [0.0, 0.0, 0.0, 3.0];
            style.border_colors = [None, None, None, Some(cfg.palette.border)];
        }
        "pre" => {
            style.font_family = Some(resolve_font_family("monospace"));
            style.font_size_px = Some((base_fs * 0.88).max(11.0));
            style.background_color = Some(cfg.palette.surface);
            style.padding = [Some(10.0), Some(12.0), Some(10.0), Some(12.0)];
            style.margin[2] = Some(base_fs * 0.65);
            style.border_radius = Some(6.0);
        }
        "b" | "strong" => {
            style.font_weight = Some(FontWeight::BOLD);
        }
        "i" | "em" | "cite" | "dfn" | "var" => {
            style.font_style = Some(FontStyle::Italic);
        }
        "u" | "ins" => {
            style.underline = true;
        }
        "s" | "del" | "strike" => {
            style.line_through = true;
        }
        "code" | "kbd" | "samp" | "tt" => {
            style.font_family = Some(resolve_font_family("monospace"));
            style.background_color = Some(cfg.palette.surface);
        }
        "small" | "sub" | "sup" => {
            let cur = style.font_size_px.unwrap_or(base_fs);
            style.font_size_px = Some((cur * 0.82).max(10.0));
        }
        "big" => {
            let cur = style.font_size_px.unwrap_or(base_fs);
            style.font_size_px = Some(cur * 1.2);
        }
        "mark" => {
            style.background_color = Some(rgb(0xffd54f).into());
            style.color = Some(rgb(0x111111).into());
        }
        "figure" => {
            style.margin[0] = Some(base_fs * 0.8);
            style.margin[2] = Some(base_fs * 0.8);
            style.text_align = Some(TextAlign::Center);
        }
        "figcaption" => {
            style.font_size_px = Some((base_fs * 0.88).max(11.0));
            style.font_style = Some(FontStyle::Italic);
            style.color = Some(cfg.palette.muted);
            style.margin[0] = Some(4.0);
            style.text_align = Some(TextAlign::Center);
        }
        "dl" => {
            style.margin[0] = Some(base_fs * 0.5);
            style.margin[2] = Some(base_fs * 0.5);
        }
        "dt" => {
            style.font_weight = Some(FontWeight::BOLD);
            style.margin[0] = Some(base_fs * 0.4);
        }
        "dd" => {
            style.margin[3] = Some(20.0);
            style.margin[2] = Some(base_fs * 0.35);
        }
        "details" => {
            style.background_color = Some(cfg.palette.surface);
            style.border_widths = [1.0, 1.0, 1.0, 1.0];
            style.border_colors = [
                Some(cfg.palette.border),
                Some(cfg.palette.border),
                Some(cfg.palette.border),
                Some(cfg.palette.border),
            ];
            style.border_radius = Some(6.0);
            style.padding = [Some(8.0), Some(12.0), Some(8.0), Some(12.0)];
            style.margin[2] = Some(base_fs * 0.65);
        }
        "summary" => {
            style.font_weight = Some(FontWeight::SEMIBOLD);
            style.margin[2] = Some(4.0);
        }
        "a" if attrs.contains_key("href") => {
            style.color = Some(if is_palette_dark(cfg.theme, &cfg.palette) {
                rgb(0x8ab4f8).into()
            } else {
                rgb(0x2563eb).into()
            });
            style.underline = true;
        }
        _ => {}
    }

    if let Some(dir) = attrs.get("dir").map(AsRef::as_ref) {
        if dir.eq_ignore_ascii_case("rtl") {
            style.rtl = Some(true);
        } else if dir.eq_ignore_ascii_case("ltr") {
            style.rtl = Some(false);
        }
    }
    if let Some(align) = attrs.get("align").map(AsRef::as_ref) {
        style.text_align = match align.to_ascii_lowercase().as_str() {
            "center" => Some(TextAlign::Center),
            "right" => Some(TextAlign::Right),
            "left" | "justify" => Some(TextAlign::Left),
            _ => style.text_align,
        };
    }

    if current_snap.classes.iter().any(|c| {
        matches!(
            c.as_str(),
            "dropcap" | "drop-cap" | "first-letter" | "lettrine"
        )
    }) {
        style.drop_cap = true;
    }

    for (prop, val) in
        css_rules.matching_declaration_pairs(ancestors, prev_sibling, current_snap, is_first_child)
    {
        apply_css_declaration(
            &mut style,
            prop,
            val,
            base_fs,
            cfg.column_px,
            cfg.theme,
            &cfg.palette,
        );
    }

    if let Some(inline_css) = attrs.get("style").map(AsRef::as_ref) {
        apply_inline_css(
            &mut style,
            inline_css,
            base_fs,
            cfg.column_px,
            cfg.theme,
            &cfg.palette,
        );
    }

    style
}

/// Apply CSS box properties (margins, paddings, borders, background, radius) to a GPUI `div`.
fn apply_box_style(mut d: Div, s: &CssBoxStyle, default_border: Hsla) -> Div {
    if let Some(v) = s.margin[0] {
        d = d.mt(px(v.max(0.0)));
    }
    if let Some(v) = s.margin[1] {
        d = d.mr(px(v.max(0.0)));
    }
    if let Some(v) = s.margin[2] {
        d = d.mb(px(v.max(0.0)));
    }
    if let Some(v) = s.margin[3] {
        d = d.ml(px(v.max(0.0)));
    }
    if let Some(v) = s.padding[0] {
        d = d.pt(px(v.max(0.0)));
    }
    if let Some(v) = s.padding[1] {
        d = d.pr(px(v.max(0.0)));
    }
    if let Some(v) = s.padding[2] {
        d = d.pb(px(v.max(0.0)));
    }
    if let Some(v) = s.padding[3] {
        d = d.pl(px(v.max(0.0)));
    }
    if s.border_widths[0] > 0.0 {
        d = d.border_t(px(s.border_widths[0]));
    }
    if s.border_widths[1] > 0.0 {
        d = d.border_r(px(s.border_widths[1]));
    }
    if s.border_widths[2] > 0.0 {
        d = d.border_b(px(s.border_widths[2]));
    }
    if s.border_widths[3] > 0.0 {
        d = d.border_l(px(s.border_widths[3]));
    }
    let border_col = s.border_colors.iter().flatten().copied().next();
    if s.border_widths.iter().any(|&w| w > 0.0) {
        d = d.border_color(border_col.unwrap_or(default_border));
    }
    if let Some(bg) = s.background_color {
        d = d.bg(bg);
    }
    if let Some(r) = s.border_radius {
        d = d.rounded(px(r));
    }
    d
}

/// Merge potentially overlapping `(Range<usize>, HighlightStyle)` spans into sorted,
/// non-overlapping spans suitable for `StyledText::with_highlights`.
pub fn merge_highlights(
    raw: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let valid: Vec<(Range<usize>, HighlightStyle)> =
        raw.into_iter().filter(|(r, _)| r.start < r.end).collect();
    if valid.is_empty() {
        return Vec::new();
    }
    let mut boundaries: Vec<usize> = Vec::with_capacity(valid.len() * 2);
    for (r, _) in &valid {
        boundaries.push(r.start);
        boundaries.push(r.end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();

    let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let mut combined = HighlightStyle::default();
        let mut any = false;
        for (r, st) in &valid {
            if r.start <= start && r.end >= end {
                any = true;
                if st.color.is_some() {
                    combined.color = st.color;
                }
                if st.background_color.is_some() {
                    combined.background_color = st.background_color;
                }
                if st.font_weight.is_some() {
                    combined.font_weight = st.font_weight;
                }
                if st.font_style.is_some() {
                    combined.font_style = st.font_style;
                }
                if st.underline.is_some() {
                    combined.underline = st.underline;
                }
                if st.strikethrough.is_some() {
                    combined.strikethrough = st.strikethrough;
                }
            }
        }
        if any {
            if let Some(prev) = out.last_mut()
                && prev.0.end == start
                && prev.1 == combined
            {
                prev.0.end = end;
            } else {
                out.push((start..end, combined));
            }
        }
    }
    out
}

fn transform_text(s: &str, tr: Option<TextTransform>) -> String {
    match tr {
        None => s.to_string(),
        Some(TextTransform::Uppercase) => s.to_uppercase(),
        Some(TextTransform::Lowercase) => s.to_lowercase(),
        Some(TextTransform::Capitalize) => {
            let mut out = String::with_capacity(s.len());
            let mut cap_next = true;
            for c in s.chars() {
                if c.is_whitespace() {
                    cap_next = true;
                    out.push(c);
                } else if cap_next {
                    for uc in c.to_uppercase() {
                        out.push(uc);
                    }
                    cap_next = false;
                } else {
                    out.push(c);
                }
            }
            out
        }
    }
}

fn collapse_html_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_ws = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_ws {
                out.push(' ');
                last_ws = true;
            }
        } else {
            out.push(c);
            last_ws = false;
        }
    }
    out
}

#[derive(Default)]
struct InlineFlow {
    text: String,
    spans: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
}

impl InlineFlow {
    fn push_text(
        &mut self,
        raw: &str,
        style: &CssBoxStyle,
        preserve_ws: bool,
        link: Option<&str>,
        hyphenate: bool,
        book_lang: &str,
    ) {
        let decoded = decode_html_entities(raw);
        let normalized = if preserve_ws {
            decoded
        } else {
            let collapsed = collapse_html_whitespace(&decoded);
            if self.text.is_empty() || self.text.ends_with(' ') || self.text.ends_with('\n') {
                collapsed.trim_start().to_string()
            } else {
                collapsed
            }
        };
        let mut transformed = transform_text(&normalized, style.text_transform);
        if style.small_caps {
            transformed = transformed.to_uppercase();
        }
        if hyphenate && !preserve_ws {
            transformed = insert_soft_hyphens(&transformed, book_lang);
        }
        if transformed.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(&transformed);
        let end = self.text.len();

        let mut hs = HighlightStyle::default();
        let mut has_hs = false;
        if let Some(c) = style.color {
            hs.color = Some(c);
            has_hs = true;
        }
        if let Some(bg) = style.background_color {
            hs.background_color = Some(bg);
            has_hs = true;
        }
        if let Some(w) = style.font_weight {
            hs.font_weight = Some(w);
            has_hs = true;
        }
        if let Some(fs) = style.font_style {
            hs.font_style = Some(fs);
            has_hs = true;
        }
        if style.underline {
            hs.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: style.color,
                wavy: false,
            });
            has_hs = true;
        }
        if style.line_through {
            hs.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.0),
                color: style.color,
            });
            has_hs = true;
        }
        if has_hs {
            self.spans.push((start..end, hs));
        }
        if let Some(href) = link {
            self.links.push((start..end, href.to_string()));
        }
    }
}

fn extract_lang_from_attrs<K, V, S>(attrs: &HashMap<K, V, S>) -> Option<String>
where
    K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
    V: AsRef<str>,
    S: std::hash::BuildHasher,
{
    let class = attrs.get("class")?.as_ref();
    for token in class.split_whitespace() {
        if let Some(lang) = token
            .strip_prefix("language-")
            .or_else(|| token.strip_prefix("lang-"))
            && !lang.is_empty()
        {
            return Some(lang.to_string());
        }
    }
    None
}

fn collect_code_text(nodes: &[DomNode], out: &mut String, lang: &mut Option<String>) -> bool {
    for node in nodes {
        match node {
            DomNode::Comment(_) => {}
            DomNode::Text(t) => out.push_str(&decode_html_entities(t)),
            DomNode::Element {
                tag_name,
                attributes,
                children,
            } => {
                let tag = tag_name.to_ascii_lowercase();
                if tag == "br" {
                    out.push('\n');
                    continue;
                }
                if !matches!(tag.as_str(), "code" | "span" | "kbd" | "samp" | "tt") {
                    return false;
                }
                if lang.is_none() {
                    *lang = extract_lang_from_attrs(attributes);
                }
                if !collect_code_text(children, out, lang) {
                    return false;
                }
            }
        }
    }
    true
}

fn extract_plain_code_block<K, V, S>(
    nodes: &[DomNode],
    pre_attrs: &HashMap<K, V, S>,
) -> Option<(String, String)>
where
    K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
    V: AsRef<str>,
    S: std::hash::BuildHasher,
{
    let mut code = String::new();
    let mut lang = extract_lang_from_attrs(pre_attrs);
    if !collect_code_text(nodes, &mut code, &mut lang) {
        return None;
    }
    Some((code, lang.unwrap_or_else(|| "text".to_string())))
}

fn syntax_node_color(
    kind: &str,
    dark: bool,
) -> Option<(Hsla, Option<FontWeight>, Option<FontStyle>)> {
    match kind {
        "comment" => Some((
            if dark {
                rgb(0x7f8c8d).into()
            } else {
                rgb(0x6a737d).into()
            },
            None,
            Some(FontStyle::Italic),
        )),
        "function_definition" => Some((
            if dark {
                rgb(0x79b8ff).into()
            } else {
                rgb(0x005cc5).into()
            },
            Some(FontWeight::SEMIBOLD),
            None,
        )),
        "type_definition" => Some((
            if dark {
                rgb(0xffab70).into()
            } else {
                rgb(0xb35900).into()
            },
            Some(FontWeight::SEMIBOLD),
            None,
        )),
        _ => None,
    }
}

fn find_ci_ranges(haystack: &str, needle: &str) -> Vec<Range<usize>> {
    let trimmed = needle.trim();
    if trimmed.is_empty() || haystack.is_empty() {
        return Vec::new();
    }
    let h_lower = haystack.to_lowercase();
    let n_lower = trimmed.to_lowercase();
    if h_lower.len() == haystack.len() {
        let mut out = Vec::new();
        let mut pos = 0;
        while let Some(idx) = h_lower[pos..].find(&n_lower) {
            let start = pos + idx;
            let end = start + n_lower.len();
            if haystack.is_char_boundary(start) && haystack.is_char_boundary(end) {
                out.push(start..end);
            }
            pos = end.max(pos + 1);
        }
        return out;
    }

    // Unicode-safe mapping when case folding changes UTF-8 byte lengths (e.g. 'İ', 'ß')
    let mut lower_buf = String::with_capacity(haystack.len());
    let mut byte_map: Vec<(usize, usize)> = Vec::new();
    for (orig_start, ch) in haystack.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lc in ch.to_lowercase() {
            let lc_len = lc.len_utf8();
            lower_buf.push(lc);
            for _ in 0..lc_len {
                byte_map.push((orig_start, orig_end));
            }
        }
    }
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(idx) = lower_buf[pos..].find(&n_lower) {
        let l_start = pos + idx;
        let l_end = l_start + n_lower.len();
        if l_start < byte_map.len() && l_end > 0 && l_end <= byte_map.len() {
            let orig_start = byte_map[l_start].0;
            let orig_end = byte_map[l_end - 1].1;
            if orig_start < orig_end
                && haystack.is_char_boundary(orig_start)
                && haystack.is_char_boundary(orig_end)
            {
                out.push(orig_start..orig_end);
            }
        }
        pos = l_end.max(pos + 1);
    }
    out
}

/// Decode a `data:image/...;base64,...` URI into a cached `Arc<gpui::Image>`.
pub fn decode_data_uri_image(src: &str, cache: &ImageCache) -> Option<Arc<Image>> {
    let key = crate::library::simple_hash(src);
    if let Ok(guard) = cache.lock()
        && let Some(cached) = guard.get(&key)
    {
        return Some(cached.clone());
    }
    let rest = src.strip_prefix("data:")?;
    let (header, data) = rest.split_once(',')?;
    if !header.to_ascii_lowercase().contains(";base64") {
        return None;
    }
    let mime = header.split(';').next().unwrap_or("").trim();
    let format = ImageFormat::from_mime_type(mime)?;
    let cleaned: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned)
        .ok()?;
    let image = Arc::new(Image::from_bytes(format, bytes));
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(key, image.clone());
    }
    Some(image)
}

/// Selectable, link-aware GPUI text block that participates in window-wide `TextSelection`.
struct EbookTextBlock {
    id: ElementId,
    block_index: usize,
    text: SharedString,
    styled_text: StyledText,
    document_order: u64,
    text_style: TextStyleRefinement,
    links: Arc<Vec<(Range<usize>, String)>>,
    on_link_click: LinkClickCallback,
    selection_anchor: SelectionAnchorSlot,
    last_link_pos: LinkPosSlot,
}

struct RetainedBlockState {
    handle: TextSelectionHandle,
    _refresh: Subscription,
    mouse_down_pos: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
}

impl Element for EbookTextBlock {
    type RequestLayoutState = (
        TextSelectionHandle,
        std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    );
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let (handle, mouse_down_pos) = window.with_element_state(
            global_id.expect("EbookTextBlock must have a stable element id"),
            |retained: Option<RetainedBlockState>, window| {
                let retained = retained.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.text.clone(), cx);
                    let refresh = handle.refresh_window_on_change(window, cx);
                    RetainedBlockState {
                        handle,
                        _refresh: refresh,
                        mouse_down_pos: std::rc::Rc::new(std::cell::Cell::new(None)),
                    }
                });
                (
                    (retained.handle.clone(), retained.mouse_down_pos.clone()),
                    retained,
                )
            },
        );
        let style = self.text_style.clone();
        let (layout_id, ()) = window.with_text_style(Some(style), |window| {
            self.styled_text
                .request_layout(global_id, inspector_id, window, cx)
        });
        (layout_id, (handle, mouse_down_pos))
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, _): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled_text
            .prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.document_order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (handle, mouse_down_pos): &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled_text.layout().clone();

        let cursor = if !self.links.is_empty()
            && hitbox.is_hovered(window)
            && let Ok(idx) = layout.index_for_position(window.mouse_position())
            && self.links.iter().any(|(r, _)| r.contains(&idx))
        {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        window.set_cursor_style(cursor, hitbox);

        let projection = handle.update_runs(
            &[
                TextSelectionRun::new(self.text.clone(), layout.clone(), bounds)
                    .with_document_order(self.document_order),
            ],
            cx,
        );
        let layout_bounds = layout.bounds();
        let sel_color = gpui_kit::base::Theme::global(cx).tokens.colors.selection;
        for range in projection.ranges().iter().flatten().cloned() {
            let (Some(start), Some(end)) = (
                layout.position_for_index(range.start),
                layout.position_for_index(range.end),
            ) else {
                continue;
            };
            let lh = layout.line_height();
            let sel_rect = if start.y == end.y {
                Bounds::from_corners(start, Point::new(end.x, end.y + lh))
            } else {
                Bounds::from_corners(
                    Point::new(layout_bounds.left(), start.y),
                    Point::new(layout_bounds.right(), end.y + lh),
                )
            };
            if !range.is_empty()
                && let Ok(mut slot) = self.selection_anchor.lock()
                && slot
                    .as_ref()
                    .is_none_or(|s| s.block_index == self.block_index)
            {
                *slot = Some(SelectionAnchor {
                    bounds: sel_rect,
                    block_index: self.block_index,
                    char_range: range.clone(),
                });
            }
            if start.y == end.y {
                window.paint_quad(PaintQuad {
                    bounds: Bounds::from_corners(start, Point::new(end.x, end.y + lh)),
                    background: sel_color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            } else {
                let b1 =
                    Bounds::from_corners(start, Point::new(layout_bounds.right(), start.y + lh));
                window.paint_quad(PaintQuad {
                    bounds: b1,
                    background: sel_color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
                if end.y > start.y + lh {
                    let b2 = Bounds::from_corners(
                        Point::new(layout_bounds.left(), start.y + lh),
                        Point::new(layout_bounds.right(), end.y),
                    );
                    window.paint_quad(PaintQuad {
                        bounds: b2,
                        background: sel_color.into(),
                        corner_radii: Corners::default(),
                        border_widths: Edges::default(),
                        border_color: transparent_black(),
                        border_style: BorderStyle::default(),
                    });
                }
                let b3 = Bounds::from_corners(
                    Point::new(layout_bounds.left(), end.y),
                    Point::new(end.x, end.y + lh),
                );
                window.paint_quad(PaintQuad {
                    bounds: b3,
                    background: sel_color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            }
        }

        self.styled_text.paint(
            global_id,
            inspector_id,
            bounds,
            &mut (),
            &mut (),
            window,
            cx,
        );

        if !self.links.is_empty() {
            let links = self.links.clone();
            let on_click = self.on_link_click.clone();
            let layout_for_click = layout;
            let hb = hitbox.clone();

            window.on_mouse_event({
                let mouse_down_pos = mouse_down_pos.clone();
                let hb = hb.clone();
                move |event: &MouseDownEvent, phase, window, _cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hb.is_hovered(window)
                    {
                        mouse_down_pos.set(Some(event.position));
                    }
                }
            });

            window.on_mouse_event({
                let mouse_down_pos = mouse_down_pos.clone();
                let last_link_pos = self.last_link_pos.clone();
                move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && let Some(down_pos) = mouse_down_pos.take()
                    {
                        let dx: f32 = (event.position.x - down_pos.x).into();
                        let dy: f32 = (event.position.y - down_pos.y).into();
                        if dx * dx + dy * dy <= 25.0
                            && hb.is_hovered(window)
                            && let Ok(idx) = layout_for_click.index_for_position(event.position)
                            && let Some((_, href)) = links.iter().find(|(r, _)| r.contains(&idx))
                        {
                            if let Ok(mut slot) = last_link_pos.lock() {
                                *slot = Some(event.position);
                            }
                            on_click(href, window, cx);
                        }
                    }
                }
            });
        }
    }
}

/// Pre-computed, frame-reusable display representation of a rendered ebook section.
/// Building this once per `(section, render settings)` avoids re-walking the DOM,
/// re-parsing inline CSS, and re-scanning annotations/search terms on every frame.
type PageCache = std::cell::RefCell<Option<((i32, i32), Vec<Vec<PreparedNode>>)>>;
type VirtualHeightsCache = std::cell::RefCell<Option<(i32, Vec<f32>)>>;

#[derive(Clone)]
pub struct PreparedDom {
    nodes: Vec<PreparedNode>,
    page_cache: PageCache,
    virtual_heights: VirtualHeightsCache,
}

#[derive(Clone)]
enum PreparedMath {
    Token(String, bool),
    Row(Vec<PreparedMath>),
    Frac {
        num: Box<PreparedMath>,
        den: Box<PreparedMath>,
    },
    Script {
        base: Box<PreparedMath>,
        sup: Option<Box<PreparedMath>>,
        sub: Option<Box<PreparedMath>>,
    },
    Sqrt(Box<PreparedMath>),
}

#[derive(Clone)]
enum PreparedNode {
    Text(PreparedTextBlock),
    Hr {
        height: f32,
        color: Hsla,
    },
    Image {
        id: ElementId,
        image: Arc<Image>,
        max_w: f32,
        width: Option<f32>,
        height: Option<f32>,
        align: Option<TextAlign>,
        href: String,
    },
    Svg {
        id: ElementId,
        image: Arc<Image>,
        max_w: f32,
        height: Option<f32>,
        align: Option<TextAlign>,
    },
    Math {
        expr: PreparedMath,
        font_size: f32,
        color: Hsla,
    },
    DropCap {
        initial: String,
        initial_color: Hsla,
        initial_font: SharedString,
        base_fs: f32,
        body: PreparedTextBlock,
    },
    Floated {
        float_dir: FloatDir,
        media: Box<PreparedNode>,
        beside: Vec<PreparedNode>,
    },
    Box {
        style: CssBoxStyle,
        children: Vec<PreparedNode>,
    },
    List {
        style: CssBoxStyle,
        items: Vec<PreparedListItem>,
    },
    Table {
        style: CssBoxStyle,
        rows: Vec<Vec<PreparedTableCell>>,
    },
}

#[derive(Clone)]
struct PreparedTextBlock {
    id: ElementId,
    block_index: usize,
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    document_order: u64,
    text_style: TextStyleRefinement,
    links: Arc<Vec<(Range<usize>, String)>>,
    keep_with_next: bool,
}

#[derive(Clone)]
struct PreparedListItem {
    style: CssBoxStyle,
    marker: String,
    marker_fs: f32,
    marker_color: Hsla,
    children: Vec<PreparedNode>,
}

#[derive(Clone)]
struct PreparedTableCell {
    style: CssBoxStyle,
    colspan: u32,
    children: Vec<PreparedNode>,
}

fn estimate_text_lines(b: &PreparedTextBlock, column_px: f32) -> usize {
    let fs: f32 = b
        .text_style
        .font_size
        .and_then(|v| match v {
            AbsoluteLength::Pixels(p) => Some(p.into()),
            _ => None,
        })
        .unwrap_or(16.0);
    let avg_char_w = (fs * 0.52).max(5.0);
    let chars_per_line = (column_px / avg_char_w).max(16.0);
    let mut lines = 0usize;
    for seg in b.text.split('\n') {
        let len = seg.chars().count().max(1) as f32;
        lines += (len / chars_per_line).ceil() as usize;
    }
    lines.max(1)
}

fn estimate_node_height(node: &PreparedNode, column_px: f32) -> f32 {
    match node {
        PreparedNode::Text(b) => {
            let lh: f32 = b
                .text_style
                .line_height
                .and_then(|v| match v {
                    DefiniteLength::Absolute(AbsoluteLength::Pixels(p)) => Some(p.into()),
                    _ => None,
                })
                .unwrap_or(24.0);
            estimate_text_lines(b, column_px) as f32 * lh + 6.0
        }
        PreparedNode::Hr { height, .. } => *height + 24.0,
        PreparedNode::Image { height, max_w, .. } | PreparedNode::Svg { height, max_w, .. } => {
            height.unwrap_or_else(|| (*max_w * 0.65).min(340.0)) + 16.0
        }
        PreparedNode::Math { font_size, .. } => *font_size * 2.4 + 12.0,
        PreparedNode::DropCap { body, base_fs, .. } => estimate_node_height(
            &PreparedNode::Text(body.clone()),
            column_px - *base_fs * 2.2,
        )
        .max(*base_fs * 3.0),
        PreparedNode::Floated { media, beside, .. } => {
            let mh = estimate_node_height(media, column_px * 0.45);
            let bh: f32 = beside
                .iter()
                .map(|n| estimate_node_height(n, column_px * 0.55))
                .sum();
            mh.max(bh) + 12.0
        }
        PreparedNode::Box { style, children } => {
            let mut h: f32 = children
                .iter()
                .map(|c| estimate_node_height(c, column_px))
                .sum();
            h += style.margin[0].unwrap_or(0.0)
                + style.margin[2].unwrap_or(0.0)
                + style.padding[0].unwrap_or(0.0)
                + style.padding[2].unwrap_or(0.0);
            h.max(12.0)
        }
        PreparedNode::List { items, .. } => {
            items
                .iter()
                .map(|it| {
                    it.children
                        .iter()
                        .map(|c| estimate_node_height(c, column_px - 24.0))
                        .sum::<f32>()
                        .max(22.0)
                })
                .sum::<f32>()
                + 12.0
        }
        PreparedNode::Table { rows, .. } => (rows.len() as f32 * 34.0) + 16.0,
    }
}

fn node_keep_with_next(node: &PreparedNode) -> bool {
    match node {
        PreparedNode::Text(b) => b.keep_with_next,
        PreparedNode::Box {
            style, children, ..
        } => style.keep_with_next || (children.len() == 1 && node_keep_with_next(&children[0])),
        _ => false,
    }
}

fn split_text_block(
    b: &PreparedTextBlock,
    keep_lines: usize,
    column_px: f32,
) -> Option<(PreparedTextBlock, PreparedTextBlock)> {
    let total_lines = estimate_text_lines(b, column_px);
    if total_lines < 4 || keep_lines < 2 || total_lines.saturating_sub(keep_lines) < 2 {
        return None;
    }
    let ratio = (keep_lines as f32 / total_lines as f32).clamp(0.15, 0.85);
    let total_chars = b.text.chars().count();
    let target_chars =
        ((total_chars as f32 * ratio) as usize).clamp(1, total_chars.saturating_sub(1));
    let raw = b.text.as_ref();
    let approx_byte = raw
        .char_indices()
        .nth(target_chars)
        .map(|(i, _)| i)
        .unwrap_or(raw.len());
    let split_at = raw[..approx_byte].rfind(char::is_whitespace).or_else(|| {
        raw[approx_byte..]
            .find(char::is_whitespace)
            .map(|o| approx_byte + o)
    })?;
    if split_at == 0 || split_at >= raw.len() {
        return None;
    }
    let head_str = raw[..split_at].trim_end().to_string();
    let tail_raw = &raw[split_at..];
    let tail_trim = tail_raw.trim_start();
    let tail_offset = split_at + (tail_raw.len() - tail_trim.len());
    if head_str.is_empty() || tail_trim.is_empty() {
        return None;
    }

    let mut head_hl = Vec::new();
    let mut tail_hl = Vec::new();
    for (r, hs) in &b.highlights {
        if r.start < head_str.len() {
            head_hl.push((r.start..r.end.min(head_str.len()), *hs));
        }
        if r.end > tail_offset {
            tail_hl.push((
                r.start.saturating_sub(tail_offset)..(r.end - tail_offset),
                *hs,
            ));
        }
    }
    let mut head_links = Vec::new();
    let mut tail_links = Vec::new();
    for (r, href) in b.links.iter() {
        if r.start < head_str.len() {
            head_links.push((r.start..r.end.min(head_str.len()), href.clone()));
        }
        if r.end > tail_offset {
            tail_links.push((
                r.start.saturating_sub(tail_offset)..(r.end - tail_offset),
                href.clone(),
            ));
        }
    }

    let head = PreparedTextBlock {
        id: ElementId::Name(format!("{}-p1", b.id).into()),
        block_index: b.block_index,
        text: head_str.into(),
        highlights: head_hl,
        document_order: b.document_order,
        text_style: b.text_style.clone(),
        links: Arc::new(head_links),
        keep_with_next: false,
    };
    let tail = PreparedTextBlock {
        id: ElementId::Name(format!("{}-p2", b.id).into()),
        block_index: b.block_index,
        text: tail_trim.to_string().into(),
        highlights: tail_hl,
        document_order: b.document_order + 1,
        text_style: b.text_style.clone(),
        links: Arc::new(tail_links),
        keep_with_next: b.keep_with_next,
    };
    Some((head, tail))
}

fn flatten_for_pagination(nodes: &[PreparedNode], out: &mut Vec<PreparedNode>) {
    for n in nodes {
        match n {
            PreparedNode::Box {
                style, children, ..
            } if style.background_color.is_none()
                && !style.border_widths.iter().any(|&w| w > 0.0)
                && style.padding.iter().all(Option::is_none) =>
            {
                flatten_for_pagination(children, out);
            }
            _ => out.push(n.clone()),
        }
    }
}

impl PreparedDom {
    /// Walk `dom` once under `cfg` and produce a reusable `PreparedDom`.
    pub fn build(dom: &EbookDomTree, cfg: &RenderConfig<'_>) -> Self {
        let root_style = CssBoxStyle {
            color: Some(cfg.palette.fg),
            font_size_px: Some(cfg.base_font_size),
            font_family: None,
            line_height_px: Some(cfg.base_font_size * cfg.line_height),
            rtl: Some(cfg.rtl_mode),
            ..Default::default()
        };
        let raw_css = extract_style_blocks(&dom.root_nodes);
        let css_rules = CssRuleSet::parse(&raw_css);
        let mut walker = DomWalker {
            cfg,
            css_rules,
            resolved_base_font: resolve_font_family(cfg.font_family).into(),
            block_seq: 0,
            text_block_seq: 0,
            ancestors: Vec::new(),
        };
        let nodes = walker.render_nodes_into_container(&dom.root_nodes, &root_style, false, None);
        Self {
            nodes,
            page_cache: std::cell::RefCell::new(None),
            virtual_heights: std::cell::RefCell::new(None),
        }
    }

    /// Materialize this `PreparedDom` into a GPUI `AnyElement` tree for the current frame.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn render(
        &self,
        palette: &ThemePalette,
        on_link_click: &LinkClickCallback,
        selection_anchor: &SelectionAnchorSlot,
        last_link_pos: &LinkPosSlot,
    ) -> AnyElement {
        let children: Vec<AnyElement> = self
            .nodes
            .iter()
            .map(|n| n.to_element(palette, on_link_click, selection_anchor, last_link_pos))
            .collect();
        v_flex().w_full().children(children).into_any_element()
    }

    /// Split top-level blocks into exact viewport-height pages with widow/orphan
    /// and heading keep-with-next protection.
    fn paginate(&self, column_px: f32, page_height_px: f32) -> Vec<Vec<PreparedNode>> {
        let max_h = page_height_px.max(160.0);
        let mut flat = Vec::new();
        flatten_for_pagination(&self.nodes, &mut flat);
        if flat.is_empty() {
            return vec![Vec::new()];
        }

        let mut pages: Vec<Vec<PreparedNode>> = Vec::new();
        let mut cur_page: Vec<PreparedNode> = Vec::new();
        let mut cur_h = 0.0f32;

        let mut i = 0usize;
        while i < flat.len() {
            let node = flat[i].clone();
            let nh = estimate_node_height(&node, column_px);

            if !cur_page.is_empty()
                && node_keep_with_next(&node)
                && i + 1 < flat.len()
                && cur_h + nh + 48.0 > max_h
            {
                pages.push(std::mem::take(&mut cur_page));
                cur_h = 0.0;
            }

            if cur_h + nh <= max_h || cur_page.is_empty() {
                if nh > max_h
                    && let PreparedNode::Text(ref tb) = node
                {
                    let lh: f32 = tb
                        .text_style
                        .line_height
                        .and_then(|v| match v {
                            DefiniteLength::Absolute(AbsoluteLength::Pixels(p)) => Some(p.into()),
                            _ => None,
                        })
                        .unwrap_or(24.0);
                    let fit_lines = ((max_h / lh).floor() as usize).max(2);
                    if let Some((head, tail)) = split_text_block(tb, fit_lines, column_px) {
                        cur_page.push(PreparedNode::Text(head));
                        pages.push(std::mem::take(&mut cur_page));
                        cur_h = 0.0;
                        flat[i] = PreparedNode::Text(tail);
                        continue;
                    }
                }
                cur_page.push(node);
                cur_h += nh;
                i += 1;
            } else {
                // Try splitting a multi-line paragraph across the page boundary (>=2 lines each side)
                let rem_h = max_h - cur_h;
                if let PreparedNode::Text(ref tb) = node {
                    let lh: f32 = tb
                        .text_style
                        .line_height
                        .and_then(|v| match v {
                            DefiniteLength::Absolute(AbsoluteLength::Pixels(p)) => Some(p.into()),
                            _ => None,
                        })
                        .unwrap_or(24.0);
                    let fit_lines = (rem_h / lh).floor() as usize;
                    if let Some((head, tail)) = split_text_block(tb, fit_lines, column_px) {
                        cur_page.push(PreparedNode::Text(head));
                        pages.push(std::mem::take(&mut cur_page));
                        cur_h = 0.0;
                        flat[i] = PreparedNode::Text(tail);
                        continue;
                    }
                }
                pages.push(std::mem::take(&mut cur_page));
                cur_h = 0.0;
            }
        }
        if !cur_page.is_empty() || pages.is_empty() {
            pages.push(cur_page);
        }
        pages
    }

    /// Render a single page from `paginate`, returning `(element, total_pages)`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_page(
        &self,
        page_idx: usize,
        column_px: f32,
        page_height_px: f32,
        palette: &ThemePalette,
        on_link_click: &LinkClickCallback,
        selection_anchor: &SelectionAnchorSlot,
        last_link_pos: &LinkPosSlot,
    ) -> (AnyElement, usize) {
        let key = (column_px.round() as i32, page_height_px.round() as i32);
        {
            let cache = self.page_cache.borrow();
            if let Some((cached_key, pages)) = cache.as_ref()
                && *cached_key == key
            {
                let total = pages.len().max(1);
                let idx = page_idx.min(total - 1);
                let children: Vec<AnyElement> = pages[idx]
                    .iter()
                    .map(|n| n.to_element(palette, on_link_click, selection_anchor, last_link_pos))
                    .collect();
                return (
                    v_flex().w_full().children(children).into_any_element(),
                    total,
                );
            }
        }
        let pages = self.paginate(column_px, page_height_px);
        let total = pages.len().max(1);
        let idx = page_idx.min(total - 1);
        let children: Vec<AnyElement> = pages[idx]
            .iter()
            .map(|n| n.to_element(palette, on_link_click, selection_anchor, last_link_pos))
            .collect();
        *self.page_cache.borrow_mut() = Some((key, pages));
        (
            v_flex().w_full().children(children).into_any_element(),
            total,
        )
    }

    /// Render scrolled content with viewport virtualization for large chapters (`> 80` blocks).
    #[allow(clippy::too_many_arguments)]
    pub fn render_virtualized(
        &self,
        scroll_y: f32,
        viewport_h: f32,
        column_px: f32,
        palette: &ThemePalette,
        on_link_click: &LinkClickCallback,
        selection_anchor: &SelectionAnchorSlot,
        last_link_pos: &LinkPosSlot,
    ) -> AnyElement {
        if self.nodes.len() <= 80 {
            return self.render(palette, on_link_click, selection_anchor, last_link_pos);
        }
        let overscan = (viewport_h * 0.75).max(320.0);
        let vis_top = (scroll_y - overscan).max(0.0);
        let vis_bot = scroll_y + viewport_h.max(400.0) + overscan;

        let col_key = column_px.round() as i32;
        let heights: Vec<f32> = {
            let mut cache = self.virtual_heights.borrow_mut();
            if let Some((k, cached)) = cache.as_ref()
                && *k == col_key
                && cached.len() == self.nodes.len()
            {
                cached.clone()
            } else {
                let computed: Vec<f32> = self
                    .nodes
                    .iter()
                    .map(|n| estimate_node_height(n, column_px))
                    .collect();
                *cache = Some((col_key, computed.clone()));
                computed
            }
        };

        let mut y = 0.0f32;
        let mut top_spacer = 0.0f32;
        let mut bottom_spacer = 0.0f32;
        let mut visible: Vec<AnyElement> = Vec::new();
        let mut started = false;

        for (node, &h) in self.nodes.iter().zip(heights.iter()) {
            let node_bot = y + h;
            if node_bot < vis_top {
                top_spacer += h;
            } else if y > vis_bot {
                bottom_spacer += h;
            } else {
                started = true;
                visible.push(node.to_element(
                    palette,
                    on_link_click,
                    selection_anchor,
                    last_link_pos,
                ));
            }
            y = node_bot;
        }
        if !started && !self.nodes.is_empty() {
            top_spacer = 0.0;
            bottom_spacer = 0.0;
            visible.push(self.nodes[0].to_element(
                palette,
                on_link_click,
                selection_anchor,
                last_link_pos,
            ));
        }
        let mut col = v_flex().w_full();
        if top_spacer > 0.5 {
            col = col.child(div().w_full().h(px(top_spacer)));
        }
        col = col.children(visible);
        if bottom_spacer > 0.5 {
            col = col.child(div().w_full().h(px(bottom_spacer)));
        }
        col.into_any_element()
    }
}

fn render_math_expr(expr: &PreparedMath, fs: f32, color: Hsla) -> AnyElement {
    match expr {
        PreparedMath::Token(t, italic) => {
            let mut d = div().text_size(px(fs)).text_color(color);
            if *italic {
                d = d.italic();
            }
            d.child(t.clone()).into_any_element()
        }
        PreparedMath::Row(items) => h_flex()
            .items_center()
            .gap_0p5()
            .children(items.iter().map(|c| render_math_expr(c, fs, color)))
            .into_any_element(),
        PreparedMath::Frac { num, den } => v_flex()
            .items_center()
            .px_1()
            .child(render_math_expr(num, (fs * 0.85).max(10.0), color))
            .child(div().w_full().h(px(1.0)).bg(color))
            .child(render_math_expr(den, (fs * 0.85).max(10.0), color))
            .into_any_element(),
        PreparedMath::Script { base, sup, sub } => {
            let mut row = h_flex()
                .items_center()
                .child(render_math_expr(base, fs, color));
            let script_fs = (fs * 0.72).max(9.0);
            let mut scripts = v_flex().justify_between();
            if let Some(s) = sup {
                scripts = scripts.child(render_math_expr(s, script_fs, color));
            }
            if let Some(s) = sub {
                scripts = scripts.child(render_math_expr(s, script_fs, color));
            }
            row = row.child(scripts);
            row.into_any_element()
        }
        PreparedMath::Sqrt(inner) => h_flex()
            .items_center()
            .child(
                div()
                    .text_size(px(fs * 1.1))
                    .text_color(color)
                    .child("\u{221A}"),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(color)
                    .pt_0p5()
                    .px_0p5()
                    .child(render_math_expr(inner, fs, color)),
            )
            .into_any_element(),
    }
}

impl PreparedNode {
    fn to_element(
        &self,
        palette: &ThemePalette,
        on_link_click: &LinkClickCallback,
        selection_anchor: &SelectionAnchorSlot,
        last_link_pos: &LinkPosSlot,
    ) -> AnyElement {
        match self {
            PreparedNode::Text(b) => {
                let styled_text = if b.highlights.is_empty() {
                    StyledText::new(b.text.clone())
                } else {
                    StyledText::new(b.text.clone()).with_highlights(b.highlights.clone())
                };
                EbookTextBlock {
                    id: b.id.clone(),
                    block_index: b.block_index,
                    text: b.text.clone(),
                    styled_text,
                    document_order: b.document_order,
                    text_style: b.text_style.clone(),
                    links: b.links.clone(),
                    on_link_click: on_link_click.clone(),
                    selection_anchor: selection_anchor.clone(),
                    last_link_pos: last_link_pos.clone(),
                }
                .into_any_element()
            }
            PreparedNode::Hr { height, color } => div()
                .w_full()
                .h(px(*height))
                .my_3()
                .bg(*color)
                .into_any_element(),
            PreparedNode::Image {
                id,
                image,
                max_w,
                width,
                height,
                align,
                href,
            } => {
                let mut im = img(ImageSource::Image(image.clone()))
                    .max_w(px(*max_w))
                    .object_fit(ObjectFit::ScaleDown);
                if let Some(w) = width {
                    im = im.w(px(*w));
                }
                if let Some(h) = height {
                    im = im.h(px(*h));
                }
                let on_click = on_link_click.clone();
                let href = href.clone();
                let mut wrapper = h_flex().w_full().my_2();
                wrapper = match align {
                    Some(TextAlign::Center) => wrapper.justify_center(),
                    Some(TextAlign::Right) => wrapper.justify_end(),
                    Some(TextAlign::Left) => wrapper.justify_start(),
                    _ => wrapper.justify_center(),
                };
                let clickable = div()
                    .id(id.clone())
                    .cursor_pointer()
                    .on_click(move |_, window, cx| on_click(&href, window, cx))
                    .child(im);
                wrapper.child(clickable).into_any_element()
            }
            PreparedNode::Svg {
                id,
                image,
                max_w,
                height,
                align,
            } => {
                let mut im = img(ImageSource::Image(image.clone()))
                    .max_w(px(*max_w))
                    .object_fit(ObjectFit::ScaleDown);
                if let Some(h) = height {
                    im = im.h(px(*h));
                }
                let mut wrapper = h_flex().id(id.clone()).w_full().my_2();
                wrapper = match align {
                    Some(TextAlign::Right) => wrapper.justify_end(),
                    Some(TextAlign::Left) => wrapper.justify_start(),
                    _ => wrapper.justify_center(),
                };
                wrapper.child(im).into_any_element()
            }
            PreparedNode::Math {
                expr,
                font_size,
                color,
            } => h_flex()
                .my_1()
                .items_center()
                .child(render_math_expr(expr, *font_size, *color))
                .into_any_element(),
            PreparedNode::DropCap {
                initial,
                initial_color,
                initial_font,
                base_fs,
                body,
            } => {
                let cap_fs = *base_fs * 2.85;
                let cap_el = div()
                    .flex_shrink_0()
                    .pr_2()
                    .text_size(px(cap_fs))
                    .line_height(px(cap_fs * 0.92))
                    .font_weight(FontWeight::BOLD)
                    .font_family(initial_font.clone())
                    .text_color(*initial_color)
                    .child(initial.clone());
                let body_el = PreparedNode::Text(body.clone()).to_element(
                    palette,
                    on_link_click,
                    selection_anchor,
                    last_link_pos,
                );
                h_flex()
                    .w_full()
                    .items_start()
                    .child(cap_el)
                    .child(div().flex_1().min_w(px(0.0)).child(body_el))
                    .into_any_element()
            }
            PreparedNode::Floated {
                float_dir,
                media,
                beside,
            } => {
                let media_el = div()
                    .w(relative(0.42))
                    .flex_shrink_0()
                    .child(media.to_element(
                        palette,
                        on_link_click,
                        selection_anchor,
                        last_link_pos,
                    ));
                let beside_el = v_flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .children(beside.iter().map(|c| {
                        c.to_element(palette, on_link_click, selection_anchor, last_link_pos)
                    }));
                let row = h_flex().w_full().items_start().gap_3();
                match float_dir {
                    FloatDir::Left => row.child(media_el).child(beside_el).into_any_element(),
                    FloatDir::Right => row.child(beside_el).child(media_el).into_any_element(),
                }
            }
            PreparedNode::Box { style, children } => {
                let mut block_box = v_flex().w_full();
                block_box = apply_box_style(block_box, style, palette.border);
                block_box
                    .children(children.iter().map(|c| {
                        c.to_element(palette, on_link_click, selection_anchor, last_link_pos)
                    }))
                    .into_any_element()
            }
            PreparedNode::List { style, items } => {
                let mut list_box = v_flex().w_full().pl(px(18.0)).my_1().gap_1();
                list_box = apply_box_style(list_box, style, palette.border);
                for item in items {
                    let mut row = h_flex().w_full().items_start().gap_2();
                    row = apply_box_style(row, &item.style, palette.border);
                    row = row
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(item.marker_fs))
                                .text_color(item.marker_color)
                                .child(item.marker.clone()),
                        )
                        .child(v_flex().flex_1().min_w(px(0.0)).children(
                            item.children.iter().map(|c| {
                                c.to_element(
                                    palette,
                                    on_link_click,
                                    selection_anchor,
                                    last_link_pos,
                                )
                            }),
                        ));
                    list_box = list_box.child(row);
                }
                list_box.into_any_element()
            }
            PreparedNode::Table { style, rows } => {
                let mut tbl = v_flex()
                    .w_full()
                    .my_2()
                    .border_1()
                    .border_color(palette.border);
                tbl = apply_box_style(tbl, style, palette.border);
                for row_cells in rows {
                    let has_colspan = row_cells.iter().any(|c| c.colspan > 1);
                    let total_cols: u32 = row_cells.iter().map(|c| c.colspan).sum::<u32>().max(1);
                    let mut row_el = h_flex().w_full().items_stretch();
                    for cell in row_cells {
                        let mut cell_box = if let Some(w) = cell.style.width_px {
                            v_flex().w(px(w)).flex_shrink_0()
                        } else if has_colspan {
                            v_flex().w(relative(cell.colspan as f32 / total_cols as f32))
                        } else {
                            v_flex().flex_1()
                        };
                        cell_box = cell_box
                            .min_w(px(0.0))
                            .p_1p5()
                            .border_r_1()
                            .border_b_1()
                            .border_color(palette.border);
                        cell_box = apply_box_style(cell_box, &cell.style, palette.border);
                        cell_box = cell_box.children(cell.children.iter().map(|c| {
                            c.to_element(palette, on_link_click, selection_anchor, last_link_pos)
                        }));
                        row_el = row_el.child(cell_box);
                    }
                    tbl = tbl.child(row_el);
                }
                tbl.into_any_element()
            }
        }
    }
}

struct DomWalker<'a> {
    cfg: &'a RenderConfig<'a>,
    css_rules: CssRuleSet,
    resolved_base_font: SharedString,
    block_seq: u64,
    text_block_seq: usize,
    ancestors: Vec<ElemSnap>,
}

fn collect_plain_dom_text(nodes: &[DomNode], out: &mut String) {
    for n in nodes {
        match n {
            DomNode::Text(t) => out.push_str(&decode_html_entities(t)),
            DomNode::Element { children, .. } => collect_plain_dom_text(children, out),
            DomNode::Comment(_) => {}
        }
    }
}

fn parse_mathml_node(node: &DomNode) -> Option<PreparedMath> {
    match node {
        DomNode::Text(t) => {
            let s = decode_html_entities(t).trim().to_string();
            if s.is_empty() {
                None
            } else {
                Some(PreparedMath::Token(s, false))
            }
        }
        DomNode::Comment(_) => None,
        DomNode::Element {
            tag_name, children, ..
        } => {
            let tag = tag_name.to_ascii_lowercase();
            let parsed_children: Vec<PreparedMath> =
                children.iter().filter_map(parse_mathml_node).collect();
            match tag.as_str() {
                "mi" => {
                    let mut txt = String::new();
                    collect_plain_dom_text(children, &mut txt);
                    let trimmed = txt.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(PreparedMath::Token(trimmed, true))
                    }
                }
                "mn" | "mo" | "mtext" => {
                    let mut txt = String::new();
                    collect_plain_dom_text(children, &mut txt);
                    let trimmed = txt.trim().to_string();
                    if trimmed.is_empty() {
                        None
                    } else {
                        Some(PreparedMath::Token(trimmed, false))
                    }
                }
                "mfrac" if parsed_children.len() >= 2 => Some(PreparedMath::Frac {
                    num: Box::new(parsed_children[0].clone()),
                    den: Box::new(parsed_children[1].clone()),
                }),
                "msup" if parsed_children.len() >= 2 => Some(PreparedMath::Script {
                    base: Box::new(parsed_children[0].clone()),
                    sup: Some(Box::new(parsed_children[1].clone())),
                    sub: None,
                }),
                "msub" if parsed_children.len() >= 2 => Some(PreparedMath::Script {
                    base: Box::new(parsed_children[0].clone()),
                    sup: None,
                    sub: Some(Box::new(parsed_children[1].clone())),
                }),
                "msubsup" if parsed_children.len() >= 3 => Some(PreparedMath::Script {
                    base: Box::new(parsed_children[0].clone()),
                    sub: Some(Box::new(parsed_children[1].clone())),
                    sup: Some(Box::new(parsed_children[2].clone())),
                }),
                "msqrt" => {
                    let inner = if parsed_children.len() == 1 {
                        parsed_children[0].clone()
                    } else {
                        PreparedMath::Row(parsed_children)
                    };
                    Some(PreparedMath::Sqrt(Box::new(inner)))
                }
                _ => {
                    if parsed_children.is_empty() {
                        None
                    } else if parsed_children.len() == 1 {
                        Some(parsed_children.into_iter().next().unwrap())
                    } else {
                        Some(PreparedMath::Row(parsed_children))
                    }
                }
            }
        }
    }
}

impl<'a> DomWalker<'a> {
    fn next_id(&mut self, suffix: &str) -> ElementId {
        self.block_seq += 1;
        ElementId::Name(format!("{}-{}-{}", self.cfg.id_prefix, suffix, self.block_seq).into())
    }

    fn flush_flow(
        &mut self,
        flow: &mut InlineFlow,
        style: &CssBoxStyle,
        out: &mut Vec<PreparedNode>,
        preserve_ws: bool,
    ) {
        let text = if preserve_ws {
            flow.text.clone()
        } else {
            flow.text.trim_end().to_string()
        };
        if text.is_empty() {
            flow.text.clear();
            flow.spans.clear();
            flow.links.clear();
            return;
        }

        let block_index = self.text_block_seq;
        self.text_block_seq += 1;

        // Apply persistent annotations (exact range first, then quote fallback) & active search / TTS highlights
        for ann in self.cfg.annotations {
            if !ann.is_highlight() {
                continue;
            }
            let bg = highlight_swatch_color(&ann.color);
            let make_style = || match ann.effective_style() {
                "underline" => HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(bg),
                        wavy: false,
                    }),
                    ..Default::default()
                },
                "squiggly" => HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(bg),
                        wavy: true,
                    }),
                    ..Default::default()
                },
                _ => HighlightStyle {
                    background_color: Some(bg),
                    color: Some(rgb(0x111111).into()),
                    ..Default::default()
                },
            };

            if ann.block_index == Some(block_index)
                && let Some((s, e)) = ann.char_range
                && s < e
                && e <= text.len()
                && text.is_char_boundary(s)
                && text.is_char_boundary(e)
            {
                flow.spans.push((s..e, make_style()));
            } else if !ann.quote.trim().is_empty() {
                for r in find_ci_ranges(&text, &ann.quote) {
                    flow.spans.push((r, make_style()));
                }
            }
        }
        if let Some(q) = self.cfg.active_search {
            for r in find_ci_ranges(&text, q) {
                flow.spans.push((
                    r,
                    HighlightStyle {
                        background_color: Some(rgb(0xff9800).into()),
                        color: Some(rgb(0x000000).into()),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                ));
            }
        }
        if let Some(tts) = self.cfg.tts_highlight {
            for r in find_ci_ranges(&text, tts) {
                flow.spans.push((
                    r,
                    HighlightStyle {
                        background_color: Some(rgba(0x3b82f633).into()),
                        underline: Some(UnderlineStyle {
                            thickness: px(1.5),
                            color: Some(rgb(0x3b82f6).into()),
                            wavy: false,
                        }),
                        ..Default::default()
                    },
                ));
            }
        }

        let mut shifted_spans = std::mem::take(&mut flow.spans);
        let mut shifted_links = std::mem::take(&mut flow.links);

        // Handle drop-cap extraction when requested by CSS/class
        if style.drop_cap
            && !preserve_ws
            && let Some(first_ch) = text.chars().next()
            && first_ch.is_alphabetic()
            && text.chars().count() > 8
        {
            let split = first_ch.len_utf8();
            let rest_str = text[split..].trim_start().to_string();
            let shift = text.len() - rest_str.len();
            shifted_spans.retain_mut(|(r, _)| {
                if r.end <= shift {
                    return false;
                }
                r.start = r.start.saturating_sub(shift);
                r.end -= shift;
                true
            });
            shifted_links.retain_mut(|(r, _)| {
                if r.end <= shift {
                    return false;
                }
                r.start = r.start.saturating_sub(shift);
                r.end -= shift;
                true
            });
            let merged = merge_highlights(shifted_spans);
            let fs = style.font_size_px.unwrap_or(self.cfg.base_font_size);
            let lh = fs * self.cfg.line_height;
            let resolved_family: SharedString = match style.font_family.as_deref() {
                Some(f) => resolve_font_family(f).into(),
                None => self.resolved_base_font.clone(),
            };
            let ts = TextStyleRefinement {
                font_size: Some(px(fs).into()),
                line_height: Some(px(lh).into()),
                font_family: Some(resolved_family.clone()),
                color: Some(style.color.unwrap_or(self.cfg.palette.fg)),
                font_weight: style.font_weight,
                font_style: style.font_style,
                text_align: Some(TextAlign::Left),
                ..Default::default()
            };
            let order = self.cfg.order_base + self.block_seq + 1;
            let id = self.next_id("dcap");
            out.push(PreparedNode::DropCap {
                initial: first_ch.to_string(),
                initial_color: style.color.unwrap_or(self.cfg.palette.fg),
                initial_font: resolved_family,
                base_fs: fs,
                body: PreparedTextBlock {
                    id,
                    block_index,
                    text: rest_str.into(),
                    highlights: merged,
                    document_order: order,
                    text_style: ts,
                    links: Arc::new(shifted_links),
                    keep_with_next: style.keep_with_next,
                },
            });
            flow.text.clear();
            return;
        }

        // Apply text-indent visually as leading em-spaces if specified
        let (final_text, offset_shift) = if let Some(ind) = style.text_indent_px
            && ind >= 4.0
        {
            let spaces = ((ind / self.cfg.base_font_size.max(8.0)).round() as usize).clamp(1, 8);
            let prefix = "\u{2003}".repeat(spaces);
            let shift = prefix.len();
            (format!("{prefix}{text}"), shift)
        } else {
            (text, 0)
        };

        if offset_shift > 0 {
            for (r, _) in &mut shifted_spans {
                r.start += offset_shift;
                r.end += offset_shift;
            }
            for (r, _) in &mut shifted_links {
                r.start += offset_shift;
                r.end += offset_shift;
            }
        }
        let merged = merge_highlights(shifted_spans);

        let fs = style.font_size_px.unwrap_or(self.cfg.base_font_size);
        let lh = fs * self.cfg.line_height;
        let align = match self.cfg.text_align.to_ascii_lowercase().as_str() {
            "left" | "justify" => TextAlign::Left,
            "center" => TextAlign::Center,
            "right" => TextAlign::Right,
            _ => {
                if let Some(a) = style.text_align {
                    a
                } else if style.rtl.unwrap_or(self.cfg.rtl_mode) {
                    TextAlign::Right
                } else {
                    TextAlign::Left
                }
            }
        };
        let resolved_family: SharedString = match style.font_family.as_deref() {
            Some(f) => resolve_font_family(f).into(),
            None => self.resolved_base_font.clone(),
        };
        let mut ts = TextStyleRefinement {
            font_size: Some(px(fs).into()),
            line_height: Some(px(lh).into()),
            font_family: Some(resolved_family),
            color: Some(style.color.unwrap_or(self.cfg.palette.fg)),
            font_weight: style.font_weight,
            font_style: style.font_style,
            text_align: Some(align),
            ..Default::default()
        };
        if style.underline {
            ts.underline = Some(UnderlineStyle {
                thickness: px(1.0),
                color: style.color,
                wavy: false,
            });
        }
        if style.line_through {
            ts.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.0),
                color: style.color,
            });
        }

        let shared: SharedString = final_text.into();
        let order = self.cfg.order_base + self.block_seq + 1;
        let id = self.next_id("txt");
        out.push(PreparedNode::Text(PreparedTextBlock {
            id,
            block_index,
            text: shared,
            highlights: merged,
            document_order: order,
            text_style: ts,
            links: Arc::new(shifted_links),
            keep_with_next: style.keep_with_next,
        }));

        flow.text.clear();
    }

    fn render_svg_node(&mut self, node: &DomNode, style: &CssBoxStyle) -> Option<PreparedNode> {
        let xml = serialize_dom_node_xml(node);
        let key = crate::library::simple_hash(&format!("svg:{}", xml));
        if let Ok(guard) = self.cfg.image_cache.lock()
            && let Some(existing) = guard.get(&key)
        {
            let max_w = style
                .max_width_px
                .or(style.width_px)
                .unwrap_or(self.cfg.column_px)
                .min(self.cfg.column_px)
                .max(32.0);
            return Some(PreparedNode::Svg {
                id: self.next_id("svg"),
                image: existing.clone(),
                max_w,
                height: style.height_px,
                align: style.text_align,
            });
        }
        let image = Arc::new(Image::from_bytes(ImageFormat::Svg, xml.into_bytes()));
        if let Ok(mut guard) = self.cfg.image_cache.lock() {
            guard.insert(key, image.clone());
        }
        let max_w = style
            .max_width_px
            .or(style.width_px)
            .unwrap_or(self.cfg.column_px)
            .min(self.cfg.column_px)
            .max(32.0);
        Some(PreparedNode::Svg {
            id: self.next_id("svg"),
            image,
            max_w,
            height: style.height_px,
            align: style.text_align,
        })
    }

    fn render_image_el(
        &mut self,
        src: &str,
        style: &CssBoxStyle,
        align: Option<TextAlign>,
    ) -> Option<PreparedNode> {
        let image = decode_data_uri_image(src, self.cfg.image_cache)?;
        let max_w = style
            .max_width_px
            .or(style.width_px)
            .unwrap_or(self.cfg.column_px)
            .min(self.cfg.column_px)
            .max(32.0);
        let id = self.next_id("img");
        Some(PreparedNode::Image {
            id,
            image,
            max_w,
            width: style.width_px.map(|w| w.min(self.cfg.column_px)),
            height: style.height_px,
            align,
            href: format!("img:{src}"),
        })
    }

    fn render_nodes_into_container(
        &mut self,
        nodes: &[DomNode],
        parent_style: &CssBoxStyle,
        preserve_ws: bool,
        link: Option<&str>,
    ) -> Vec<PreparedNode> {
        let mut out: Vec<PreparedNode> = Vec::new();
        let mut flow = InlineFlow::default();
        let mut prev_elem: Option<ElemSnap> = None;
        let mut seen_element = false;
        let mut pending_float: Option<(FloatDir, PreparedNode)> = None;

        let push_node =
            |node: PreparedNode,
             out: &mut Vec<PreparedNode>,
             pending_float: &mut Option<(FloatDir, PreparedNode)>| {
                if let Some((dir, media)) = pending_float.take() {
                    out.push(PreparedNode::Floated {
                        float_dir: dir,
                        media: Box::new(media),
                        beside: vec![node],
                    });
                } else {
                    out.push(node);
                }
            };

        for node in nodes {
            match node {
                DomNode::Comment(_) => {}
                DomNode::Text(t) => {
                    flow.push_text(
                        t,
                        parent_style,
                        preserve_ws,
                        link,
                        self.cfg.hyphenation,
                        self.cfg.book_lang,
                    );
                }
                DomNode::Element {
                    tag_name,
                    attributes,
                    children,
                } => {
                    let tag = tag_name.to_ascii_lowercase();
                    if matches!(
                        tag.as_str(),
                        "head" | "style" | "script" | "title" | "meta" | "link" | "noscript"
                    ) {
                        continue;
                    }
                    let is_first = !seen_element;
                    seen_element = true;
                    let cur_snap = ElemSnap::from_attrs(&tag, attributes);
                    let node_style = compute_node_style(
                        &tag,
                        attributes,
                        parent_style,
                        self.cfg,
                        &self.css_rules,
                        &self.ancestors,
                        prev_elem.as_ref(),
                        &cur_snap,
                        is_first,
                    );
                    if node_style.display_none || node_style.visibility_hidden {
                        prev_elem = Some(cur_snap);
                        continue;
                    }

                    match tag.as_str() {
                        "br" => {
                            flow.text.push('\n');
                        }
                        "hr" => {
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            let h = node_style.height_px.unwrap_or(1.0).max(1.0);
                            let bg = node_style
                                .border_colors
                                .iter()
                                .flatten()
                                .copied()
                                .next()
                                .or(node_style.background_color)
                                .unwrap_or(self.cfg.palette.border);
                            push_node(
                                PreparedNode::Hr {
                                    height: h,
                                    color: bg,
                                },
                                &mut out,
                                &mut pending_float,
                            );
                        }
                        "img" => {
                            if let Some(src) = attributes.get("src") {
                                self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                                if let Some(el) =
                                    self.render_image_el(src, &node_style, node_style.text_align)
                                {
                                    if let Some(dir) = node_style.float_dir {
                                        if let Some((old_dir, old_media)) = pending_float.take() {
                                            out.push(PreparedNode::Floated {
                                                float_dir: old_dir,
                                                media: Box::new(old_media),
                                                beside: Vec::new(),
                                            });
                                        }
                                        pending_float = Some((dir, el));
                                    } else {
                                        push_node(el, &mut out, &mut pending_float);
                                    }
                                }
                            }
                        }
                        "svg" => {
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            let el = if let Some(src) = find_svg_image_href(children) {
                                self.render_image_el(&src, &node_style, node_style.text_align)
                            } else {
                                self.render_svg_node(node, &node_style)
                            };
                            if let Some(el) = el {
                                if let Some(dir) = node_style.float_dir {
                                    pending_float = Some((dir, el));
                                } else {
                                    push_node(el, &mut out, &mut pending_float);
                                }
                            }
                        }
                        "math" => {
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            if let Some(expr) = parse_mathml_node(node) {
                                let fs = node_style.font_size_px.unwrap_or(self.cfg.base_font_size);
                                let color = node_style.color.unwrap_or(self.cfg.palette.fg);
                                push_node(
                                    PreparedNode::Math {
                                        expr,
                                        font_size: fs,
                                        color,
                                    },
                                    &mut out,
                                    &mut pending_float,
                                );
                            }
                        }
                        "a" => {
                            let href = attributes.get("href").map(|s| s.as_str()).or(link);
                            self.collect_inline_children(
                                children,
                                &node_style,
                                preserve_ws,
                                href,
                                &mut flow,
                                &mut out,
                            );
                        }
                        _ if is_inline_tag(&tag) => {
                            if tag == "sup" || tag == "sub" {
                                let mut raw_sub = String::new();
                                collect_plain_dom_text(children, &mut raw_sub);
                                let mapped = if tag == "sup" {
                                    to_superscript(&raw_sub)
                                } else {
                                    to_subscript(&raw_sub)
                                };
                                if let Some(u) = mapped {
                                    flow.push_text(
                                        &u,
                                        parent_style,
                                        true,
                                        link,
                                        false,
                                        self.cfg.book_lang,
                                    );
                                    prev_elem = Some(cur_snap);
                                    continue;
                                }
                            }
                            self.collect_inline_children(
                                children,
                                &node_style,
                                preserve_ws,
                                link,
                                &mut flow,
                                &mut out,
                            );
                        }
                        "ul" | "ol" => {
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            let ordered = tag == "ol";
                            let start = attributes
                                .get("start")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1);
                            let mut items = Vec::new();
                            let mut idx = 0;
                            self.ancestors.push(cur_snap.clone());
                            let mut li_prev: Option<ElemSnap> = None;
                            let mut li_seen = false;
                            for child in children {
                                if let DomNode::Element {
                                    tag_name: ctag,
                                    attributes: cattrs,
                                    children: cchildren,
                                } = child
                                    && ctag.eq_ignore_ascii_case("li")
                                {
                                    let li_first = !li_seen;
                                    li_seen = true;
                                    let li_snap = ElemSnap::from_attrs("li", cattrs);
                                    let li_style = compute_node_style(
                                        "li",
                                        cattrs,
                                        &node_style,
                                        self.cfg,
                                        &self.css_rules,
                                        &self.ancestors,
                                        li_prev.as_ref(),
                                        &li_snap,
                                        li_first,
                                    );
                                    let marker = if ordered {
                                        format!("{}.", start + idx)
                                    } else {
                                        "•".to_string()
                                    };
                                    idx += 1;
                                    self.ancestors.push(li_snap.clone());
                                    let li_children = self.render_nodes_into_container(
                                        cchildren, &li_style, false, link,
                                    );
                                    self.ancestors.pop();
                                    let fs =
                                        li_style.font_size_px.unwrap_or(self.cfg.base_font_size);
                                    items.push(PreparedListItem {
                                        marker,
                                        marker_fs: fs,
                                        marker_color: li_style.color.unwrap_or(self.cfg.palette.fg),
                                        style: li_style,
                                        children: li_children,
                                    });
                                    li_prev = Some(li_snap);
                                }
                            }
                            self.ancestors.pop();
                            push_node(
                                PreparedNode::List {
                                    style: node_style,
                                    items,
                                },
                                &mut out,
                                &mut pending_float,
                            );
                        }
                        "table" => {
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            self.ancestors.push(cur_snap.clone());
                            let tbl = self.render_table(children, node_style);
                            self.ancestors.pop();
                            push_node(tbl, &mut out, &mut pending_float);
                        }
                        _ => {
                            // Block element: html, body, div, section, p, h1..h6, blockquote, pre, figure, etc.
                            self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
                            self.ancestors.push(cur_snap.clone());
                            let child_els = if tag == "pre"
                                && link.is_none()
                                && let Some((code, lang)) =
                                    extract_plain_code_block(children, attributes)
                                && !code.trim().is_empty()
                            {
                                let nodes = SyntaxHighlightEngine::parse_code(&code, &lang);
                                let dark = is_palette_dark(self.cfg.theme, &self.cfg.palette);
                                let mut code_flow = InlineFlow {
                                    text: code.clone(),
                                    ..Default::default()
                                };
                                for node in nodes {
                                    if node.start_byte < node.end_byte
                                        && node.end_byte <= code.len()
                                        && code.is_char_boundary(node.start_byte)
                                        && code.is_char_boundary(node.end_byte)
                                        && let Some((color, font_weight, font_style)) =
                                            syntax_node_color(&node.kind, dark)
                                    {
                                        code_flow.spans.push((
                                            node.start_byte..node.end_byte,
                                            HighlightStyle {
                                                color: Some(color),
                                                font_weight,
                                                font_style,
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                }
                                let mut pre_els = Vec::new();
                                self.flush_flow(&mut code_flow, &node_style, &mut pre_els, true);
                                pre_els
                            } else {
                                let is_pre = tag == "pre" || preserve_ws;
                                self.render_nodes_into_container(
                                    children,
                                    &node_style,
                                    is_pre,
                                    link,
                                )
                            };
                            self.ancestors.pop();
                            if !child_els.is_empty()
                                || node_style.border_widths.iter().any(|&w| w > 0.0)
                                || node_style.background_color.is_some()
                            {
                                let float_dir = node_style.float_dir;
                                let bx = PreparedNode::Box {
                                    style: node_style,
                                    children: child_els,
                                };
                                if let Some(dir) = float_dir {
                                    pending_float = Some((dir, bx));
                                } else {
                                    push_node(bx, &mut out, &mut pending_float);
                                }
                            }
                        }
                    }
                    prev_elem = Some(cur_snap);
                }
            }
        }

        let pre_len = out.len();
        self.flush_flow(&mut flow, parent_style, &mut out, preserve_ws);
        if let Some((dir, media)) = pending_float.take() {
            let beside = if out.len() > pre_len {
                out.split_off(pre_len)
            } else {
                Vec::new()
            };
            out.push(PreparedNode::Floated {
                float_dir: dir,
                media: Box::new(media),
                beside,
            });
        }
        out
    }

    fn collect_inline_children(
        &mut self,
        nodes: &[DomNode],
        style: &CssBoxStyle,
        preserve_ws: bool,
        link: Option<&str>,
        flow: &mut InlineFlow,
        out: &mut Vec<PreparedNode>,
    ) {
        for node in nodes {
            match node {
                DomNode::Comment(_) => {}
                DomNode::Text(t) => flow.push_text(
                    t,
                    style,
                    preserve_ws,
                    link,
                    self.cfg.hyphenation,
                    self.cfg.book_lang,
                ),
                DomNode::Element {
                    tag_name,
                    attributes,
                    children,
                } => {
                    let tag = tag_name.to_ascii_lowercase();
                    if matches!(
                        tag.as_str(),
                        "head" | "style" | "script" | "title" | "meta" | "link" | "noscript" | "rp"
                    ) {
                        continue;
                    }
                    let c_snap = ElemSnap::from_attrs(&tag, attributes);
                    let cstyle = compute_node_style(
                        &tag,
                        attributes,
                        style,
                        self.cfg,
                        &self.css_rules,
                        &self.ancestors,
                        None,
                        &c_snap,
                        false,
                    );
                    if cstyle.display_none || cstyle.visibility_hidden {
                        continue;
                    }
                    if tag == "br" {
                        flow.text.push('\n');
                    } else if tag == "rt" {
                        let mut rt_txt = String::new();
                        collect_plain_dom_text(children, &mut rt_txt);
                        let trimmed = rt_txt.trim();
                        if !trimmed.is_empty() {
                            let mut rt_style = cstyle.clone();
                            rt_style.color = Some(self.cfg.palette.muted);
                            flow.push_text(
                                &format!(" ({trimmed})"),
                                &rt_style,
                                true,
                                link,
                                false,
                                self.cfg.book_lang,
                            );
                        }
                    } else if tag == "sup" || tag == "sub" {
                        let mut raw_sub = String::new();
                        collect_plain_dom_text(children, &mut raw_sub);
                        let mapped = if tag == "sup" {
                            to_superscript(&raw_sub)
                        } else {
                            to_subscript(&raw_sub)
                        };
                        if let Some(u) = mapped {
                            flow.push_text(&u, style, true, link, false, self.cfg.book_lang);
                        } else {
                            self.collect_inline_children(
                                children,
                                &cstyle,
                                preserve_ws,
                                link,
                                flow,
                                out,
                            );
                        }
                    } else if tag == "img" {
                        if let Some(src) = attributes.get("src") {
                            self.flush_flow(flow, style, out, preserve_ws);
                            if let Some(el) = self.render_image_el(src, &cstyle, cstyle.text_align)
                            {
                                out.push(el);
                            }
                        }
                    } else if tag == "svg" {
                        self.flush_flow(flow, style, out, preserve_ws);
                        if let Some(src) = find_svg_image_href(children) {
                            if let Some(el) = self.render_image_el(&src, &cstyle, cstyle.text_align)
                            {
                                out.push(el);
                            }
                        } else if let Some(el) = self.render_svg_node(node, &cstyle) {
                            out.push(el);
                        }
                    } else if tag == "math" {
                        self.flush_flow(flow, style, out, preserve_ws);
                        if let Some(expr) = parse_mathml_node(node) {
                            let fs = cstyle.font_size_px.unwrap_or(self.cfg.base_font_size);
                            let color = cstyle.color.unwrap_or(self.cfg.palette.fg);
                            out.push(PreparedNode::Math {
                                expr,
                                font_size: fs,
                                color,
                            });
                        }
                    } else {
                        let clink = if tag == "a" {
                            attributes.get("href").map(|s| s.as_str()).or(link)
                        } else {
                            link
                        };
                        if let Some(before_txt) = self.css_rules.matching_pseudo_content(
                            &self.ancestors,
                            None,
                            &c_snap,
                            false,
                            false,
                        ) {
                            flow.push_text(
                                &before_txt,
                                &cstyle,
                                preserve_ws,
                                clink,
                                self.cfg.hyphenation,
                                self.cfg.book_lang,
                            );
                        }
                        self.collect_inline_children(
                            children,
                            &cstyle,
                            preserve_ws,
                            clink,
                            flow,
                            out,
                        );
                        if let Some(after_txt) = self.css_rules.matching_pseudo_content(
                            &self.ancestors,
                            None,
                            &c_snap,
                            false,
                            true,
                        ) {
                            flow.push_text(
                                &after_txt,
                                &cstyle,
                                preserve_ws,
                                clink,
                                self.cfg.hyphenation,
                                self.cfg.book_lang,
                            );
                        }
                    }
                }
            }
        }
    }

    fn render_table(&mut self, nodes: &[DomNode], table_style: CssBoxStyle) -> PreparedNode {
        let mut rows: Vec<(bool, &Vec<DomNode>)> = Vec::new();
        collect_table_rows(nodes, false, &mut rows);

        let mut prepared_rows = Vec::with_capacity(rows.len());
        for (in_thead, row_cells) in rows {
            let mut prepared_cells = Vec::new();
            for cell in row_cells {
                if let DomNode::Element {
                    tag_name,
                    attributes,
                    children,
                } = cell
                {
                    let ctag = tag_name.to_ascii_lowercase();
                    if ctag != "td" && ctag != "th" {
                        continue;
                    }
                    let c_snap = ElemSnap::from_attrs(&ctag, attributes);
                    let mut cstyle = compute_node_style(
                        &ctag,
                        attributes,
                        &table_style,
                        self.cfg,
                        &self.css_rules,
                        &self.ancestors,
                        None,
                        &c_snap,
                        false,
                    );
                    if ctag == "th" || in_thead {
                        cstyle.font_weight = Some(FontWeight::BOLD);
                        if cstyle.background_color.is_none() {
                            cstyle.background_color = Some(self.cfg.palette.surface);
                        }
                    }
                    let colspan = attributes
                        .get("colspan")
                        .and_then(|s| s.trim().parse::<u32>().ok())
                        .unwrap_or(1)
                        .clamp(1, 16);
                    let cell_children =
                        self.render_nodes_into_container(children, &cstyle, false, None);
                    prepared_cells.push(PreparedTableCell {
                        style: cstyle,
                        colspan,
                        children: cell_children,
                    });
                }
            }
            prepared_rows.push(prepared_cells);
        }
        PreparedNode::Table {
            style: table_style,
            rows: prepared_rows,
        }
    }
}

fn collect_table_rows<'a>(
    nodes: &'a [DomNode],
    in_thead: bool,
    out: &mut Vec<(bool, &'a Vec<DomNode>)>,
) {
    for node in nodes {
        if let DomNode::Element {
            tag_name, children, ..
        } = node
        {
            match tag_name.to_ascii_lowercase().as_str() {
                "tr" => out.push((in_thead, children)),
                "thead" => collect_table_rows(children, true, out),
                "tbody" | "tfoot" => collect_table_rows(children, false, out),
                _ => collect_table_rows(children, in_thead, out),
            }
        }
    }
}

fn is_inline_tag(tag: &str) -> bool {
    matches!(
        tag,
        "span"
            | "b"
            | "strong"
            | "i"
            | "em"
            | "u"
            | "ins"
            | "s"
            | "del"
            | "strike"
            | "code"
            | "kbd"
            | "samp"
            | "tt"
            | "small"
            | "big"
            | "sub"
            | "sup"
            | "mark"
            | "abbr"
            | "cite"
            | "dfn"
            | "var"
            | "q"
            | "time"
            | "bdi"
            | "bdo"
            | "font"
            | "label"
            | "ruby"
            | "rt"
            | "rp"
    )
}

fn find_svg_image_href(nodes: &[DomNode]) -> Option<String> {
    for n in nodes {
        if let DomNode::Element {
            tag_name,
            attributes,
            children,
        } = n
        {
            if tag_name.eq_ignore_ascii_case("image")
                && let Some(v) = attributes
                    .get("href")
                    .or_else(|| attributes.get("xlink:href"))
            {
                return Some(v.to_string());
            }
            if let Some(found) = find_svg_image_href(children) {
                return Some(found);
            }
        }
    }
    None
}

/// Map generic CSS font family keywords to real platform system fonts so GPUI
/// DirectWrite / CoreText / Fontconfig renders distinct typefaces.
pub fn resolve_font_family(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "sans-serif" | "system-ui" | "" => {
            if cfg!(target_os = "windows") {
                "Segoe UI".to_string()
            } else if cfg!(target_os = "macos") {
                "Helvetica Neue".to_string()
            } else {
                "DejaVu Sans".to_string()
            }
        }
        "serif" => {
            if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
                "Georgia".to_string()
            } else {
                "DejaVu Serif".to_string()
            }
        }
        "monospace" => {
            if cfg!(target_os = "windows") {
                "Consolas".to_string()
            } else if cfg!(target_os = "macos") {
                "Menlo".to_string()
            } else {
                "DejaVu Sans Mono".to_string()
            }
        }
        other => {
            let _ = other;
            name.trim().to_string()
        }
    }
}

/// Render an `EbookDomTree` into a full-fidelity GPUI element tree.
#[allow(dead_code)]
pub fn render_ebook_dom(dom: &EbookDomTree, cfg: &RenderConfig<'_>) -> AnyElement {
    PreparedDom::build(dom, cfg).render(
        &cfg.palette,
        &cfg.on_link_click,
        cfg.selection_anchor,
        cfg.last_link_pos,
    )
}

pub type SeekCallback = Arc<dyn Fn(f32, &mut Window, &mut App) + Send + Sync>;

/// Interactive reading progress scrubber with chapter boundary ticks,
/// hover preview pill, and click/drag seeking.
pub struct ProgressScrubber {
    pub id: ElementId,
    pub progress: f32,
    pub ticks: Vec<f32>,
    pub track_color: Hsla,
    pub fill_color: Hsla,
    pub tick_color: Hsla,
    pub thumb_color: Hsla,
    pub preview_bg: Hsla,
    pub preview_fg: Hsla,
    pub preview_border: Hsla,
    pub format_preview: Arc<dyn Fn(f32) -> String + Send + Sync>,
    pub on_seek: SeekCallback,
}

#[derive(Default)]
struct ScrubberState {
    dragging: bool,
    hover_pct: Option<f32>,
}

impl Element for ProgressScrubber {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = px(16.0).into();
        style.flex_shrink = 0.0;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let state = window.use_state(cx, |_, _| ScrubberState::default());
        let (is_dragging, hover_pct) = {
            let s = state.read(cx);
            (s.dragging, s.hover_pct)
        };
        let hovered = hitbox.is_hovered(window) || is_dragging;
        let track_h = if hovered { px(7.0) } else { px(5.0) };
        let track_y = bounds.top() + (bounds.size.height - track_h) * 0.5;
        let track_bounds = Bounds::new(
            Point::new(bounds.left(), track_y),
            size(bounds.size.width, track_h),
        );
        window.paint_quad(PaintQuad {
            bounds: track_bounds,
            background: self.track_color.into(),
            corner_radii: Corners::all(px(3.5)),
            border_widths: Edges::default(),
            border_color: transparent_black(),
            border_style: BorderStyle::default(),
        });

        let frac = (self.progress / 100.0).clamp(0.0, 1.0);
        let fill_w = bounds.size.width * frac;
        if fill_w > px(0.5) {
            window.paint_quad(PaintQuad {
                bounds: Bounds::new(Point::new(bounds.left(), track_y), size(fill_w, track_h)),
                background: self.fill_color.into(),
                corner_radii: Corners::all(px(3.5)),
                border_widths: Edges::default(),
                border_color: transparent_black(),
                border_style: BorderStyle::default(),
            });
        }

        for &tick in &self.ticks {
            if tick > 0.01 && tick < 0.99 {
                let tx = bounds.left() + bounds.size.width * tick;
                window.paint_quad(PaintQuad {
                    bounds: Bounds::new(Point::new(tx - px(0.75), track_y), size(px(1.5), track_h)),
                    background: self.tick_color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            }
        }

        let thumb_d = if hovered { px(13.0) } else { px(9.0) };
        let thumb_x =
            (bounds.left() + fill_w - thumb_d * 0.5).clamp(bounds.left(), bounds.right() - thumb_d);
        let thumb_y = bounds.top() + (bounds.size.height - thumb_d) * 0.5;
        window.paint_quad(PaintQuad {
            bounds: Bounds::new(Point::new(thumb_x, thumb_y), size(thumb_d, thumb_d)),
            background: self.thumb_color.into(),
            corner_radii: Corners::all(thumb_d * 0.5),
            border_widths: Edges::default(),
            border_color: transparent_black(),
            border_style: BorderStyle::default(),
        });

        if hovered && let Some(hp) = hover_pct {
            let label = (self.format_preview)(hp);
            let font = window.text_style().font();
            let run = TextRun {
                len: label.len(),
                font,
                color: self.preview_fg,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(label.into(), px(11.0), &[run], None);
            let pad_x = px(8.0);
            let pad_y = px(4.0);
            let pill_w = shaped.width + pad_x * 2.0;
            let pill_h = px(22.0);
            let hx = bounds.left() + bounds.size.width * (hp / 100.0).clamp(0.0, 1.0);
            let pill_x = (hx - pill_w * 0.5)
                .clamp(bounds.left(), (bounds.right() - pill_w).max(bounds.left()));
            let pill_y = bounds.top() - pill_h - px(6.0);
            window.paint_quad(PaintQuad {
                bounds: Bounds::new(Point::new(pill_x, pill_y), size(pill_w, pill_h)),
                background: self.preview_bg.into(),
                corner_radii: Corners::all(px(5.0)),
                border_widths: Edges::all(px(1.0)),
                border_color: self.preview_border,
                border_style: BorderStyle::default(),
            });
            let _ = shaped.paint(
                Point::new(pill_x + pad_x, pill_y + pad_y),
                px(14.0),
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }

        let pct_at = move |pos: Point<Pixels>| -> f32 {
            let w: f32 = bounds.size.width.into();
            if w <= 1.0 {
                return 0.0;
            }
            let rel: f32 = (pos.x - bounds.left()).into();
            ((rel / w) * 100.0).clamp(0.0, 100.0)
        };

        window.on_mouse_event({
            let state = state.clone();
            let hb = hitbox.clone();
            move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let inside = hb.is_hovered(window);
                    let dragging = state.read(cx).dragging;
                    if inside || dragging {
                        let p = pct_at(ev.position);
                        state.update(cx, |s, cx| {
                            if s.hover_pct != Some(p) {
                                s.hover_pct = Some(p);
                                cx.notify();
                            }
                        });
                    } else if state.read(cx).hover_pct.is_some() {
                        state.update(cx, |s, cx| {
                            s.hover_pct = None;
                            cx.notify();
                        });
                    }
                }
            }
        });

        window.on_mouse_event({
            let state = state.clone();
            let hb = hitbox.clone();
            move |ev: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble
                    && ev.button == MouseButton::Left
                    && hb.is_hovered(window)
                {
                    let p = pct_at(ev.position);
                    state.update(cx, |s, cx| {
                        s.dragging = true;
                        s.hover_pct = Some(p);
                        cx.notify();
                    });
                }
            }
        });

        window.on_mouse_event({
            let state = state;
            let on_seek = self.on_seek.clone();
            move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    let was_dragging = state.update(cx, |s, cx| {
                        let d = s.dragging;
                        s.dragging = false;
                        if d {
                            cx.notify();
                        }
                        d
                    });
                    if was_dragging {
                        let p = pct_at(ev.position);
                        on_seek(p, window, cx);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn test_parse_css_length_units() {
        assert_eq!(parse_css_length("12px", 16.0, 600.0), Some(12.0));
        assert_eq!(parse_css_length("1.5em", 16.0, 600.0), Some(24.0));
        assert_eq!(parse_css_length("2rem", 16.0, 600.0), Some(32.0));
        assert_eq!(parse_css_length("50%", 16.0, 600.0), Some(300.0));
        assert_eq!(parse_css_length("0", 16.0, 600.0), Some(0.0));
        assert!((parse_css_length("12pt", 16.0, 600.0).unwrap() - 16.0).abs() < 0.05);
    }

    #[core::prelude::v1::test]
    fn test_parse_css_color_formats() {
        assert!(parse_css_color("#222").is_some());
        assert!(parse_css_color("#1a2b3c").is_some());
        assert!(parse_css_color("rgb(10, 20, 30)").is_some());
        assert!(parse_css_color("rgba(10, 20, 30, 0.5)").is_some());
        assert!(parse_css_color("navy").is_some());
        assert_eq!(parse_css_color("transparent"), Some(transparent_black()));
    }

    #[core::prelude::v1::test]
    fn test_merge_highlights_splits_overlapping_ranges() {
        let h1 = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        };
        let h2 = HighlightStyle {
            background_color: Some(rgb(0xff9800).into()),
            ..Default::default()
        };
        let merged = merge_highlights(vec![(0..10, h1), (4..8, h2)]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].0, 0..4);
        assert_eq!(merged[0].1.font_weight, Some(FontWeight::BOLD));
        assert_eq!(merged[0].1.background_color, None);
        assert_eq!(merged[1].0, 4..8);
        assert_eq!(merged[1].1.font_weight, Some(FontWeight::BOLD));
        assert!(merged[1].1.background_color.is_some());
        assert_eq!(merged[2].0, 8..10);
    }

    #[core::prelude::v1::test]
    fn test_chapter_header_css_resolution() {
        let html = r#"<html><head><style>
            .chapter-header { border-top: 1.5px solid #222; border-bottom: 1.5px solid #222; padding: 12px 0; }
            .chapter-num { text-align: right; font-size: 0.85em; }
        </style></head><body>
            <div class="chapter-header"><p class="chapter-num">CHAPTER 1</p></div>
        </body></html>"#;
        let inlined = ebook_rs::inline_stylesheet_rules(html);
        let dom = EbookDomTree::parse(&inlined);
        let palette = crate::ui_helpers::theme_palette_for("Light", "", "");
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let sel_slot = Arc::new(Mutex::new(None));
        let link_slot = Arc::new(Mutex::new(None));
        let rules = CssRuleSet::default();
        let cfg = RenderConfig {
            id_prefix: "test",
            order_base: 0,
            theme: "Light",
            palette,
            base_font_size: 16.0,
            line_height: 1.6,
            font_family: "Georgia",
            text_align: "Default",
            rtl_mode: false,
            hyphenation: false,
            book_lang: "en",
            column_px: 640.0,
            annotations: &[],
            active_search: None,
            tts_highlight: None,
            image_cache: &cache,
            on_link_click: Arc::new(|_, _, _| {}),
            selection_anchor: &sel_slot,
            last_link_pos: &link_slot,
        };
        let parent = CssBoxStyle::default();

        fn find_el<'a>(nodes: &'a [DomNode], cls: &str) -> Option<&'a DomNode> {
            for n in nodes {
                if let DomNode::Element {
                    attributes,
                    children,
                    ..
                } = n
                {
                    if attributes.get("class").map(|c| c.as_str()) == Some(cls) {
                        return Some(n);
                    }
                    if let Some(f) = find_el(children, cls) {
                        return Some(f);
                    }
                }
            }
            None
        }

        let Some(DomNode::Element {
            tag_name,
            attributes,
            ..
        }) = find_el(&dom.root_nodes, "chapter-header")
        else {
            panic!("chapter-header not found");
        };
        let hdr_snap = ElemSnap::from_attrs(tag_name, attributes);
        let hdr_style = compute_node_style(
            &tag_name.to_ascii_lowercase(),
            attributes,
            &parent,
            &cfg,
            &rules,
            &[],
            None,
            &hdr_snap,
            true,
        );
        assert!((hdr_style.border_widths[0] - 1.5).abs() < 0.01);
        assert!((hdr_style.border_widths[2] - 1.5).abs() < 0.01);
        assert_eq!(hdr_style.padding[0], Some(12.0));
        assert_eq!(hdr_style.padding[2], Some(12.0));

        let Some(DomNode::Element {
            tag_name: ptag,
            attributes: pattrs,
            ..
        }) = find_el(&dom.root_nodes, "chapter-num")
        else {
            panic!("chapter-num not found");
        };
        let num_snap = ElemSnap::from_attrs(ptag, pattrs);
        let num_style = compute_node_style(
            &ptag.to_ascii_lowercase(),
            pattrs,
            &hdr_style,
            &cfg,
            &rules,
            &[hdr_snap],
            None,
            &num_snap,
            true,
        );
        assert_eq!(num_style.text_align, Some(TextAlign::Right));
        assert!((num_style.font_size_px.unwrap() - 13.6).abs() < 0.1);
    }

    #[core::prelude::v1::test]
    fn test_extract_plain_code_block_and_syntax_highlight() {
        let html = r#"<pre><code class="language-rust">// greeting
fn main() {
    struct Point { x: i32 }
}</code></pre>"#;
        let dom = EbookDomTree::parse(html);
        let Some(DomNode::Element {
            tag_name,
            attributes,
            children,
        }) = dom.root_nodes.first()
        else {
            panic!("expected <pre> element");
        };
        assert_eq!(tag_name.to_ascii_lowercase(), "pre");
        let (code, lang) =
            extract_plain_code_block(children, attributes).expect("plain code block");
        assert_eq!(lang, "rust");
        let nodes = SyntaxHighlightEngine::parse_code(&code, &lang);
        assert!(nodes.iter().any(|n| n.kind == "comment"));
        assert!(nodes.iter().any(|n| n.kind == "function_definition"));
        assert!(nodes.iter().any(|n| n.kind == "type_definition"));
    }

    #[core::prelude::v1::test]
    fn test_find_ci_ranges_handles_ascii_and_unicode_case_folding() {
        let ascii = find_ci_ranges("Hello World, hello!", "hello");
        assert_eq!(ascii, vec![0..5, 13..18]);

        // 'İ' lowercases to "i\u{307}" (3 bytes vs 2 bytes), changing byte length.
        let text = "Visit İstanbul and Straße today";
        let istanbul = find_ci_ranges(text, "İstanbul");
        assert_eq!(istanbul.len(), 1);
        assert_eq!(&text[istanbul[0].clone()], "İstanbul");
        let strasse = find_ci_ranges(text, "straße");
        assert_eq!(strasse.len(), 1);
        assert_eq!(&text[strasse[0].clone()], "Straße");
    }

    #[core::prelude::v1::test]
    fn test_semantic_html_styles_figure_dl_details() {
        let html = r#"<html><body>
            <figure><figcaption>Fig 1</figcaption></figure>
            <dl><dt>Term</dt><dd>Def</dd></dl>
            <details><summary>More</summary><p>Body</p></details>
        </body></html>"#;
        let dom = EbookDomTree::parse(html);
        let palette = crate::ui_helpers::theme_palette_for("Light", "", "");
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let sel_slot = Arc::new(Mutex::new(None));
        let link_slot = Arc::new(Mutex::new(None));
        let rules = CssRuleSet::default();
        let cfg = RenderConfig {
            id_prefix: "sem",
            order_base: 0,
            theme: "Light",
            palette,
            base_font_size: 16.0,
            line_height: 1.6,
            font_family: "Georgia",
            text_align: "Default",
            rtl_mode: false,
            hyphenation: false,
            book_lang: "en",
            column_px: 640.0,
            annotations: &[],
            active_search: None,
            tts_highlight: None,
            image_cache: &cache,
            on_link_click: Arc::new(|_, _, _| {}),
            selection_anchor: &sel_slot,
            last_link_pos: &link_slot,
        };
        let parent = CssBoxStyle::default();

        fn find_tag<'a>(nodes: &'a [DomNode], wanted: &str) -> Option<&'a DomNode> {
            for n in nodes {
                if let DomNode::Element {
                    tag_name, children, ..
                } = n
                {
                    if tag_name.eq_ignore_ascii_case(wanted) {
                        return Some(n);
                    }
                    if let Some(f) = find_tag(children, wanted) {
                        return Some(f);
                    }
                }
            }
            None
        }

        let DomNode::Element { attributes, .. } = find_tag(&dom.root_nodes, "figcaption").unwrap()
        else {
            unreachable!()
        };
        let fig_snap = ElemSnap::from_attrs("figcaption", attributes);
        let figcap = compute_node_style(
            "figcaption",
            attributes,
            &parent,
            &cfg,
            &rules,
            &[],
            None,
            &fig_snap,
            true,
        );
        assert_eq!(figcap.font_style, Some(FontStyle::Italic));
        assert_eq!(figcap.text_align, Some(TextAlign::Center));

        let DomNode::Element { attributes, .. } = find_tag(&dom.root_nodes, "dd").unwrap() else {
            unreachable!()
        };
        let dd_snap = ElemSnap::from_attrs("dd", attributes);
        let dd = compute_node_style(
            "dd",
            attributes,
            &parent,
            &cfg,
            &rules,
            &[],
            None,
            &dd_snap,
            false,
        );
        assert_eq!(dd.margin[3], Some(20.0));

        let DomNode::Element { attributes, .. } = find_tag(&dom.root_nodes, "details").unwrap()
        else {
            unreachable!()
        };
        let det_snap = ElemSnap::from_attrs("details", attributes);
        let details = compute_node_style(
            "details",
            attributes,
            &parent,
            &cfg,
            &rules,
            &[],
            None,
            &det_snap,
            true,
        );
        assert_eq!(details.border_radius, Some(6.0));
        assert_eq!(details.border_widths, [1.0, 1.0, 1.0, 1.0]);
    }

    #[core::prelude::v1::test]
    fn test_resolve_font_family_monospace_is_cross_platform() {
        let mono = resolve_font_family("monospace");
        if cfg!(target_os = "windows") {
            assert_eq!(mono, "Consolas");
        } else if cfg!(target_os = "macos") {
            assert_eq!(mono, "Menlo");
        } else {
            assert_eq!(mono, "DejaVu Sans Mono");
        }
    }

    #[core::prelude::v1::test]
    fn test_prepared_dom_preserves_colspan_links_and_highlights() {
        let html = r#"<html><body>
            <p>Hello <a href="https://example.com">world</a></p>
            <table><tr><td colspan="2">Wide</td><td>Narrow</td></tr></table>
        </body></html>"#;
        let dom = EbookDomTree::parse(html);
        let palette = crate::ui_helpers::theme_palette_for("Light", "", "");
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let sel_slot = Arc::new(Mutex::new(None));
        let link_slot = Arc::new(Mutex::new(None));
        let cfg = RenderConfig {
            id_prefix: "prep",
            order_base: 0,
            theme: "Light",
            palette,
            base_font_size: 16.0,
            line_height: 1.6,
            font_family: "Georgia",
            text_align: "Default",
            rtl_mode: false,
            hyphenation: false,
            book_lang: "en",
            column_px: 640.0,
            annotations: &[],
            active_search: Some("Hello"),
            tts_highlight: None,
            image_cache: &cache,
            on_link_click: Arc::new(|_, _, _| {}),
            selection_anchor: &sel_slot,
            last_link_pos: &link_slot,
        };
        let prepared = PreparedDom::build(&dom, &cfg);
        assert!(!prepared.nodes.is_empty());

        fn find_table(nodes: &[PreparedNode]) -> Option<&Vec<Vec<PreparedTableCell>>> {
            for n in nodes {
                match n {
                    PreparedNode::Table { rows, .. } => return Some(rows),
                    PreparedNode::Box { children, .. } => {
                        if let Some(r) = find_table(children) {
                            return Some(r);
                        }
                    }
                    _ => {}
                }
            }
            None
        }

        fn find_text<'a>(nodes: &'a [PreparedNode], needle: &str) -> Option<&'a PreparedTextBlock> {
            for n in nodes {
                match n {
                    PreparedNode::Text(t) if t.text.contains(needle) => return Some(t),
                    PreparedNode::Box { children, .. } => {
                        if let Some(t) = find_text(children, needle) {
                            return Some(t);
                        }
                    }
                    _ => {}
                }
            }
            None
        }

        let txt = find_text(&prepared.nodes, "Hello world").expect("prepared text block");
        assert_eq!(txt.links.len(), 1);
        assert_eq!(txt.links[0].1, "https://example.com");
        assert!(!txt.highlights.is_empty());

        let rows = find_table(&prepared.nodes).expect("prepared table");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0].colspan, 2);
        assert_eq!(rows[0][1].colspan, 1);
    }

    #[core::prelude::v1::test]
    fn test_foliate_pillars_pagination_math_svg_ruby_and_range_styles() {
        let mut long_paras = String::new();
        for i in 0..10 {
            long_paras.push_str(&format!(
                "<p>Paragraph {i}: This is a sufficiently long sentence with multiple words for testing true viewport pagination and widow orphan splitting across pages cleanly.</p>"
            ));
        }
        let html = format!(
            r#"<html><head><style>p + p {{ text-indent: 1.5em; }}</style></head><body>
            <h1>Chapter Title</h1>
            <p class="dropcap">Once upon a time in a quiet library.</p>
            <p>Water is H<sub>2</sub>O and E = mc<sup>2</sup> with <ruby>漢字<rt>かんじ</rt></ruby>.</p>
            <svg viewBox="0 0 20 20"><rect width="20" height="20"/></svg>
            <math><mfrac><mi>a</mi><mi>b</mi></mfrac></math>
            {long_paras}
            </body></html>"#
        );
        let dom = EbookDomTree::parse(&html);
        let palette = crate::ui_helpers::theme_palette_for("Light", "", "");
        let cache = Arc::new(Mutex::new(HashMap::new()));
        let sel_slot = Arc::new(Mutex::new(None));
        let link_slot = Arc::new(Mutex::new(None));
        let anns = vec![
            Annotation {
                section: 0,
                quote: "Water".into(),
                style: "squiggly".into(),
                color: "blue".into(),
                block_index: Some(1),
                char_range: Some((0, 5)),
                ..Default::default()
            },
            Annotation {
                section: 0,
                quote: "library".into(),
                style: "underline".into(),
                color: "green".into(),
                ..Default::default()
            },
        ];
        let cfg = RenderConfig {
            id_prefix: "fol",
            order_base: 0,
            theme: "Light",
            palette,
            base_font_size: 16.0,
            line_height: 1.6,
            font_family: "Georgia",
            text_align: "Justify",
            rtl_mode: false,
            hyphenation: true,
            book_lang: "en",
            column_px: 480.0,
            annotations: &anns,
            active_search: None,
            tts_highlight: Some("quiet"),
            image_cache: &cache,
            on_link_click: Arc::new(|_, _, _| {}),
            selection_anchor: &sel_slot,
            last_link_pos: &link_slot,
        };
        let prepared = PreparedDom::build(&dom, &cfg);
        let pages = prepared.paginate(480.0, 260.0);
        assert!(
            pages.len() >= 2,
            "expected multiple pages, got {}",
            pages.len()
        );

        fn has_kind(nodes: &[PreparedNode], pred: &dyn Fn(&PreparedNode) -> bool) -> bool {
            for n in nodes {
                if pred(n) {
                    return true;
                }
                if let PreparedNode::Box { children, .. } = n
                    && has_kind(children, pred)
                {
                    return true;
                }
            }
            false
        }
        assert!(has_kind(&prepared.nodes, &|n| matches!(
            n,
            PreparedNode::DropCap { .. }
        )));
        assert!(has_kind(&prepared.nodes, &|n| matches!(
            n,
            PreparedNode::Svg { .. }
        )));
        assert!(has_kind(&prepared.nodes, &|n| matches!(
            n,
            PreparedNode::Math { .. }
        )));
        assert!(has_kind(&prepared.nodes, &|n| matches!(
            n,
            PreparedNode::Text(t)
                if t.text.contains("H\u{2082}O")
                    && t.text.contains("mc\u{00B2}")
                    && t.text.contains("(\u{304B}\u{3093}\u{3058})")
        )));
    }
}
