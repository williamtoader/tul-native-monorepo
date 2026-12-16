use crate::types::Declaration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PseudoClass {
    Hover,
    Active,
    Focus,
    Disabled,
    Selected,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimpleSelector {
    pub element_type: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub pseudos: Vec<PseudoClass>,
    pub universal: bool,
}

impl SimpleSelector {
    pub fn specificity(&self) -> (u32, u32, u32) {
        let a = u32::from(self.id.is_some());
        let b = (self.classes.len() + self.pseudos.len()) as u32;
        let c = u32::from(self.element_type.is_some());
        (a, b, c)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    Descendant,
    Child,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selector {
    /// Sequence from left (outermost ancestor) to right (subject), paired with the
    /// combinator connecting the previous part to this part (`None` for index 0).
    pub parts: Vec<(Option<Combinator>, SimpleSelector)>,
}

impl Selector {
    pub fn specificity(&self) -> (u32, u32, u32) {
        self.parts.iter().fold((0, 0, 0), |acc, (_, part)| {
            let s = part.specificity();
            (acc.0 + s.0, acc.1 + s.1, acc.2 + s.2)
        })
    }

    pub fn subject(&self) -> Option<&SimpleSelector> {
        self.parts.last().map(|(_, s)| s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub declarations: Vec<Declaration>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleSheet {
    pub rules: Vec<Rule>,
}

fn strip_comments(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("*/") {
            rest = &after[end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn parse_simple_selector(token: &str) -> Result<SimpleSelector, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Empty simple selector".into());
    }
    if token == "*" {
        return Ok(SimpleSelector {
            universal: true,
            ..Default::default()
        });
    }

    let mut sel = SimpleSelector::default();
    let bytes = token.as_bytes();
    let mut i = 0usize;

    // Optional leading element type before first '.', '#', or ':'
    while i < bytes.len() && !matches!(bytes[i], b'.' | b'#' | b':') {
        i += 1;
    }
    if i > 0 {
        sel.element_type = Some(token[..i].to_ascii_lowercase());
    }

    while i < bytes.len() {
        let marker = bytes[i];
        i += 1;
        let start = i;
        while i < bytes.len() && !matches!(bytes[i], b'.' | b'#' | b':') {
            i += 1;
        }
        let name = &token[start..i];
        if name.is_empty() {
            return Err(format!("Malformed selector {token:?}"));
        }
        match marker {
            b'#' => sel.id = Some(name.to_string()),
            b'.' => sel.classes.push(name.to_string()),
            b':' => {
                let pseudo = match name.to_ascii_lowercase().as_str() {
                    "hover" => PseudoClass::Hover,
                    "active" => PseudoClass::Active,
                    "focus" => PseudoClass::Focus,
                    "disabled" => PseudoClass::Disabled,
                    "selected" => PseudoClass::Selected,
                    other => return Err(format!("Unsupported pseudo-class :{other}")),
                };
                sel.pseudos.push(pseudo);
            }
            _ => {}
        }
    }

    Ok(sel)
}

fn parse_selector(raw: &str) -> Result<Selector, String> {
    let normalized = raw.replace('>', " > ");
    let mut parts = Vec::new();
    let mut pending_comb: Option<Combinator> = None;

    for tok in normalized.split_whitespace() {
        if tok == ">" {
            if parts.is_empty() {
                return Err(format!("Unexpected leading '>' in selector {raw:?}"));
            }
            pending_comb = Some(Combinator::Child);
            continue;
        }
        let comb = if parts.is_empty() {
            None
        } else {
            Some(pending_comb.unwrap_or(Combinator::Descendant))
        };
        pending_comb = None;
        parts.push((comb, parse_simple_selector(tok)?));
    }

    if parts.is_empty() || pending_comb.is_some() {
        return Err(format!("Invalid selector {raw:?}"));
    }
    Ok(Selector { parts })
}

fn parse_declarations(body: &str) -> Result<Vec<Declaration>, String> {
    let mut decls = Vec::new();
    for item in body.split(';') {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((prop, val_raw)) = trimmed.split_once(':') else {
            return Err(format!("Invalid declaration {trimmed:?} (missing ':')"));
        };
        let prop = prop.trim();
        let val_trimmed = val_raw.trim();
        let (value, important) = if let Some(stripped) = val_trimmed.strip_suffix("!important") {
            (stripped.trim().to_string(), true)
        } else {
            (val_trimmed.to_string(), false)
        };
        decls.push(Declaration {
            property: if prop.starts_with("--") {
                prop.to_string()
            } else {
                prop.to_ascii_lowercase()
            },
            value,
            important,
        });
    }
    Ok(decls)
}

impl StyleSheet {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let clean = strip_comments(raw);
        let mut rules = Vec::new();
        let mut rest = clean.as_str();

        while let Some(open) = rest.find('{') {
            let sel_block = rest[..open].trim();
            let after_open = &rest[open + 1..];
            let Some(close) = after_open.find('}') else {
                return Err("Unclosed '{' in stylesheet".into());
            };
            let body = &after_open[..close];
            let mut selectors = Vec::new();
            for s in sel_block.split(',') {
                let s = s.trim();
                if !s.is_empty() {
                    selectors.push(parse_selector(s)?);
                }
            }
            if selectors.is_empty() {
                return Err("Rule has no selectors".into());
            }
            let declarations = parse_declarations(body)?;
            rules.push(Rule {
                selectors,
                declarations,
            });
            rest = &after_open[close + 1..];
        }

        if !rest.trim().is_empty() {
            return Err(format!("Trailing tokens outside rule block: {:?}", rest.trim()));
        }

        Ok(Self { rules })
    }
}
