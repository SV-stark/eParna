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
    let (code, lang) = extract_plain_code_block(children, attributes).expect("plain code block");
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

    let DomNode::Element { attributes, .. } = find_tag(&dom.root_nodes, "details").unwrap() else {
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
