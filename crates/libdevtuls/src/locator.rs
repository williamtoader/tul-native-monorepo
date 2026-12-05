use serde::{Deserialize, Serialize};

use crate::protocol::{ElementInfo, TextInfo, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocatorQuery {
    ById {
        id: String,
    },
    ByRole {
        role: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default)]
        exact: bool,
    },
    ByLabel {
        label: String,
        #[serde(default)]
        exact: bool,
    },
    ByText {
        text: String,
        #[serde(default)]
        exact: bool,
    },
    ByPlaceholder {
        placeholder: String,
        #[serde(default)]
        exact: bool,
    },
    ByPath {
        path: Vec<String>,
    },
    Within {
        scope: Box<LocatorQuery>,
        inner: Box<LocatorQuery>,
    },
    FilterText {
        inner: Box<LocatorQuery>,
        text: String,
        #[serde(default)]
        exact: bool,
    },
    FilterVisible {
        inner: Box<LocatorQuery>,
    },
    Nth {
        inner: Box<LocatorQuery>,
        index: usize,
    },
    First {
        inner: Box<LocatorQuery>,
    },
    Last {
        inner: Box<LocatorQuery>,
    },
}

impl LocatorQuery {
    pub fn by_id(id: impl Into<String>) -> Self {
        Self::ById { id: id.into() }
    }

    pub fn by_role(role: impl Into<String>, name: Option<&str>, exact: bool) -> Self {
        Self::ByRole {
            role: role.into(),
            name: name.map(str::to_string),
            exact,
        }
    }

    pub fn by_label(label: impl Into<String>, exact: bool) -> Self {
        Self::ByLabel {
            label: label.into(),
            exact,
        }
    }

    pub fn by_text(text: impl Into<String>, exact: bool) -> Self {
        Self::ByText {
            text: text.into(),
            exact,
        }
    }

    pub fn by_placeholder(placeholder: impl Into<String>, exact: bool) -> Self {
        Self::ByPlaceholder {
            placeholder: placeholder.into(),
            exact,
        }
    }

    pub fn by_path(path: Vec<String>) -> Self {
        Self::ByPath { path }
    }

    pub fn within(self, scope: LocatorQuery) -> Self {
        Self::Within {
            scope: Box::new(scope),
            inner: Box::new(self),
        }
    }

    pub fn filter_text(self, text: impl Into<String>, exact: bool) -> Self {
        Self::FilterText {
            inner: Box::new(self),
            text: text.into(),
            exact,
        }
    }

    pub fn filter_visible(self) -> Self {
        Self::FilterVisible {
            inner: Box::new(self),
        }
    }

    pub fn nth(self, index: usize) -> Self {
        Self::Nth {
            inner: Box::new(self),
            index,
        }
    }

    pub fn first(self) -> Self {
        Self::First {
            inner: Box::new(self),
        }
    }

    pub fn last(self) -> Self {
        Self::Last {
            inner: Box::new(self),
        }
    }

    pub fn to_rust_code(&self) -> String {
        match self {
            Self::ById { id } => format!("page.get_by_id({id:?})"),
            Self::ByRole { role, name, exact } => match (name, exact) {
                (Some(n), true) => format!("page.get_by_role_exact({role:?}, Some({n:?}))"),
                (Some(n), false) => format!("page.get_by_role({role:?}, Some({n:?}))"),
                (None, _) => format!("page.get_by_role({role:?}, None)"),
            },
            Self::ByLabel { label, exact } => {
                if *exact {
                    format!("page.get_by_label_exact({label:?})")
                } else {
                    format!("page.get_by_label({label:?})")
                }
            }
            Self::ByText { text, exact } => {
                if *exact {
                    format!("page.get_by_text_exact({text:?})")
                } else {
                    format!("page.get_by_text({text:?})")
                }
            }
            Self::ByPlaceholder { placeholder, exact } => {
                if *exact {
                    format!("page.get_by_placeholder_exact({placeholder:?})")
                } else {
                    format!("page.get_by_placeholder({placeholder:?})")
                }
            }
            Self::ByPath { path } => {
                let items: Vec<String> = path.iter().map(|s| format!("{s:?}.into()")).collect();
                format!("page.locator(LocatorQuery::by_path(vec![{}]))", items.join(", "))
            }
            Self::Within { scope, inner } => {
                let scope_expr = scope.to_query_expr();
                format!("{}.within({scope_expr})", inner.to_rust_code())
            }
            Self::FilterText { inner, text, exact } => {
                format!("{}.filter_text({text:?}, {exact})", inner.to_rust_code())
            }
            Self::FilterVisible { inner } => {
                format!("{}.filter_visible()", inner.to_rust_code())
            }
            Self::Nth { inner, index } => format!("{}.nth({index})", inner.to_rust_code()),
            Self::First { inner } => format!("{}.first()", inner.to_rust_code()),
            Self::Last { inner } => format!("{}.last()", inner.to_rust_code()),
        }
    }

