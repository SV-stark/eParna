use ebook_rs::DomNode;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElemSnap {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, String)>,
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
        let attrs_list = attrs
            .iter()
            .filter_map(|(k, v)| {
                let kl = k.borrow().to_ascii_lowercase();
                if kl == "id" || kl == "class" || kl == "style" {
                    None
                } else {
                    Some((kl, v.as_ref().to_string()))
                }
            })
            .collect();
        Self {
            tag: tag.to_ascii_lowercase(),
            id,
            classes,
            attrs: attrs_list,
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
    attrs: Vec<(String, Option<String>)>,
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
        // Extract `[attr]` or `[attr="val"]` attribute selectors
        let mut base = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(open) = rest.find('[') {
            base.push_str(&rest[..open]);
            let after_open = &rest[open + 1..];
            let close = after_open.find(']')?;
            let inside = after_open[..close].trim();
            if let Some((ak, av)) = inside.split_once('=') {
                let ak = ak.trim().trim_end_matches(['~', '|', '^', '$', '*']).trim();
                let av = av.trim().trim_matches(['"', '\'']).to_string();
                if !ak.is_empty() {
                    sel.attrs.push((ak.to_ascii_lowercase(), Some(av)));
                }
            } else if !inside.is_empty() {
                sel.attrs.push((inside.to_ascii_lowercase(), None));
            }
            rest = &after_open[close + 1..];
        }
        base.push_str(rest);
        let s = base.trim();
        if s.is_empty() && (sel.first_child || !sel.attrs.is_empty()) {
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
        if sel.tag.is_none()
            && sel.id.is_none()
            && sel.classes.is_empty()
            && sel.attrs.is_empty()
            && !sel.first_child
        {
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
        for (ak, av) in &self.attrs {
            let Some((_, actual)) = elem.attrs.iter().find(|(k, _)| k == ak) else {
                return false;
            };
            if let Some(expected) = av
                && actual != expected
            {
                return false;
            }
        }
        true
    }

    fn specificity(&self) -> (u32, u32, u32) {
        let ids = if self.id.is_some() { 1 } else { 0 };
        let classes = self.classes.len() as u32
            + self.attrs.len() as u32
            + if self.first_child { 1 } else { 0 };
        let tags = if self.tag.is_some() { 1 } else { 0 };
        (ids, classes, tags)
    }
}

fn strip_css_important(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 9 {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(before) = lower.strip_suffix("important") {
            let before_trimmed = before.trim_end();
            if let Some(bang_stripped) = before_trimmed.strip_suffix('!') {
                return trimmed[..bang_stripped.len()].trim();
            }
        }
    }
    trimmed
}

fn parse_css_declarations(raw: &str) -> Vec<(String, String)> {
    raw.split(';')
        .filter_map(|decl| {
            let decl = decl.trim();
            let (k, v) = decl.split_once(':')?;
            let prop = k.trim().to_ascii_lowercase();
            let val = strip_css_important(v);
            if prop.is_empty() || val.is_empty() {
                None
            } else {
                Some((prop, val.to_string()))
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PseudoKind {
    Before,
    After,
}

#[derive(Clone, Debug)]
struct CssRule {
    /// Chain of `(combinator_from_prev, simple_selector)` where index 0's combinator is unused.
    chain: Vec<(Combinator, SimpleSelector)>,
    pseudo: Option<PseudoKind>,
    specificity: (u32, u32, u32),
    order: usize,
    declarations: Vec<(String, String)>,
}

fn strip_pseudo_suffix(raw: &str) -> (&str, Option<PseudoKind>) {
    let trimmed = raw.trim();
    for (suffix, kind) in [
        ("::before", PseudoKind::Before),
        (":before", PseudoKind::Before),
        ("::after", PseudoKind::After),
        (":after", PseudoKind::After),
    ] {
        if let Some(prefix) = trimmed.strip_suffix(suffix) {
            return (prefix.trim(), Some(kind));
        }
    }
    (trimmed, None)
}

fn decode_css_content(val: &str) -> Option<String> {
    let t = val.trim();
    if matches!(t.to_ascii_lowercase().as_str(), "none" | "normal" | "") {
        return None;
    }
    let unquoted = if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        &t[1..t.len() - 1]
    } else {
        return None;
    };
    let mut out = String::with_capacity(unquoted.len());
    let mut chars = unquoted.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 && chars.peek().is_some_and(|ch| ch.is_ascii_hexdigit()) {
            if let Some(h) = chars.next() {
                hex.push(h);
            }
        }
        if !hex.is_empty() {
            // CSS consumes one optional trailing whitespace char after a hex escape.
            if chars.peek().is_some_and(|ch| matches!(ch, ' ' | '\t')) {
                chars.next();
            }
            if let Ok(cp) = u32::from_str_radix(&hex, 16)
                && let Some(decoded) = char::from_u32(cp)
            {
                out.push(decoded);
            }
        } else if let Some(esc) = chars.next() {
            out.push(esc);
        }
    }
    Some(out)
}

#[derive(Clone, Debug, Default)]
pub struct CssRuleSet {
    rules: Vec<CssRule>,
}

impl CssRuleSet {
    pub fn parse(css: &str) -> Self {
        let stripped = strip_css_comments(css);
        let mut rules = Vec::new();
        let mut order = 0usize;
        Self::parse_into(&stripped, &mut rules, &mut order);
        Self { rules }
    }

    fn parse_into(stripped: &str, rules: &mut Vec<CssRule>, order: &mut usize) {
        let mut idx = 0usize;
        let bytes = stripped.as_bytes();

        while idx < bytes.len() {
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            if bytes[idx] == b'@' {
                let Some(rel_semi_or_brace) = stripped[idx..].find([';', '{']) else {
                    break;
                };
                let ch = stripped.as_bytes()[idx + rel_semi_or_brace];
                if ch == b';' {
                    idx += rel_semi_or_brace + 1;
                } else {
                    let prelude = stripped[idx..idx + rel_semi_or_brace]
                        .trim()
                        .to_ascii_lowercase();
                    let body_start = idx + rel_semi_or_brace + 1;
                    let body_end = skip_balanced_braces(stripped, idx + rel_semi_or_brace);
                    if prelude.starts_with("@media") && !prelude.contains("print") {
                        let inner = &stripped[body_start..body_end.saturating_sub(1)];
                        Self::parse_into(inner, rules, order);
                    }
                    idx = body_end;
                }
                continue;
            }
            let Some(brace_rel) = stripped[idx..].find('{') else {
                break;
            };
            let selector_group = stripped[idx..idx + brace_rel].trim();
            let body_start = idx + brace_rel + 1;
            let body_end = find_matching_brace(stripped, idx + brace_rel);
            let declarations = stripped[body_start..body_end.saturating_sub(1)].trim();
            idx = body_end;

            if selector_group.is_empty() || declarations.is_empty() {
                continue;
            }
            let parsed_decls = parse_css_declarations(declarations);
            if parsed_decls.is_empty() {
                continue;
            }
            for raw_sel in selector_group.split(',') {
                let (base_sel, pseudo) = strip_pseudo_suffix(raw_sel);
                if let Some(chain) = parse_selector_chain(base_sel) {
                    let mut spec = (0u32, 0u32, 0u32);
                    for (_, part) in &chain {
                        let s = part.specificity();
                        spec.0 += s.0;
                        spec.1 += s.1;
                        spec.2 += s.2;
                    }
                    rules.push(CssRule {
                        chain,
                        pseudo,
                        specificity: spec,
                        order: *order,
                        declarations: parsed_decls.clone(),
                    });
                    *order += 1;
                }
            }
        }
    }

    pub fn matching_declaration_pairs(
        &self,
        ancestors: &[ElemSnap],
        prev_sibling: Option<&ElemSnap>,
        current: &ElemSnap,
        is_first_child: bool,
    ) -> Vec<(&str, &str)> {
        if self.rules.is_empty() {
            return Vec::new();
        }
        type MatchedRule<'a> = ((u32, u32, u32), usize, &'a [(String, String)]);
        let mut matched: Vec<MatchedRule<'_>> = Vec::new();
        for rule in &self.rules {
            if rule.pseudo.is_none()
                && rule_matches(
                    &rule.chain,
                    ancestors,
                    prev_sibling,
                    current,
                    is_first_child,
                )
            {
                matched.push((rule.specificity, rule.order, rule.declarations.as_slice()));
            }
        }
        matched.sort_by_key(|(spec, order, _)| (*spec, *order));
        let mut out = Vec::new();
        for (_, _, decls) in matched {
            for (k, v) in decls {
                out.push((k.as_str(), v.as_str()));
            }
        }
        out
    }

    pub fn matching_pseudo_content(
        &self,
        ancestors: &[ElemSnap],
        prev_sibling: Option<&ElemSnap>,
        current: &ElemSnap,
        is_first_child: bool,
        is_after: bool,
    ) -> Option<String> {
        let target = if is_after {
            PseudoKind::After
        } else {
            PseudoKind::Before
        };
        type MatchedRule<'a> = ((u32, u32, u32), usize, &'a [(String, String)]);
        let mut matched: Vec<MatchedRule<'_>> = Vec::new();
        for rule in &self.rules {
            if rule.pseudo == Some(target)
                && rule_matches(
                    &rule.chain,
                    ancestors,
                    prev_sibling,
                    current,
                    is_first_child,
                )
            {
                matched.push((rule.specificity, rule.order, rule.declarations.as_slice()));
            }
        }
        matched.sort_by_key(|(spec, order, _)| (*spec, *order));
        let mut content: Option<String> = None;
        for (_, _, decls) in matched {
            for (k, v) in decls {
                if k == "content" {
                    content = decode_css_content(v);
                }
            }
        }
        content
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn matching_declarations(
        &self,
        ancestors: &[ElemSnap],
        prev_sibling: Option<&ElemSnap>,
        current: &ElemSnap,
        is_first_child: bool,
    ) -> String {
        let pairs =
            self.matching_declaration_pairs(ancestors, prev_sibling, current, is_first_child);
        let mut out = String::new();
        for (k, v) in pairs {
            if !out.is_empty() {
                out.push(';');
            }
            out.push_str(k);
            out.push(':');
            out.push_str(v);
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

fn hyphenation_language(lang: &str) -> Option<hyphenation::Language> {
    use hyphenation::Language;
    let norm = lang.trim().to_ascii_lowercase().replace('_', "-");
    if norm.starts_with("zh") || norm.starts_with("ja") || norm.starts_with("ko") {
        return None;
    }
    match norm.as_str() {
        "en-gb" => Some(Language::EnglishGB),
        "en" | "en-us" | "" => Some(Language::EnglishUS),
        "de" | "de-de" | "de-at" | "de-ch" => Some(Language::German1996),
        "fr" | "fr-fr" | "fr-ca" => Some(Language::French),
        "es" | "es-es" | "es-mx" => Some(Language::Spanish),
        "it" | "it-it" => Some(Language::Italian),
        "pt" | "pt-pt" | "pt-br" => Some(Language::Portuguese),
        "nl" | "nl-nl" => Some(Language::Dutch),
        "ru" | "ru-ru" => Some(Language::Russian),
        "pl" | "pl-pl" => Some(Language::Polish),
        "sv" | "sv-se" => Some(Language::Swedish),
        "da" | "da-dk" => Some(Language::Danish),
        "nb" | "no" => Some(Language::NorwegianBokmal),
        "nn" => Some(Language::NorwegianNynorsk),
        "fi" | "fi-fi" => Some(Language::Finnish),
        "hu" | "hu-hu" => Some(Language::Hungarian),
        "cs" | "cs-cz" => Some(Language::Czech),
        "sk" | "sk-sk" => Some(Language::Slovak),
        "tr" | "tr-tr" => Some(Language::Turkish),
        "la" => Some(Language::Latin),
        other => match other.split('-').next().unwrap_or("") {
            "en" => Some(Language::EnglishUS),
            "de" => Some(Language::German1996),
            "fr" => Some(Language::French),
            "es" => Some(Language::Spanish),
            "it" => Some(Language::Italian),
            "pt" => Some(Language::Portuguese),
            "nl" => Some(Language::Dutch),
            "ru" => Some(Language::Russian),
            "pl" => Some(Language::Polish),
            "sv" => Some(Language::Swedish),
            "da" => Some(Language::Danish),
            "fi" => Some(Language::Finnish),
            "hu" => Some(Language::Hungarian),
            "cs" => Some(Language::Czech),
            "tr" => Some(Language::Turkish),
            _ => None,
        },
    }
}

fn with_hyphenator<R>(
    lang: hyphenation::Language,
    f: impl FnOnce(&hyphenation::Standard) -> R,
) -> Option<R> {
    use hyphenation::Load;
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<hyphenation::Language, hyphenation::Standard>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().ok()?;
    if !guard.contains_key(&lang)
        && let Ok(dict) = hyphenation::Standard::from_embedded(lang)
    {
        guard.insert(lang, dict);
    }
    guard.get(&lang).map(f)
}

/// Insert Unicode soft hyphens (`\u{00AD}`) into long alphabetic words using
/// Knuth-Liang dictionary patterns (`hyphenation` crate).
pub fn insert_soft_hyphens(text: &str, lang: &str) -> String {
    use hyphenation::Hyphenator;
    let Some(hyph_lang) = hyphenation_language(lang) else {
        return text.to_string();
    };
    let mut out = String::with_capacity(text.len() + 32);
    let flush_word = |w: &str, dest: &mut String| {
        if w.is_empty() {
            return;
        }
        let char_count = w.chars().count();
        let all_upper = w.chars().all(|c| !c.is_alphabetic() || c.is_uppercase());
        if char_count >= 6 && !all_upper {
            let wrote = with_hyphenator(hyph_lang, |dict| {
                let breaks = dict.hyphenate(w).breaks;
                if breaks.is_empty() {
                    return false;
                }
                let mut prev = 0usize;
                for b in breaks {
                    if b > prev && b < w.len() && w.is_char_boundary(b) {
                        dest.push_str(&w[prev..b]);
                        dest.push('\u{00AD}');
                        prev = b;
                    }
                }
                dest.push_str(&w[prev..]);
                true
            })
            .unwrap_or(false);
            if !wrote {
                dest.push_str(w);
            }
        } else {
            dest.push_str(w);
        }
    };
    let mut word_start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_alphabetic() {
            if word_start.is_none() {
                word_start = Some(idx);
            }
        } else {
            if let Some(start) = word_start.take() {
                flush_word(&text[start..idx], &mut out);
            }
            out.push(ch);
        }
    }
    if let Some(start) = word_start {
        flush_word(&text[start..], &mut out);
    }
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
             p[data-role=\"note\"] { font-style: italic; }
             #hero { color: #222222; }
             @media screen { q { font-style: italic; } }
             @media print { h1 { color: #ff0000; } }
             q::before { content: \"\\201C\"; }
             q::after { content: \"\\201D\"; }",
        );
        let section = ElemSnap {
            tag: "section".into(),
            ..Default::default()
        };
        let p_first = ElemSnap {
            tag: "p".into(),
            id: Some("hero".into()),
            classes: vec!["lead".into()],
            attrs: vec![("data-role".into(), "note".into())],
        };
        let p_second = ElemSnap {
            tag: "p".into(),
            ..Default::default()
        };
        let h1 = ElemSnap {
            tag: "h1".into(),
            ..Default::default()
        };

        let pairs =
            rules.matching_declaration_pairs(std::slice::from_ref(&section), None, &p_first, true);
        assert!(pairs.contains(&("font-weight", "bold")));
        assert!(pairs.contains(&("font-style", "italic")));
        assert!(pairs.contains(&("color", "#222222")));

        let decl_second = rules.matching_declarations(
            std::slice::from_ref(&section),
            Some(&p_first),
            &p_second,
            false,
        );
        assert!(decl_second.contains("text-indent:1.5em"));

        let decl_h1 = rules.matching_declarations(std::slice::from_ref(&section), None, &h1, true);
        assert!(decl_h1.contains("font-size:24px"));
        assert!(!decl_h1.contains("#ff0000"));

        let q = ElemSnap {
            tag: "q".into(),
            ..Default::default()
        };
        let decl_q = rules.matching_declarations(&[section], None, &q, true);
        assert!(decl_q.contains("font-style:italic"));
        assert_eq!(
            rules
                .matching_pseudo_content(&[], None, &q, true, false)
                .as_deref(),
            Some("\u{201C}")
        );
        assert_eq!(
            rules
                .matching_pseudo_content(&[], None, &q, true, true)
                .as_deref(),
            Some("\u{201D}")
        );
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
