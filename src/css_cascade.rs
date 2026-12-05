use ebook_rs::DomNode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElemSnap {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
}

impl ElemSnap {
    pub fn from_attrs<K, V, S>(tag: &str, attrs: &std::collections::HashMap<K, V, S>) -> Self
    where
        K: std::borrow::Borrow<str> + Eq + std::hash::Hash,
        V: AsRef<str>,
        S: std::hash::BuildHasher,
    {
        let id = attrs
            .get("id")
            .map(|v| v.as_ref().trim().to_string())
            .filter(|s| !s.is_empty());
        let classes = attrs
            .get("class")
            .map(|v| {
                v.as_ref()
                    .split_whitespace()
                    .map(|c| c.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            tag: tag.to_ascii_lowercase(),
            id,
            classes,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    AdjacentSibling,
}

#[derive(Clone, Debug, Default)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
    first_child: bool,
}

impl SimpleSelector {
    fn parse(raw: &str) -> Option<Self> {
        let mut s = raw.trim();
        if s.is_empty() {
            return None;
        }
        let mut sel = SimpleSelector::default();
        if let Some(stripped) = s.strip_suffix(":first-child") {
            sel.first_child = true;
            s = stripped;
        }
        if s.is_empty() && sel.first_child {
            return Some(sel);
        }
        // Ignore unsupported pseudo-classes / pseudo-elements safely
        if s.contains(':') {
            return None;
        }

        let mut token_start = 0usize;
        let mut kind = 0u8; // 0 = tag, 1 = class, 2 = id
        let bytes = s.as_bytes();
        let flush = |sel: &mut SimpleSelector, k: u8, part: &str| {
            if part.is_empty() {
                return;
            }
            match k {
                0 => {
                    if part != "*" {
                        sel.tag = Some(part.to_ascii_lowercase());
                    }
                }
                1 => sel.classes.push(part.to_ascii_lowercase()),
                2 => sel.id = Some(part.to_string()),
                _ => {}
            }
        };
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'.' || b == b'#' {
                flush(&mut sel, kind, &s[token_start..i]);
                token_start = i + 1;
                kind = if b == b'.' { 1 } else { 2 };
            }
        }
        flush(&mut sel, kind, &s[token_start..]);
        if sel.tag.is_none() && sel.id.is_none() && sel.classes.is_empty() && !sel.first_child {
            None
        } else {
            Some(sel)
        }
    }

    fn matches(&self, elem: &ElemSnap, is_first_child: bool) -> bool {
        if self.first_child && !is_first_child {
            return false;
        }
        if let Some(t) = &self.tag
            && &elem.tag != t
        {
            return false;
        }
        if let Some(id) = &self.id
            && elem.id.as_deref() != Some(id.as_str())
        {
            return false;
        }
        for c in &self.classes {
            if !elem.classes.iter().any(|ec| ec == c) {
                return false;
            }
        }
        true
    }

    fn specificity(&self) -> (u32, u32, u32) {
        let ids = if self.id.is_some() { 1 } else { 0 };
        let classes = self.classes.len() as u32 + if self.first_child { 1 } else { 0 };
        let tags = if self.tag.is_some() { 1 } else { 0 };
        (ids, classes, tags)
    }
}

#[derive(Clone, Debug)]
struct CssRule {
    /// Chain of `(combinator_from_prev, simple_selector)` where index 0's combinator is unused.
    chain: Vec<(Combinator, SimpleSelector)>,
    specificity: (u32, u32, u32),
    order: usize,
    declarations: String,
}

#[derive(Clone, Debug, Default)]
pub struct CssRuleSet {
    rules: Vec<CssRule>,
}

impl CssRuleSet {
    pub fn parse(css: &str) -> Self {
        let stripped = strip_css_comments(css);
        let mut rules = Vec::new();
        let mut idx = 0usize;
        let bytes = stripped.as_bytes();
        let mut order = 0usize;

        while idx < bytes.len() {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            if bytes[idx] == b'@' {
                // Skip @rules (@media, @font-face, @import, @page, etc.) cleanly
                let Some(rel_semi_or_brace) = stripped[idx..].find([';', '{']) else {
                    break;
                };
                let ch = stripped.as_bytes()[idx + rel_semi_or_brace];
                if ch == b';' {
                    idx += rel_semi_or_brace + 1;
                } else {
                    idx = skip_balanced_braces(&stripped, idx + rel_semi_or_brace);
                }
                continue;
            }
            let Some(brace_rel) = stripped[idx..].find('{') else {
                break;
            };
            let selector_group = stripped[idx..idx + brace_rel].trim();
            let body_start = idx + brace_rel + 1;
            let body_end = find_matching_brace(&stripped, idx + brace_rel);
            let declarations = stripped[body_start..body_end.saturating_sub(1)].trim();
            idx = body_end;

            if selector_group.is_empty() || declarations.is_empty() {
                continue;
            }
            for raw_sel in selector_group.split(',') {
                if let Some(chain) = parse_selector_chain(raw_sel) {
                    let mut spec = (0u32, 0u32, 0u32);
                    for (_, part) in &chain {
                        let s = part.specificity();
                        spec.0 += s.0;
                        spec.1 += s.1;
                        spec.2 += s.2;
                    }
                    rules.push(CssRule {
                        chain,
                        specificity: spec,
                        order,
                        declarations: declarations.to_string(),
                    });
                    order += 1;
                }
            }
        }
        Self { rules }
    }

    pub fn matching_declarations(
        &self,
        ancestors: &[ElemSnap],
        prev_sibling: Option<&ElemSnap>,
        current: &ElemSnap,
        is_first_child: bool,
    ) -> String {
        if self.rules.is_empty() {
            return String::new();
        }
        let mut matched: Vec<((u32, u32, u32), usize, &str)> = Vec::new();
        for rule in &self.rules {
            if rule_matches(
                &rule.chain,
                ancestors,
                prev_sibling,
                current,
                is_first_child,
            ) {
                matched.push((rule.specificity, rule.order, rule.declarations.as_str()));
            }
        }
        matched.sort_by_key(|(spec, order, _)| (*spec, *order));
        let mut out = String::new();
        for (_, _, decl) in matched {
            if !out.is_empty() && !out.ends_with(';') {
                out.push(';');
            }
            out.push_str(decl);
        }
        out
    }
}

fn rule_matches(
    chain: &[(Combinator, SimpleSelector)],
    ancestors: &[ElemSnap],
    prev_sibling: Option<&ElemSnap>,
    current: &ElemSnap,
    is_first_child: bool,
) -> bool {
    let Some((_, last_sel)) = chain.last() else {
        return false;
    };
    if !last_sel.matches(current, is_first_child) {
        return false;
    }
    if chain.len() == 1 {
        return true;
    }

    // Walk backwards from chain[chain.len() - 1]
    let mut anc_idx = ancestors.len();
    let mut i = chain.len() - 1;
    let mut used_sibling = false;
    while i > 0 {
        let comb = chain[i].0;
        let target = &chain[i - 1].1;
        match comb {
            Combinator::AdjacentSibling => {
                if used_sibling {
                    return false;
                }
                let Some(prev) = prev_sibling else {
                    return false;
                };
                if !target.matches(prev, false) {
                    return false;
                }
                used_sibling = true;
            }
            Combinator::Child => {
                if anc_idx == 0 {
                    return false;
                }
                anc_idx -= 1;
                if !target.matches(&ancestors[anc_idx], false) {
                    return false;
                }
            }
            Combinator::Descendant => {
                let mut found = false;
                while anc_idx > 0 {
                    anc_idx -= 1;
                    if target.matches(&ancestors[anc_idx], false) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return false;
                }
            }
        }
        i -= 1;
    }
    true
}

fn parse_selector_chain(raw: &str) -> Option<Vec<(Combinator, SimpleSelector)>> {
    let mut normalized = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        if ch == '>' || ch == '+' {
            normalized.push(' ');
            normalized.push(ch);
            normalized.push(' ');
        } else {
            normalized.push(ch);
        }
    }
    let mut chain = Vec::new();
    let mut next_comb = Combinator::Descendant;
    for tok in normalized.split_whitespace() {
        if tok == ">" {
            next_comb = Combinator::Child;
        } else if tok == "+" {
            next_comb = Combinator::AdjacentSibling;
        } else {
            let sel = SimpleSelector::parse(tok)?;
            chain.push((next_comb, sel));
            next_comb = Combinator::Descendant;
        }
    }
    if chain.is_empty() { None } else { Some(chain) }
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn find_matching_brace(s: &str, open_pos: usize) -> usize {
    let mut depth = 0usize;
    for (rel, ch) in s[open_pos..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open_pos + rel + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

fn skip_balanced_braces(s: &str, open_pos: usize) -> usize {
    find_matching_brace(s, open_pos)
}

/// Collect all `<style>` block contents from a parsed DOM tree.
pub fn extract_style_blocks(nodes: &[DomNode]) -> String {
    let mut out = String::new();
    for node in nodes {
        if let DomNode::Element {
            tag_name, children, ..
        } = node
        {
            if tag_name.eq_ignore_ascii_case("style") {
                for child in children {
                    if let DomNode::Text(t) = child {
                        out.push_str(t);
                        out.push('\n');
                    }
                }
            } else {
                let nested = extract_style_blocks(children);
                if !nested.is_empty() {
                    out.push_str(&nested);
                }
            }
        }
    }
    out
}

/// Convert short text inside `<sup>` into Unicode superscript characters when all characters map cleanly.
pub fn to_superscript(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 16 {
        return None;
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        let mapped = match ch {
            '0' => '\u{2070}',
            '1' => '\u{00B9}',
            '2' => '\u{00B2}',
            '3' => '\u{00B3}',
            '4' => '\u{2074}',
            '5' => '\u{2075}',
            '6' => '\u{2076}',
            '7' => '\u{2077}',
            '8' => '\u{2078}',
            '9' => '\u{2079}',
            '+' => '\u{207A}',
            '-' | '\u{2212}' => '\u{207B}',
            '=' => '\u{207C}',
            '(' => '\u{207D}',
            ')' => '\u{207E}',
            'n' => '\u{207F}',
            'i' => '\u{2071}',
            _ => return None,
        };
        out.push(mapped);
    }
    Some(out)
}

/// Convert short text inside `<sub>` into Unicode subscript characters when all characters map cleanly.
pub fn to_subscript(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 16 {
        return None;
    }
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        let mapped = match ch {
            '0' => '\u{2080}',
            '1' => '\u{2081}',
            '2' => '\u{2082}',
            '3' => '\u{2083}',
            '4' => '\u{2084}',
            '5' => '\u{2085}',
            '6' => '\u{2086}',
            '7' => '\u{2087}',
            '8' => '\u{2088}',
            '9' => '\u{2089}',
            '+' => '\u{208A}',
            '-' | '\u{2212}' => '\u{208B}',
            '=' => '\u{208C}',
            '(' => '\u{208D}',
            ')' => '\u{208E}',
            _ => return None,
        };
        out.push(mapped);
    }
    Some(out)
}

fn is_vowel(ch: char) -> bool {
    matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Insert Unicode soft hyphens (`\u{00AD}`) into long alphabetic words for book-grade wrapping.
pub fn insert_soft_hyphens(text: &str, lang: &str) -> String {
    let lang_low = lang.to_ascii_lowercase();
    if lang_low.starts_with("zh") || lang_low.starts_with("ja") || lang_low.starts_with("ko") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 32);
    let mut word = String::new();
    let flush_word = |w: &mut String, dest: &mut String| {
        if w.is_empty() {
            return;
        }
        let chars: Vec<char> = w.chars().collect();
        let all_upper = chars.iter().all(|c| !c.is_alphabetic() || c.is_uppercase());
        if chars.len() >= 7 && !all_upper && chars.iter().all(|c| c.is_ascii_alphabetic()) {
            let mut last_cut = 0usize;
            for i in 2..chars.len().saturating_sub(2) {
                if is_vowel(chars[i - 1])
                    && !is_vowel(chars[i])
                    && is_vowel(chars[i + 1])
                    && i - last_cut >= 3
                {
                    let seg: String = chars[last_cut..i].iter().collect();
                    dest.push_str(&seg);
                    dest.push('\u{00AD}');
                    last_cut = i;
                }
            }
            let tail: String = chars[last_cut..].iter().collect();
            dest.push_str(&tail);
        } else {
            dest.push_str(w);
        }
        w.clear();
    };
    for ch in text.chars() {
        if ch.is_ascii_alphabetic() {
            word.push(ch);
        } else {
            flush_word(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush_word(&mut word, &mut out);
    out
}

/// Serialize a `DomNode` subtree (such as an inline `<svg>`) back into XML text.
pub fn serialize_dom_node_xml(node: &DomNode) -> String {
    let mut out = String::new();
    write_dom_node_xml(node, &mut out);
    out
}

fn write_dom_node_xml(node: &DomNode, out: &mut String) {
    match node {
        DomNode::Text(t) => {
            for ch in t.chars() {
                match ch {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    _ => out.push(ch),
                }
            }
        }
        DomNode::Comment(_) => {}
        DomNode::Element {
            tag_name,
            attributes,
            children,
        } => {
            out.push('<');
            out.push_str(tag_name);
            if tag_name.eq_ignore_ascii_case("svg") && !attributes.contains_key("xmlns") {
                out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
            }
            let mut keys: Vec<&str> = attributes.keys().map(|s| s.as_str()).collect();
            keys.sort();
            for k in keys {
                if let Some(v) = attributes.get(k) {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    for ch in v.chars() {
                        match ch {
                            '&' => out.push_str("&amp;"),
                            '"' => out.push_str("&quot;"),
                            '<' => out.push_str("&lt;"),
                            '>' => out.push_str("&gt;"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('"');
                }
            }
            if children.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                for child in children {
                    write_dom_node_xml(child, out);
                }
                out.push_str("</");
                out.push_str(tag_name);
                out.push('>');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_css_cascade_combinators_and_specificity() {
        let rules = CssRuleSet::parse(
            "p { color: #111111; }
             p + p { text-indent: 1.5em; }
             section > h1 { font-size: 24px; }
             .lead:first-child { font-weight: bold; }
             #hero { color: #222222; }",
        );
        let section = ElemSnap {
            tag: "section".into(),
            id: None,
            classes: vec![],
        };
        let p_first = ElemSnap {
            tag: "p".into(),
            id: Some("hero".into()),
            classes: vec!["lead".into()],
        };
        let p_second = ElemSnap {
            tag: "p".into(),
            id: None,
            classes: vec![],
        };
        let h1 = ElemSnap {
            tag: "h1".into(),
            id: None,
            classes: vec![],
        };

        let decl_first =
            rules.matching_declarations(std::slice::from_ref(&section), None, &p_first, true);
        assert!(decl_first.contains("font-weight: bold"));
        assert!(decl_first.contains("color: #222222"));

        let decl_second = rules.matching_declarations(
            std::slice::from_ref(&section),
            Some(&p_first),
            &p_second,
            false,
        );
        assert!(decl_second.contains("text-indent: 1.5em"));

        let decl_h1 = rules.matching_declarations(&[section], None, &h1, true);
        assert!(decl_h1.contains("font-size: 24px"));
    }

    #[test]
    fn test_superscript_subscript_and_soft_hyphens() {
        assert_eq!(to_superscript("12").as_deref(), Some("\u{00B9}\u{00B2}"));
        assert_eq!(to_subscript("2").as_deref(), Some("\u{2082}"));
        assert_eq!(to_superscript("word"), None);

        let hyph = insert_soft_hyphens("typography and reading", "en");
        assert!(hyph.contains('\u{00AD}'));
        assert_eq!(insert_soft_hyphens("cat", "en"), "cat");
        assert_eq!(insert_soft_hyphens("typography", "ja"), "typography");
    }

    #[test]
    fn test_serialize_dom_node_xml_for_svg() {
        let mut svg_attrs: std::collections::HashMap<_, _, _> = Default::default();
        svg_attrs.insert("viewBox".into(), "0 0 10 10".into());
        let mut rect_attrs: std::collections::HashMap<_, _, _> = Default::default();
        rect_attrs.insert("width".into(), "10".into());
        rect_attrs.insert("height".into(), "10".into());
        let node = DomNode::Element {
            tag_name: "svg".into(),
            attributes: svg_attrs.into(),
            children: vec![DomNode::Element {
                tag_name: "rect".into(),
                attributes: rect_attrs.into(),
                children: vec![],
            }],
        };
        let xml = serialize_dom_node_xml(&node);
        assert!(xml.contains("xmlns=\"http://www.w3.org/2000/svg\""));
        assert!(xml.contains("<rect height=\"10\" width=\"10\"/>"));
        assert!(xml.ends_with("</svg>"));
    }
}