    pub fn to_query_expr(&self) -> String {
        match self {
            Self::ById { id } => format!("LocatorQuery::by_id({id:?})"),
            Self::ByRole { role, name, exact } => match name {
                Some(n) => format!("LocatorQuery::by_role({role:?}, Some({n:?}), {exact})"),
                None => format!("LocatorQuery::by_role({role:?}, None, {exact})"),
            },
            Self::ByLabel { label, exact } => format!("LocatorQuery::by_label({label:?}, {exact})"),
            Self::ByText { text, exact } => format!("LocatorQuery::by_text({text:?}, {exact})"),
            Self::ByPlaceholder { placeholder, exact } => {
                format!("LocatorQuery::by_placeholder({placeholder:?}, {exact})")
            }
            Self::ByPath { path } => {
                let items: Vec<String> = path.iter().map(|s| format!("{s:?}.into()")).collect();
                format!("LocatorQuery::by_path(vec![{}])", items.join(", "))
            }
            Self::Within { scope, inner } => {
                format!("{}.within({})", inner.to_query_expr(), scope.to_query_expr())
            }
            Self::FilterText { inner, text, exact } => {
                format!("{}.filter_text({text:?}, {exact})", inner.to_query_expr())
            }
            Self::FilterVisible { inner } => format!("{}.filter_visible()", inner.to_query_expr()),
            Self::Nth { inner, index } => format!("{}.nth({index})", inner.to_query_expr()),
            Self::First { inner } => format!("{}.first()", inner.to_query_expr()),
            Self::Last { inner } => format!("{}.last()", inner.to_query_expr()),
        }
    }
}

pub fn match_text(candidate: Option<&str>, needle: &str, exact: bool) -> bool {
    let Some(hay) = candidate else {
        return false;
    };
    if exact {
        hay == needle
    } else {
        hay.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
    }
}

fn synthetic_element_from_text(t: &TextInfo) -> ElementInfo {
    let id = t.path.last().cloned().unwrap_or_else(|| "text".to_string());
    ElementInfo {
        path: t.path.clone(),
        id,
        role: Some("StaticText".to_string()),
        label: Some(t.text.clone()),
        description: None,
        placeholder: None,
        value: None,
        text: Some(t.text.clone()),
        bounds: t.bounds,
        visible: t.visible,
        focused: None,
        disabled: None,
        checked: None,
        indeterminate: None,
        selected: None,
        expanded: None,
    }
}

pub fn evaluate_query(snapshot: &UiSnapshot, query: &LocatorQuery) -> Vec<ElementInfo> {
    match query {
        LocatorQuery::ById { id } => snapshot
            .elements
            .iter()
            .filter(|el| el.id == *id)
            .cloned()
            .collect(),
        LocatorQuery::ByRole { role, name, exact } => snapshot
            .elements
            .iter()
            .filter(|el| {
                el.role
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(role))
            })
            .filter(|el| match name {
                None => true,
                Some(n) => {
                    match_text(el.label.as_deref(), n, *exact)
                        || match_text(el.text.as_deref(), n, *exact)
                }
            })
            .cloned()
            .collect(),
        LocatorQuery::ByLabel { label, exact } => snapshot
            .elements
            .iter()
            .filter(|el| match_text(el.label.as_deref(), label, *exact))
            .cloned()
            .collect(),
        LocatorQuery::ByPlaceholder { placeholder, exact } => snapshot
            .elements
            .iter()
            .filter(|el| match_text(el.placeholder.as_deref(), placeholder, *exact))
            .cloned()
            .collect(),
        LocatorQuery::ByText { text, exact } => {
            let direct: Vec<ElementInfo> = snapshot
                .elements
                .iter()
                .filter(|el| {
                    match_text(el.text.as_deref(), text, *exact)
                        || match_text(el.label.as_deref(), text, *exact)
                })
                .cloned()
                .collect();
            if !direct.is_empty() {
                return direct;
            }
            snapshot
                .texts
                .iter()
                .filter(|t| match_text(Some(t.text.as_str()), text, *exact))
                .map(synthetic_element_from_text)
                .collect()
        }
        LocatorQuery::ByPath { path } => snapshot
            .elements
            .iter()
            .filter(|el| el.path == *path)
            .cloned()
            .collect(),
        LocatorQuery::Within { scope, inner } => {
            let scopes = evaluate_query(snapshot, scope);
            if scopes.is_empty() {
                return Vec::new();
            }
            let candidates = evaluate_query(snapshot, inner);
            candidates
                .into_iter()
                .filter(|cand| {
                    scopes.iter().any(|s| {
                        cand.path.len() >= s.path.len() && cand.path.starts_with(&s.path)
                    })
                })
                .collect()
        }
        LocatorQuery::FilterText { inner, text, exact } => evaluate_query(snapshot, inner)
            .into_iter()
            .filter(|el| {
                match_text(el.text.as_deref(), text, *exact)
                    || match_text(el.label.as_deref(), text, *exact)
                    || match_text(el.value.as_deref(), text, *exact)
            })
            .collect(),
        LocatorQuery::FilterVisible { inner } => evaluate_query(snapshot, inner)
            .into_iter()
            .filter(|el| el.visible)
            .collect(),
        LocatorQuery::Nth { inner, index } => evaluate_query(snapshot, inner)
            .into_iter()
            .nth(*index)
            .into_iter()
            .collect(),
        LocatorQuery::First { inner } => evaluate_query(snapshot, inner)
            .into_iter()
            .next()
            .into_iter()
            .collect(),
        LocatorQuery::Last { inner } => evaluate_query(snapshot, inner)
            .into_iter()
            .last()
            .into_iter()
            .collect(),
    }
}

