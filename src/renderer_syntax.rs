use ebook_rs::{DomNode, decode_html_entities};
use gpui_kit::{FontStyle, FontWeight, HighlightStyle, Hsla, rgb, rgba};
use std::collections::HashMap;
use std::ops::Range;

pub(crate) fn extract_lang_from_attrs<K, V, S>(attrs: &HashMap<K, V, S>) -> Option<String>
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

pub(crate) fn extract_plain_code_block<K, V, S>(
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

pub(crate) fn highlight_code_with_syntect(
    code: &str,
    lang: &str,
    dark: bool,
) -> Option<Vec<(Range<usize>, HighlightStyle)>> {
    use std::sync::OnceLock;
    use syntect::easy::HighlightLines;
    use syntect::highlighting::{FontStyle as SynFontStyle, ThemeSet};
    use syntect::parsing::SyntaxSet;
    use syntect::util::LinesWithEndings;

    let token = lang.trim();
    if token.is_empty() || token.eq_ignore_ascii_case("text") || token.eq_ignore_ascii_case("plain")
    {
        return None;
    }

    static SYNTAX_SET: OnceLock<SyntaxSet> = OnceLock::new();
    static THEME_SET: OnceLock<ThemeSet> = OnceLock::new();
    let ss = SYNTAX_SET.get_or_init(SyntaxSet::load_defaults_newlines);
    let ts = THEME_SET.get_or_init(ThemeSet::load_defaults);

    let syntax = ss.find_syntax_by_token(token)?;
    let theme_name = if dark {
        "base16-ocean.dark"
    } else {
        "InspiredGitHub"
    };
    let theme = ts
        .themes
        .get(theme_name)
        .or_else(|| ts.themes.values().next())?;

    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut spans = Vec::new();
    let mut offset = 0usize;
    for line in LinesWithEndings::from(code) {
        let Ok(ranges) = highlighter.highlight_line(line, ss) else {
            return None;
        };
        for (style, text) in ranges {
            let len = text.len();
            if len > 0 {
                let end = offset + len;
                if end <= code.len() && code.is_char_boundary(offset) && code.is_char_boundary(end)
                {
                    let c = style.foreground;
                    let color: Hsla = rgba(
                        (u32::from(c.r) << 24)
                            | (u32::from(c.g) << 16)
                            | (u32::from(c.b) << 8)
                            | u32::from(c.a),
                    )
                    .into();
                    let font_weight = if style.font_style.contains(SynFontStyle::BOLD) {
                        Some(FontWeight::BOLD)
                    } else {
                        None
                    };
                    let font_style = if style.font_style.contains(SynFontStyle::ITALIC) {
                        Some(FontStyle::Italic)
                    } else {
                        None
                    };
                    spans.push((
                        offset..end,
                        HighlightStyle {
                            color: Some(color),
                            font_weight,
                            font_style,
                            ..Default::default()
                        },
                    ));
                }
                offset = end;
            }
        }
    }
    Some(spans)
}

pub(crate) fn syntax_node_color(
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
