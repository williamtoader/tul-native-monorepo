use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::parser::{Combinator, PseudoClass, Selector, SimpleSelector, StyleSheet};
use crate::types::{
    Align, Color, ComputedStyle, Declaration, DisplayMode, FlexDir, Justify, Length, PseudoState,
};

#[derive(Clone, Debug)]
pub struct StyleNodeRef<'a> {
    pub element_type: &'a str,
    pub id: Option<&'a str>,
    pub classes: &'a [&'a str],
    pub pseudo: PseudoState,
}

impl<'a> StyleNodeRef<'a> {
    pub fn new(element_type: &'a str) -> Self {
        Self {
            element_type,
            id: None,
            classes: &[],
            pseudo: PseudoState::default(),
        }
    }

    pub fn with_id(mut self, id: &'a str) -> Self {
        self.id = Some(id);
        self
    }

    pub fn with_classes(mut self, classes: &'a [&'a str]) -> Self {
        self.classes = classes;
        self
    }

    pub fn with_pseudo(mut self, pseudo: PseudoState) -> Self {
        self.pseudo = pseudo;
        self
    }
}

fn matches_simple(sel: &SimpleSelector, node: &StyleNodeRef<'_>) -> bool {
    if sel.universal {
        return true;
    }
    if let Some(ref ty) = sel.element_type
        && !node.element_type.eq_ignore_ascii_case(ty)
    {
        return false;
    }
    if let Some(ref id) = sel.id
        && node.id != Some(id.as_str())
    {
        return false;
    }
    for cls in &sel.classes {
        if !node.classes.iter().any(|c| c == cls) {
            return false;
        }
    }
    for pseudo in &sel.pseudos {
        let ok = match pseudo {
            PseudoClass::Hover => node.pseudo.hover,
            PseudoClass::Active => node.pseudo.active,
            PseudoClass::Focus => node.pseudo.focus,
            PseudoClass::Disabled => node.pseudo.disabled,
            PseudoClass::Selected => node.pseudo.selected,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn matches_selector(sel: &Selector, ancestors: &[StyleNodeRef<'_>], node: &StyleNodeRef<'_>) -> bool {
    let Some((_, subject)) = sel.parts.last() else {
        return false;
    };
    if !matches_simple(subject, node) {
        return false;
    }
    if sel.parts.len() == 1 {
        return true;
    }

    let mut anc_idx = ancestors.len();
    // Walk backward from the second-to-last part
    for idx in (0..sel.parts.len() - 1).rev() {
        let (_, ref part_sel) = sel.parts[idx];
        let combinator = sel.parts[idx + 1].0.unwrap_or(Combinator::Descendant);
        match combinator {
            Combinator::Child => {
                if anc_idx == 0 {
                    return false;
                }
                anc_idx -= 1;
                if !matches_simple(part_sel, &ancestors[anc_idx]) {
                    return false;
                }
            }
            Combinator::Descendant => {
                let mut found = false;
                while anc_idx > 0 {
                    anc_idx -= 1;
                    if matches_simple(part_sel, &ancestors[anc_idx]) {
                        found = true;
                        break;
                    }
                }
                if !found {
                    return false;
                }
            }
        }
    }
    true
}

fn resolve_var_expr(raw: &str, vars: &BTreeMap<String, String>, depth: u8) -> String {
    if depth >= 16 {
        return raw.trim().to_string();
    }
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix("var(").and_then(|s| s.strip_suffix(')')) {
        let (name_part, fallback) = match inner.split_once(',') {
            Some((n, fb)) => (n.trim(), Some(fb.trim())),
            None => (inner.trim(), None),
        };
        if let Some(val) = vars.get(name_part) {
            return resolve_var_expr(val, vars, depth + 1);
        }
        if let Some(fb) = fallback {
            return resolve_var_expr(fb, vars, depth + 1);
        }
    }
    trimmed.to_string()
}

fn parse_px(val: &str) -> Option<f32> {
    let v = val.trim().strip_suffix("px").unwrap_or(val.trim()).trim();
    v.parse::<f32>().ok().filter(|n| n.is_finite())
}

fn parse_length(val: &str) -> Option<Length> {
    let trimmed = val.trim();
    if let Some(pct) = trimmed.strip_suffix('%') {
        return pct
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Length::Percent);
    }
    parse_px(trimmed).map(Length::Px)
}

fn apply_declaration(style: &mut ComputedStyle, prop: &str, resolved: &str) {
    match prop {
        "background" | "background-color" | "bg" => {
            if let Ok(c) = Color::from_hex(resolved) {
                style.background = Some(c);
            }
        }
        "color" => {
            if let Ok(c) = Color::from_hex(resolved) {
                style.color = Some(c);
            }
        }
        "border-color" => {
            if let Ok(c) = Color::from_hex(resolved) {
                style.border_color = Some(c);
            }
        }
        "border-width" => {
            if let Some(v) = parse_px(resolved) {
                style.border_width = Some(v);
            }
        }
        "border-radius" | "rounded" => {
            if let Some(v) = parse_px(resolved) {
                style.border_radius = Some(v);
            }
        }
        "padding" | "p" => {
            if let Some(v) = parse_px(resolved) {
                style.padding = Some(v);
            }
        }
        "padding-x" | "px" => {
            if let Some(v) = parse_px(resolved) {
                style.padding_x = Some(v);
            }
        }
        "padding-y" | "py" => {
            if let Some(v) = parse_px(resolved) {
                style.padding_y = Some(v);
            }
        }
        "gap" => {
            if let Some(v) = parse_px(resolved) {
                style.gap = Some(v);
            }
        }
        "width" | "w" => {
            if let Some(l) = parse_length(resolved) {
                style.width = Some(l);
            }
        }
        "height" | "h" => {
            if let Some(l) = parse_length(resolved) {
                style.height = Some(l);
            }
        }
        "min-width" | "min-w" => {
            if let Some(l) = parse_length(resolved) {
                style.min_width = Some(l);
            }
        }
        "min-height" | "min-h" => {
            if let Some(l) = parse_length(resolved) {
                style.min_height = Some(l);
            }
        }
        "font-size" => {
            if let Some(v) = parse_px(resolved) {
                style.font_size = Some(v);
            }
        }
        "font-weight" => {
            let weight = match resolved.to_ascii_lowercase().as_str() {
                "normal" => Some(400),
                "medium" => Some(500),
                "semibold" => Some(600),
                "bold" => Some(700),
                other => other.parse::<u16>().ok(),
            };
            if let Some(w) = weight {
                style.font_weight = Some(w);
            }
        }
        "opacity" => {
            if let Ok(op) = resolved.parse::<f32>()
                && op.is_finite()
            {
                style.opacity = Some(op.clamp(0.0, 1.0));
            }
        }
        "display" => match resolved.to_ascii_lowercase().as_str() {
            "flex" => style.display = Some(DisplayMode::Flex),
            "none" => style.display = Some(DisplayMode::None),
            _ => {}
        },
        "flex-direction" => match resolved.to_ascii_lowercase().as_str() {
            "row" => style.flex_direction = Some(FlexDir::Row),
            "column" | "col" => style.flex_direction = Some(FlexDir::Column),
            _ => {}
        },
        "align-items" => match resolved.to_ascii_lowercase().as_str() {
            "start" | "flex-start" => style.align_items = Some(Align::Start),
            "center" => style.align_items = Some(Align::Center),
            "end" | "flex-end" => style.align_items = Some(Align::End),
            "stretch" => style.align_items = Some(Align::Stretch),
            _ => {}
        },
        "justify-content" => match resolved.to_ascii_lowercase().as_str() {
            "start" | "flex-start" => style.justify_content = Some(Justify::Start),
            "center" => style.justify_content = Some(Justify::Center),
            "end" | "flex-end" => style.justify_content = Some(Justify::End),
            "space-between" | "between" => style.justify_content = Some(Justify::Between),
            _ => {}
        },
        _ => {}
    }
}

#[derive(Default)]
pub struct StyleEngine {
    sheets: Vec<StyleSheet>,
    root_vars: BTreeMap<String, String>,
    epoch: u64,
    cache: HashMap<u64, Arc<ComputedStyle>>,
    cache_hits: u64,
    cache_misses: u64,
}

impl StyleEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn cache_stats(&self) -> (u64, u64) {
        (self.cache_hits, self.cache_misses)
    }

    fn bump_epoch(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.cache.clear();
    }

    pub fn add_stylesheet(&mut self, sheet: StyleSheet) {
        self.sheets.push(sheet);
        self.bump_epoch();
    }

    pub fn replace_stylesheets(&mut self, sheets: Vec<StyleSheet>) {
        self.sheets = sheets;
        self.bump_epoch();
    }

    pub fn set_var(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.root_vars.insert(name.into(), value.into());
        self.bump_epoch();
    }

    pub fn set_vars(&mut self, vars: BTreeMap<String, String>) {
        self.root_vars = vars;
        self.bump_epoch();
    }

    fn cache_key(
        &self,
        ancestors: &[StyleNodeRef<'_>],
        node: &StyleNodeRef<'_>,
        parent_inherited_hash: u64,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.epoch.hash(&mut h);
        parent_inherited_hash.hash(&mut h);
        for a in ancestors {
            a.element_type.hash(&mut h);
            a.id.hash(&mut h);
            a.classes.hash(&mut h);
            a.pseudo.bits().hash(&mut h);
        }
        node.element_type.hash(&mut h);
        node.id.hash(&mut h);
        node.classes.hash(&mut h);
        node.pseudo.bits().hash(&mut h);
        h.finish()
    }

    pub fn resolve(
        &mut self,
        ancestors: &[StyleNodeRef<'_>],
        node: &StyleNodeRef<'_>,
        parent: Option<&ComputedStyle>,
    ) -> Arc<ComputedStyle> {
        let parent_hash = parent.map_or(0, ComputedStyle::inherited_hash);
        let key = self.cache_key(ancestors, node, parent_hash);
        if let Some(hit) = self.cache.get(&key) {
            self.cache_hits += 1;
            return Arc::clone(hit);
        }
        self.cache_misses += 1;

        let mut style = ComputedStyle::default();
        if let Some(p) = parent {
            style.color = p.color;
            style.font_size = p.font_size;
            style.font_weight = p.font_weight;
            style.vars = p.vars.clone();
        } else {
            style.vars = self.root_vars.clone();
        }

        // Collect matching declarations with full cascade priority:
        // (important, spec.0, spec.1, spec.2, source_order)
        let mut matched: Vec<((bool, u32, u32, u32, usize), &Declaration)> = Vec::new();
        let mut order = 0usize;
        for sheet in &self.sheets {
            for rule in &sheet.rules {
                let mut best_spec: Option<(u32, u32, u32)> = None;
                for sel in &rule.selectors {
                    if matches_selector(sel, ancestors, node) {
                        let spec = sel.specificity();
                        if best_spec.is_none_or(|b| spec > b) {
                            best_spec = Some(spec);
                        }
                    }
                }
                if let Some(spec) = best_spec {
                    for decl in &rule.declarations {
                        matched.push(((decl.important, spec.0, spec.1, spec.2, order), decl));
                        order += 1;
                    }
                }
            }
        }
        matched.sort_by_key(|(prio, _)| *prio);

        // Pass 1: apply custom variables in cascade order
        for (_, decl) in &matched {
            if decl.property.starts_with("--") {
                style
                    .vars
                    .insert(decl.property.clone(), decl.value.clone());
            }
        }

        // Pass 2: resolve var(...) and apply visual/layout properties
        for (_, decl) in &matched {
            if !decl.property.starts_with("--") {
                let resolved = resolve_var_expr(&decl.value, &style.vars, 0);
                apply_declaration(&mut style, &decl.property, &resolved);
            }
        }

        let arc = Arc::new(style);
        self.cache.insert(key, Arc::clone(&arc));
        arc
    }
}