fn is_synthetic_id(id: &str) -> bool {
    id.starts_with("view:") || (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
}

fn resolves_uniquely_to(snapshot: &UiSnapshot, query: &LocatorQuery, target: &ElementInfo) -> bool {
    let matches = evaluate_query(snapshot, query);
    matches.len() == 1 && matches[0].path == target.path
}

pub fn suggest_for_element(el: &ElementInfo, snapshot: &UiSnapshot) -> LocatorQuery {
    let name_candidate = el
        .label
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| el.text.as_deref().filter(|s| !s.is_empty()));

    if let (Some(role), Some(name)) = (el.role.as_deref(), name_candidate) {
        let q = LocatorQuery::by_role(role, Some(name), true);
        if resolves_uniquely_to(snapshot, &q, el) {
            return q;
        }
    }

    if let Some(label) = el.label.as_deref().filter(|s| !s.is_empty()) {
        let q = LocatorQuery::by_label(label, true);
        if resolves_uniquely_to(snapshot, &q, el) {
            return q;
        }
    }

    if let Some(placeholder) = el.placeholder.as_deref().filter(|s| !s.is_empty()) {
        let q = LocatorQuery::by_placeholder(placeholder, true);
        if resolves_uniquely_to(snapshot, &q, el) {
            return q;
        }
    }

    if !el.id.is_empty() && !is_synthetic_id(&el.id) {
        let q = LocatorQuery::by_id(el.id.clone());
        let matches = evaluate_query(snapshot, &q);
        if matches.len() == 1 && matches[0].path == el.path {
            return q;
        }
    }

    if let Some(text) = el.text.as_deref().filter(|s| !s.is_empty()) {
        let q = LocatorQuery::by_text(text, true);
        if resolves_uniquely_to(snapshot, &q, el) {
            return q;
        }
    }

    if !el.id.is_empty() && !is_synthetic_id(&el.id) {
        let base = LocatorQuery::by_id(el.id.clone());
        let matches = evaluate_query(snapshot, &base);
        if let Some(idx) = matches.iter().position(|m| m.path == el.path) {
            return if matches.len() == 1 {
                base
            } else {
                base.nth(idx)
            };
        }
    }

    LocatorQuery::by_path(el.path.clone())
}

pub fn hit_test_element(snapshot: &UiSnapshot, x: f32, y: f32) -> Option<ElementInfo> {
    let mut best: Option<&ElementInfo> = None;
    for el in &snapshot.elements {
        if !el.visible || !el.bounds.contains(x, y) {
            continue;
        }
        let replace = match best {
            None => true,
            Some(cur) => {
                let area = el.bounds.area();
                let cur_area = cur.bounds.area();
                area < cur_area
                    || ((area - cur_area).abs() < 0.5 && el.path.len() > cur.path.len())
            }
        };
        if replace {
            best = Some(el);
        }
    }
    best.cloned()
}
