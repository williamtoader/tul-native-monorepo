use std::collections::{HashMap, HashSet};

use lsp_types::{
    CompletionItem, InsertTextFormat, CompletionItemKind, CompletionTextEdit,
    Documentation, MarkupContent, MarkupKind, Position, Range, TextEdit,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionQueryContext {
    pub word_start_offset: usize,
    pub word_start_pos: Position,
    pub cursor_pos: Position,
    pub prefix: String,
    pub member_op: Option<&'static str>,
    pub receiver: Option<String>,
}

fn clamp_char_boundary(s: &str, mut offset: usize) -> usize {
    if offset >= s.len() {
        return s.len();
    }
    while offset > 0 && !s.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

pub fn offset_to_editor_position(source: &str, offset: usize) -> Position {
    let clamped = clamp_char_boundary(source, offset);
    let prefix = &source[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |idx| idx + 1);
    // LSP positions default to UTF-16 code units (surrogate pairs count as 2).
    let character = prefix[line_start..].encode_utf16().count() as u32;
    Position::new(line, character)
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn extract_receiver_before_op(before_op: &str) -> Option<String> {
    let mut trimmed = before_op.trim_end();
    if trimmed.ends_with(')') {
        let mut depth = 0usize;
        let mut match_open = None;
        for (idx, ch) in trimmed.char_indices().rev() {
            match ch {
                ')' => depth += 1,
                '(' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        match_open = Some(idx);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(open_idx) = match_open {
            trimmed = trimmed[..open_idx].trim_end();
        }
    }
    let start = trimmed
        .char_indices()
        .rev()
        .take_while(|(_, ch)| is_ident_char(*ch))
        .last()
        .map(|(idx, _)| idx)?;
    let ident = &trimmed[start..];
    if ident.is_empty() {
        None
    } else {
        Some(ident.to_string())
    }
}

pub fn analyze_completion_context(source: &str, offset: usize) -> CompletionQueryContext {
    let cursor_offset = clamp_char_boundary(source, offset);
    let before = &source[..cursor_offset];

    let word_start_offset = before
        .char_indices()
        .rev()
        .take_while(|(_, ch)| is_ident_char(*ch))
        .last()
        .map(|(idx, _)| idx)
        .unwrap_or(cursor_offset);

    let prefix = before[word_start_offset..].to_string();
    let before_word = &before[..word_start_offset];

    let (member_op, receiver) = if let Some(rest) = before_word.strip_suffix("::") {
        (Some("::"), extract_receiver_before_op(rest))
    } else if let Some(rest) = before_word.strip_suffix('.') {
        (Some("."), extract_receiver_before_op(rest))
    } else {
        (None, None)
    };

    CompletionQueryContext {
        word_start_offset,
        word_start_pos: offset_to_editor_position(source, word_start_offset),
        cursor_pos: offset_to_editor_position(source, cursor_offset),
        prefix,
        member_op,
        receiver,
    }
}

pub fn strip_snippet_placeholders(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '{' {
                let mut j = i + 2;
                let mut depth = 1usize;
                let mut colon_pos = None;
                while j < chars.len() && depth > 0 {
                    match chars[j] {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        ':' if depth == 1 && colon_pos.is_none() => {
                            colon_pos = Some(j);
                        }
                        _ => {}
                    }
                    j += 1;
                }
                if depth == 0 {
                    if let Some(c) = colon_pos {
                        let inner: String = chars[c + 1..j].iter().collect();
                        out.push_str(&strip_snippet_placeholders(&inner));
                    }
                    i = j + 1;
                    continue;
                }
            } else if chars[i + 1].is_ascii_digit() {
                i += 2;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn normalize_lsp_item(
    mut item: CompletionItem,
    ctx: &CompletionQueryContext,
) -> CompletionItem {
    let is_snippet = item.insert_text_format == Some(InsertTextFormat::SNIPPET);
    match &mut item.text_edit {
        Some(CompletionTextEdit::Edit(edit)) => {
            if is_snippet || edit.new_text.contains("$0") || edit.new_text.contains("${") {
                edit.new_text = strip_snippet_placeholders(&edit.new_text);
            }
        }
        Some(CompletionTextEdit::InsertAndReplace(edit)) => {
            if is_snippet || edit.new_text.contains("$0") || edit.new_text.contains("${") {
                edit.new_text = strip_snippet_placeholders(&edit.new_text);
            }
        }
        None => {
            let raw = item.insert_text.as_deref().unwrap_or(&item.label);
            let cleaned = if is_snippet || raw.contains("$0") || raw.contains("${") {
                strip_snippet_placeholders(raw)
            } else {
                raw.to_string()
            };
            item.text_edit = Some(CompletionTextEdit::Edit(TextEdit {
                range: Range {
                    start: ctx.word_start_pos,
                    end: ctx.cursor_pos,
                },
                new_text: cleaned,
            }));
        }
    }
    item.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT);
    item
}

fn make_item(
    label: &str,
    insert_text: Option<&str>,
    kind: CompletionItemKind,
    detail: &str,
    doc: &str,
    ctx: &CompletionQueryContext,
) -> CompletionItem {
    let new_text = insert_text.unwrap_or(label).to_string();
    CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: Some(detail.to_string()),
        documentation: (!doc.is_empty()).then(|| {
            Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: doc.to_string(),
            })
        }),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range: Range {
                start: ctx.word_start_pos,
                end: ctx.cursor_pos,
            },
            new_text,
        })),
        ..Default::default()
    }
}

pub fn extract_buffer_words(
    source: &str,
    cursor_offset: usize,
    current_prefix: &str,
) -> Vec<String> {
    const MAX_SCAN_BYTES: usize = 256 * 1024;
    let clamped = clamp_char_boundary(source, cursor_offset);
    let half = MAX_SCAN_BYTES / 2;
    let win_start = clamp_char_boundary(source, clamped.saturating_sub(half));
    let win_end = clamp_char_boundary(source, (clamped + half).min(source.len()));

    let active_word_start = source[..clamped]
        .char_indices()
        .rev()
        .take_while(|(_, ch)| is_ident_char(*ch))
        .last()
        .map(|(idx, _)| idx)
        .unwrap_or(clamped);

    let slice = &source[win_start..win_end];
    let bytes = slice.as_bytes();
    let mut best_distance: HashMap<String, usize> = HashMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'_' {
            let token_start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let abs_start = win_start + token_start;
            let abs_end = win_start + i;
            if abs_start == active_word_start && abs_end >= clamped {
                continue;
            }
            let token = &slice[token_start..i];
            if token.len() < 2 || token == current_prefix {
                continue;
            }
            let dist = abs_start.abs_diff(clamped);
            best_distance
                .entry(token.to_string())
                .and_modify(|prev| {
                    if dist < *prev {
                        *prev = dist;
                    }
                })
                .or_insert(dist);
        } else {
            i += 1;
        }
    }

    let mut entries: Vec<(String, usize)> = best_distance.into_iter().collect();
    entries.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    entries.truncate(400);
    entries.into_iter().map(|(w, _)| w).collect()
}

pub fn local_language_completions(lang: &str, ctx: &CompletionQueryContext) -> Vec<CompletionItem> {
    use CompletionItemKind as K;
    let mut out = Vec::new();
    let receiver = ctx.receiver.as_deref();

    match lang {
        "rust" => {
            if ctx.member_op == Some(".") {
                if matches!(receiver, Some("cx")) {
                    for (label, insert, detail, doc) in [
                        ("notify", "notify()", "Context", "Trigger view re-render for observers."),
                        ("new", "new(|cx| )", "AppContext", "Construct a new GPUI entity."),
                        ("update", "update(cx, |this, cx| )", "Entity", "Mutate an entity inside GPUI context."),
                        ("read", "read(cx)", "Entity", "Read an immutable reference to an entity."),
                        ("spawn", "spawn(async move |weak, cx| )", "Context", "Spawn async task scoped to entity."),
                        ("listener", "listener(|this, ev, window, cx| )", "Context", "Bind event handler to current view."),
                        ("observe", "observe(&entity, |this, _e, cx| )", "Context", "Subscribe to notify updates on an entity."),
                        ("subscribe", "subscribe(&entity, |this, _e, ev, cx| )", "Context", "Subscribe to typed events from an entity."),
                        ("entity", "entity()", "Context", "Return strong handle to current entity."),
                        ("weak_entity", "weak_entity()", "Context", "Return weak handle to current entity."),
                        ("background_executor", "background_executor()", "App", "Access GPUI background thread pool."),
                    ] {
                        out.push(make_item(label, Some(insert), K::METHOD, detail, doc, ctx));
                    }
                } else if matches!(receiver, Some("div")) {
                    for (label, insert, detail) in [
                        ("flex", "flex()", "Div"),
                        ("flex_col", "flex_col()", "Div"),
                        ("flex_row", "flex_row()", "Div"),
                        ("flex_1", "flex_1()", "Div"),
                        ("flex_none", "flex_none()", "Div"),
                        ("flex_wrap", "flex_wrap()", "Div"),
                        ("items_center", "items_center()", "Div"),
                        ("justify_between", "justify_between()", "Div"),
                        ("gap", "gap(px(6.0))", "Div"),
                        ("px", "px(px(8.0))", "Div"),
                        ("py", "py(px(6.0))", "Div"),
                        ("p", "p(px(8.0))", "Div"),
                        ("bg", "bg(theme.bg_panel)", "Div"),
                        ("text_color", "text_color(theme.text_primary)", "Div"),
                        ("text_size", "text_size(px(12.0))", "Div"),
                        ("border_1", "border_1()", "Div"),
                        ("border_color", "border_color(theme.border)", "Div"),
                        ("rounded", "rounded(px(6.0))", "Div"),
                        ("overflow_y_scroll", "overflow_y_scroll()", "Div"),
                        ("overflow_x_hidden", "overflow_x_hidden()", "Div"),
                        ("w_full", "w_full()", "Div"),
                        ("h_full", "h_full()", "Div"),
                        ("size_full", "size_full()", "Div"),
                        ("min_w_0", "min_w_0()", "Div"),
                        ("min_h_0", "min_h_0()", "Div"),
                        ("child", "child()", "Div"),
                        ("children", "children()", "Div"),
                        ("id", "id(\"\")", "Div"),
                        ("on_click", "on_click(move |_, _, cx| )", "Div"),
                    ] {
                        out.push(make_item(label, Some(insert), K::METHOD, detail, "", ctx));
                    }
                }
                for (label, insert, detail) in [
                    ("clone", "clone()", "Clone"),
                    ("into", "into()", "Into"),
                    ("unwrap_or_default", "unwrap_or_default()", "Option / Result"),
                    ("unwrap_or_else", "unwrap_or_else(|| )", "Option / Result"),
                    ("unwrap_or", "unwrap_or()", "Option / Result"),
                    ("expect", "expect(\"\")", "Option / Result"),
                    ("map", "map(|x| )", "Iterator / Option / Result"),
                    ("and_then", "and_then(|x| )", "Option / Result"),
                    ("ok_or_else", "ok_or_else(|| )", "Option"),
                    ("filter", "filter(|x| )", "Iterator"),
                    ("iter", "iter()", "Collection"),
                    ("iter_mut", "iter_mut()", "Collection"),
                    ("into_iter", "into_iter()", "IntoIterator"),
                    ("collect", "collect()", "Iterator"),
                    ("push", "push()", "Vec / String"),
                    ("pop", "pop()", "Vec / String"),
                    ("len", "len()", "usize"),
                    ("is_empty", "is_empty()", "bool"),
                    ("contains", "contains()", "bool"),
                    ("starts_with", "starts_with()", "bool"),
                    ("ends_with", "ends_with()", "bool"),
                    ("as_str", "as_str()", "&str"),
                    ("as_ref", "as_ref()", "&T"),
                    ("to_string", "to_string()", "String"),
                    ("to_owned", "to_owned()", "Owned"),
                    ("trim", "trim()", "&str"),
                    ("split", "split()", "Iterator"),
                    ("lines", "lines()", "Lines"),
                    ("enumerate", "enumerate()", "Iterator"),
                    ("find", "find(|x| )", "Iterator"),
                    ("any", "any(|x| )", "bool"),
                    ("all", "all(|x| )", "bool"),
                    ("sort_by", "sort_by(|a, b| )", "Slice"),
                    ("retain", "retain(|x| )", "Vec / Map"),
                    ("insert", "insert()", "Map / Set"),
                    ("remove", "remove()", "Collection"),
                    ("get", "get()", "Option<&V>"),
                    ("entry", "entry()", "Map Entry"),
                ] {
                    out.push(make_item(label, Some(insert), K::METHOD, detail, "", ctx));
                }
            } else if ctx.member_op == Some("::") {
                for (label, insert, kind, detail) in [
                    ("new", "new()", K::CONSTRUCTOR, "Constructor"),
                    ("default", "default()", K::FUNCTION, "Default::default()"),
                    ("from", "from()", K::FUNCTION, "From::from()"),
                    ("try_from", "try_from()", K::FUNCTION, "TryFrom::try_from()"),
                    ("with_capacity", "with_capacity()", K::FUNCTION, "Preallocated constructor"),
                    ("Arc", "Arc", K::STRUCT, "std::sync::Arc"),
                    ("Mutex", "Mutex", K::STRUCT, "std::sync::Mutex"),
                    ("HashMap", "HashMap", K::STRUCT, "std::collections::HashMap"),
                    ("HashSet", "HashSet", K::STRUCT, "std::collections::HashSet"),
                    ("BTreeMap", "BTreeMap", K::STRUCT, "std::collections::BTreeMap"),
                    ("PathBuf", "PathBuf", K::STRUCT, "std::path::PathBuf"),
                    ("Duration", "Duration", K::STRUCT, "std::time::Duration"),
                    ("Ordering", "Ordering", K::ENUM, "std::sync::atomic::Ordering"),
                ] {
                    out.push(make_item(label, Some(insert), kind, detail, "", ctx));
                }
            } else {
                for kw in [
                    "fn", "pub", "pub(crate)", "struct", "enum", "impl", "trait", "match", "if",
                    "if let", "else", "for", "while", "while let", "loop", "return", "let",
                    "let mut", "const", "static", "mod", "use", "where", "type", "async",
                    "await", "move", "ref", "mut", "self", "Self", "super", "crate", "unsafe",
                    "extern", "true", "false",
                ] {
                    out.push(make_item(kw, None, K::KEYWORD, "keyword", "", ctx));
                }
                for (label, insert, kind, detail) in [
                    ("println!", "println!(\"{}\")", K::SNIPPET, "macro"),
                    ("eprintln!", "eprintln!(\"{}\")", K::SNIPPET, "macro"),
                    ("format!", "format!(\"{}\")", K::SNIPPET, "macro"),
                    ("vec!", "vec![]", K::SNIPPET, "macro"),
                    ("anyhow!", "anyhow!(\"\")", K::SNIPPET, "macro"),
                    ("assert!", "assert!()", K::SNIPPET, "macro"),
                    ("assert_eq!", "assert_eq!()", K::SNIPPET, "macro"),
                    ("assert_ne!", "assert_ne!()", K::SNIPPET, "macro"),
                    ("matches!", "matches!()", K::SNIPPET, "macro"),
                    ("dbg!", "dbg!()", K::SNIPPET, "macro"),
                    ("todo!", "todo!()", K::SNIPPET, "macro"),
                    ("derive", "#[derive(Clone, Debug)]", K::SNIPPET, "attribute"),
                    ("test", "#[test]\nfn test_name() {\n    \n}", K::SNIPPET, "test function"),
                    ("Vec", "Vec", K::STRUCT, "std::vec::Vec"),
                    ("String", "String", K::STRUCT, "std::string::String"),
                    ("Option", "Option", K::ENUM, "std::option::Option"),
                    ("Result", "Result", K::ENUM, "std::result::Result"),
                    ("Some", "Some()", K::ENUM_MEMBER, "Option::Some"),
                    ("None", "None", K::ENUM_MEMBER, "Option::None"),
                    ("Ok", "Ok()", K::ENUM_MEMBER, "Result::Ok"),
                    ("Err", "Err()", K::ENUM_MEMBER, "Result::Err"),
                    ("Box", "Box", K::STRUCT, "std::boxed::Box"),
                    ("Rc", "Rc", K::STRUCT, "std::rc::Rc"),
                    ("Arc", "Arc", K::STRUCT, "std::sync::Arc"),
                    ("Mutex", "Mutex", K::STRUCT, "std::sync::Mutex"),
                    ("HashMap", "HashMap", K::STRUCT, "std::collections::HashMap"),
                    ("HashSet", "HashSet", K::STRUCT, "std::collections::HashSet"),
                    ("BTreeMap", "BTreeMap", K::STRUCT, "std::collections::BTreeMap"),
                    ("Path", "Path", K::STRUCT, "std::path::Path"),
                    ("PathBuf", "PathBuf", K::STRUCT, "std::path::PathBuf"),
                    ("Duration", "Duration", K::STRUCT, "std::time::Duration"),
                    ("div", "div()", K::FUNCTION, "gpui::div"),
                    ("px", "px()", K::FUNCTION, "gpui::px"),
                    ("rgb", "rgb(0x)", K::FUNCTION, "gpui::rgb"),
                    ("rgba", "rgba(0x)", K::FUNCTION, "gpui::rgba"),
                    ("SharedString", "SharedString", K::STRUCT, "gpui::SharedString"),
                    ("Entity", "Entity", K::STRUCT, "gpui::Entity"),
                    ("Context", "Context", K::STRUCT, "gpui::Context"),
                    ("Window", "Window", K::STRUCT, "gpui::Window"),
                    ("App", "App", K::STRUCT, "gpui::App"),
                    ("Render", "Render", K::INTERFACE, "gpui::Render"),
                    ("IntoElement", "IntoElement", K::INTERFACE, "gpui::IntoElement"),
                ] {
                    out.push(make_item(label, Some(insert), kind, detail, "", ctx));
                }
            }
        }
        "typescript" | "tsx" | "javascript" => {
            if ctx.member_op == Some(".") {
                match receiver {
                    Some("page") => {
                        for (label, insert, detail, doc) in [
                            ("getById", "getById()", "(id: string) => Locator", "Locate GPUI element by `.id(...)`."),
                            ("getByRole", "getByRole()", "(role: string, name?: string) => Locator", "Locate element by ARIA role."),
                            ("getByText", "getByText()", "(text: string, exact?: boolean) => Locator", "Locate element containing visible text."),
                            ("getByLabel", "getByLabel()", "(label: string, exact?: boolean) => Locator", "Locate element by accessible label."),
                            ("getByPlaceholder", "getByPlaceholder()", "(placeholder: string, exact?: boolean) => Locator", "Locate input by placeholder."),
                            ("locator", "locator()", "(query: string) => Locator", "Create locator from query string."),
                            ("snapshot", "snapshot()", "() => Promise<UiSnapshot>", "Capture UI accessibility snapshot."),
                            ("screenshot", "screenshot()", "(name?: string) => Promise<string>", "Capture PNG screenshot."),
                            ("resize", "resize()", "(width: number, height: number) => Promise<void>", "Resize sandbox window."),
                            ("audit", "audit()", "() => Promise<AuditReport>", "Run geometry and overlap layout audit."),
                            ("listStates", "listStates()", "() => Promise<string[]>", "List registered DevTools states."),
                            ("getState", "getState()", "(name: string) => Promise<any>", "Read DevTools state JSON."),
                            ("invokeCommand", "invokeCommand()", "(name: string, args?: any) => Promise<any>", "Invoke registered app command."),
                            ("waitForTimeout", "waitForTimeout()", "(ms: number) => Promise<void>", "Sleep for `ms` milliseconds."),
                            ("focusInfo", "focusInfo()", "() => Promise<FocusInfo>", "Inspect current keyboard focus."),
                        ] {
                            out.push(make_item(label, Some(insert), K::METHOD, detail, doc, ctx));
                        }
                    }
                    Some("expect") => {
                        for (label, insert, detail, doc) in [
                            ("toBeVisible", "toBeVisible()", "() => Promise<void>", "Assert locator element is visible."),
                            ("toBeHidden", "toBeHidden()", "() => Promise<void>", "Assert locator element is hidden."),
                            ("toHaveText", "toHaveText()", "(text: string) => Promise<void>", "Assert exact text match."),
                            ("toContainText", "toContainText()", "(text: string) => Promise<void>", "Assert substring text match."),
                            ("toHaveValue", "toHaveValue()", "(value: string) => Promise<void>", "Assert input value matches."),
                            ("toBeEnabled", "toBeEnabled()", "() => Promise<void>", "Assert control is enabled."),
                            ("toBeDisabled", "toBeDisabled()", "() => Promise<void>", "Assert control is disabled."),
                            ("toBeChecked", "toBeChecked()", "() => Promise<void>", "Assert checkbox or switch is checked."),
                            ("toBeFocused", "toBeFocused()", "() => Promise<void>", "Assert element holds focus."),
                            ("toHaveCount", "toHaveCount()", "(count: number) => Promise<void>", "Assert exact match count."),
                            ("toEqual", "toEqual()", "(expected: any) => void", "Deep equality assertion."),
                            ("toBe", "toBe()", "(expected: any) => void", "Strict equality assertion."),
                            ("toContain", "toContain()", "(item: any) => void", "Assert collection or string containment."),
                            ("toBeTruthy", "toBeTruthy()", "() => void", "Assert truthy value."),
                            ("toBeFalsy", "toBeFalsy()", "() => void", "Assert falsy value."),
                        ] {
                            out.push(make_item(label, Some(insert), K::METHOD, detail, doc, ctx));
                        }
                    }
                    Some("test") => {
                        for (label, insert, detail) in [
                            ("describe", "describe(\"\", () => {})", "Test suite"),
                            ("beforeEach", "beforeEach(async ({ page }) => {})", "Suite hook"),
                            ("afterEach", "afterEach(async ({ page }) => {})", "Suite hook"),
                            ("skip", "skip(\"\", async ({ page }) => {})", "Skip test"),
                            ("only", "only(\"\", async ({ page }) => {})", "Focused test"),
                        ] {
                            out.push(make_item(label, Some(insert), K::METHOD, detail, "", ctx));
                        }
                    }
                    _ => {
                        for (label, insert, detail) in [
                            ("click", "click()", "() => Promise<void>"),
                            ("doubleClick", "doubleClick()", "() => Promise<void>"),
                            ("rightClick", "rightClick()", "() => Promise<void>"),
                            ("fill", "fill()", "(value: string) => Promise<void>"),
                            ("typeText", "typeText()", "(text: string) => Promise<void>"),
                            ("press", "press()", "(key: string) => Promise<void>"),
                            ("hover", "hover()", "() => Promise<void>"),
                            ("waitFor", "waitFor()", "(opts?) => Promise<void>"),
                            ("count", "count()", "() => Promise<number>"),
                            ("first", "first()", "() => Locator"),
                            ("last", "last()", "() => Locator"),
                            ("nth", "nth()", "(index: number) => Locator"),
                            ("filter", "filter()", "(opts) => Locator"),
                            ("within", "within()", "(parent: Locator) => Locator"),
                            ("textContent", "textContent()", "() => Promise<string>"),
                            ("isVisible", "isVisible()", "() => Promise<boolean>"),
                            ("isEnabled", "isEnabled()", "() => Promise<boolean>"),
                            ("boundingBox", "boundingBox()", "() => Promise<Rect>"),
                            ("map", "map((x) => )", "Array"),
                            ("forEach", "forEach((x) => )", "Array"),
                            ("includes", "includes()", "boolean"),
                            ("length", "length", "number"),
                            ("trim", "trim()", "string"),
                            ("split", "split()", "string[]"),
                            ("join", "join()", "string"),
                            ("push", "push()", "number"),
                        ] {
                            out.push(make_item(label, Some(insert), K::METHOD, detail, "", ctx));
                        }
                    }
                }
            } else {
                for (label, insert, kind, detail, doc) in [
                    ("page", "page", K::VARIABLE, "TulPage", "Active sandbox window controller."),
                    ("expect", "expect()", K::FUNCTION, "Expect", "Auto-waiting Playwright assertion."),
                    ("test", "test(\"name\", async ({ page }) => {\n  \n});", K::SNIPPET, "Test", "Define an E2E test case."),
                    ("console", "console", K::VARIABLE, "Console", "Stream output to Studio console."),
                    ("async", "async", K::KEYWORD, "keyword", ""),
                    ("await", "await ", K::KEYWORD, "keyword", ""),
                    ("const", "const ", K::KEYWORD, "keyword", ""),
                    ("let", "let ", K::KEYWORD, "keyword", ""),
                    ("function", "function ", K::KEYWORD, "keyword", ""),
                    ("return", "return ", K::KEYWORD, "keyword", ""),
                    ("interface", "interface ", K::KEYWORD, "keyword", ""),
                    ("type", "type ", K::KEYWORD, "keyword", ""),
                    ("export", "export ", K::KEYWORD, "keyword", ""),
                    ("import", "import ", K::KEYWORD, "keyword", ""),
                    ("from", "from ", K::KEYWORD, "keyword", ""),
                    ("if", "if () ", K::KEYWORD, "keyword", ""),
                    ("else", "else ", K::KEYWORD, "keyword", ""),
                    ("for", "for () ", K::KEYWORD, "keyword", ""),
                    ("while", "while () ", K::KEYWORD, "keyword", ""),
                    ("try", "try {} catch (err) {}", K::SNIPPET, "keyword", ""),
                    ("throw", "throw new Error()", K::KEYWORD, "keyword", ""),
                    ("new", "new ", K::KEYWORD, "keyword", ""),
                    ("class", "class ", K::KEYWORD, "keyword", ""),
                    ("true", "true", K::VALUE, "boolean", ""),
                    ("false", "false", K::VALUE, "boolean", ""),
                    ("null", "null", K::VALUE, "null", ""),
                    ("undefined", "undefined", K::VALUE, "undefined", ""),
                    ("Promise", "Promise", K::CLASS, "global", ""),
                    ("Array", "Array", K::CLASS, "global", ""),
                    ("Object", "Object", K::CLASS, "global", ""),
                    ("JSON", "JSON", K::MODULE, "global", ""),
                ] {
                    out.push(make_item(label, Some(insert), kind, detail, doc, ctx));
                }
            }
        }
        "json" => {
            for (label, insert, kind, detail) in [
                ("name", "\"name\": \"\"", K::PROPERTY, "TestScript field"),
                ("description", "\"description\": \"\"", K::PROPERTY, "TestScript field"),
                ("viewport", "\"viewport\": [1280, 800]", K::PROPERTY, "TestScript field"),
                ("steps", "\"steps\": []", K::PROPERTY, "TestScript steps"),
                ("click", "\"click\"", K::ENUM_MEMBER, "TestStep action"),
                ("fill", "\"fill\"", K::ENUM_MEMBER, "TestStep action"),
                ("type", "\"type\"", K::ENUM_MEMBER, "TestStep action"),
                ("press", "\"press\"", K::ENUM_MEMBER, "TestStep action"),
                ("waitFor", "\"waitFor\"", K::ENUM_MEMBER, "TestStep action"),
                ("assertVisible", "\"assertVisible\"", K::ENUM_MEMBER, "TestStep assertion"),
                ("assertText", "\"assertText\"", K::ENUM_MEMBER, "TestStep assertion"),
                ("assertValue", "\"assertValue\"", K::ENUM_MEMBER, "TestStep assertion"),
                ("byId", "\"byId\"", K::PROPERTY, "Locator query"),
                ("byRole", "\"byRole\"", K::PROPERTY, "Locator query"),
                ("byText", "\"byText\"", K::PROPERTY, "Locator query"),
                ("byLabel", "\"byLabel\"", K::PROPERTY, "Locator query"),
                ("byPlaceholder", "\"byPlaceholder\"", K::PROPERTY, "Locator query"),
                ("true", "true", K::VALUE, "boolean"),
                ("false", "false", K::VALUE, "boolean"),
                ("null", "null", K::VALUE, "null"),
            ] {
                out.push(make_item(label, Some(insert), kind, detail, "", ctx));
            }
        }
        "toml" => {
            for (label, insert, kind, detail) in [
                ("package", "[package]", K::PROPERTY, "Cargo manifest section"),
                ("dependencies", "[dependencies]", K::PROPERTY, "Cargo manifest section"),
                ("dev-dependencies", "[dev-dependencies]", K::PROPERTY, "Cargo manifest section"),
                ("workspace", "[workspace]", K::PROPERTY, "Cargo workspace section"),
                ("workspace.dependencies", "[workspace.dependencies]", K::PROPERTY, "Shared deps"),
                ("name", "name = \"\"", K::PROPERTY, "Package name"),
                ("version", "version = \"0.1.0\"", K::PROPERTY, "Package version"),
                ("edition", "edition = \"2024\"", K::PROPERTY, "Rust edition"),
                ("license", "license = \"MIT\"", K::PROPERTY, "SPDX license"),
                ("features", "features = []", K::PROPERTY, "Feature flags"),
                ("default-features", "default-features = false", K::PROPERTY, "Dependency option"),
                ("true", "true", K::VALUE, "boolean"),
                ("false", "false", K::VALUE, "boolean"),
            ] {
                out.push(make_item(label, Some(insert), kind, detail, "", ctx));
            }
        }
        "yaml" | "bash" | "css" | "html" | "markdown" => {
            for kw in match lang {
                "yaml" => &["true", "false", "null", "name", "steps", "run", "env", "with"][..],
                "bash" => &["if", "then", "else", "fi", "for", "do", "done", "case", "esac", "export", "echo", "local", "return"],
                "css" => &["display", "flex", "grid", "position", "color", "background", "border", "padding", "margin", "width", "height", "border-radius"],
                "html" => &["div", "span", "section", "header", "main", "footer", "button", "input", "label", "script", "style", "class", "id"],
                "markdown" => &["```rust", "```typescript", "```json", "```bash", "> [!NOTE]", "> [!TIP]", "> [!WARNING]"],
                _ => &[],
            } {
                out.push(make_item(kw, None, K::KEYWORD, lang, "", ctx));
            }
        }
        _ => {}
    }

    out
}

pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i32> {
    let q = query.trim();
    if q.is_empty() {
        return Some(0);
    }
    if candidate == q {
        return Some(5000);
    }
    if candidate.starts_with(q) {
        return Some(3500 - candidate.len().min(500) as i32);
    }
    let q_lower = q.to_ascii_lowercase();
    let c_lower = candidate.to_ascii_lowercase();
    if c_lower == q_lower {
        return Some(4500);
    }
    if c_lower.starts_with(&q_lower) {
        return Some(3000 - candidate.len().min(500) as i32);
    }
    if let Some(idx) = c_lower.find(&q_lower) {
        let is_boundary = idx == 0
            || matches!(
                candidate.as_bytes().get(idx.wrapping_sub(1)),
                Some(b'_' | b'-' | b'.' | b':' | b' ' | b'/')
            );
        let boundary_bonus = if is_boundary { 400 } else { 0 };
        return Some(1800 + boundary_bonus - (idx as i32 * 4) - candidate.len().min(200) as i32);
    }

    let q_chars: Vec<char> = q_lower.chars().collect();
    let c_chars: Vec<char> = candidate.chars().collect();
    let mut qi = 0usize;
    let mut score = 800i32;
    let mut last_match: Option<usize> = None;

    for (ci, &raw_ch) in c_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        let lc = raw_ch.to_ascii_lowercase();
        if lc == q_chars[qi] {
            if let Some(prev) = last_match {
                if ci == prev + 1 {
                    score += 35;
                } else {
                    score -= (ci - prev).min(20) as i32;
                }
            }
            if ci == 0
                || raw_ch.is_ascii_uppercase()
                || matches!(c_chars[ci - 1], '_' | '-' | '.' | ':' | ' ' | '/')
            {
                score += 45;
            }
            last_match = Some(ci);
            qi += 1;
        }
    }

    if qi == q_chars.len() {
        Some(score - candidate.len().min(200) as i32)
    } else {
        None
    }
}

pub fn build_merged_completions(
    lsp_items: Vec<CompletionItem>,
    lang: &str,
    source: &str,
    offset: usize,
    include_buffer_words: bool,
    invoked: bool,
) -> Vec<CompletionItem> {
    let ctx = analyze_completion_context(source, offset);
    if !invoked && ctx.prefix.is_empty() && ctx.member_op.is_none() {
        return Vec::new();
    }

    let mut best_by_key: HashMap<String, (i32, CompletionItem)> = HashMap::new();

    for raw in lsp_items {
        let item = normalize_lsp_item(raw, &ctx);
        insert_scored(&mut best_by_key, 10_000, &ctx.prefix, item);
    }

    for item in local_language_completions(lang, &ctx) {
        insert_scored(&mut best_by_key, 1_000, &ctx.prefix, item);
    }

    if include_buffer_words && ctx.member_op.is_none() {
        let seen_labels: HashSet<String> = best_by_key.keys().cloned().collect();
        for word in extract_buffer_words(source, offset, &ctx.prefix) {
            if seen_labels.contains(&word.to_ascii_lowercase()) {
                continue;
            }
            let item = make_item(&word, None, CompletionItemKind::TEXT, "buffer word", "", &ctx);
            insert_scored(&mut best_by_key, 0, &ctx.prefix, item);
        }
    }

    let mut ranked: Vec<(i32, CompletionItem)> = best_by_key.into_values().collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.label.len().cmp(&b.1.label.len()))
            .then_with(|| a.1.label.cmp(&b.1.label))
    });
    ranked.truncate(60);
    ranked.into_iter().map(|(_, item)| item).collect()
}

fn insert_scored(
    map: &mut HashMap<String, (i32, CompletionItem)>,
    tier_bonus: i32,
    prefix: &str,
    item: CompletionItem,
) {
    let target = item.filter_text.as_deref().unwrap_or(&item.label);
    let Some(match_score) = fuzzy_score(prefix, target) else {
        return;
    };
    let total_score = tier_bonus + match_score;
    let key = item.label.to_ascii_lowercase();
    match map.get_mut(&key) {
        Some(existing) => {
            if total_score > existing.0 {
                *existing = (total_score, item);
            }
        }
        None => {
            map.insert(key, (total_score, item));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_member_and_path_receivers() {
        let src = "let x = expect(submit_btn).toB";
        let ctx = analyze_completion_context(src, src.len());
        assert_eq!(ctx.prefix, "toB");
        assert_eq!(ctx.member_op, Some("."));
        assert_eq!(ctx.receiver.as_deref(), Some("expect"));
        assert_eq!(ctx.word_start_offset, src.len() - 3);

        let rs = "std::collections::Ha";
        let ctx2 = analyze_completion_context(rs, rs.len());
        assert_eq!(ctx2.prefix, "Ha");
        assert_eq!(ctx2.member_op, Some("::"));
        assert_eq!(ctx2.receiver.as_deref(), Some("collections"));

        let pg = "await page.get";
        let ctx3 = analyze_completion_context(pg, pg.len());
        assert_eq!(ctx3.prefix, "get");
        assert_eq!(ctx3.member_op, Some("."));
        assert_eq!(ctx3.receiver.as_deref(), Some("page"));
    }

    #[test]
    fn normalizes_lsp_items_without_deleting_dot_and_strips_snippets() {
        let src = "page.get";
        let ctx = analyze_completion_context(src, src.len());
        let raw = CompletionItem {
            label: "getById".into(),
            insert_text: Some("getById(${1:id})$0".into()),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            ..Default::default()
        };
        let norm = normalize_lsp_item(raw, &ctx);
        match norm.text_edit {
            Some(CompletionTextEdit::Edit(edit)) => {
                assert_eq!(edit.new_text, "getById(id)");
                assert_eq!(edit.range.start, Position::new(0, 5));
                assert_eq!(edit.range.end, Position::new(0, 8));
            }
            other => panic!("unexpected text_edit: {other:?}"),
        }
    }

    #[test]
    fn merges_lsp_language_and_buffer_words_across_languages() {
        let rs = "let my_custom_widget_alpha = 1;\nfn main() { my_cu";
        let items = build_merged_completions(Vec::new(), "rust", rs, rs.len(), true, false);
        assert!(items.iter().any(|i| i.label == "my_custom_widget_alpha"));

        let ts = "await page.get";
        let ts_items = build_merged_completions(Vec::new(), "typescript", ts, ts.len(), true, false);
        assert!(ts_items.iter().any(|i| i.label == "getById"));
        assert!(ts_items.iter().any(|i| i.label == "getByRole"));

        let exp = "await expect(btn).toBe";
        let exp_items = build_merged_completions(Vec::new(), "typescript", exp, exp.len(), true, false);
        assert!(exp_items.iter().any(|i| i.label == "toBeVisible"));

        let toml_src = "[dep";
        let toml_items = build_merged_completions(Vec::new(), "toml", toml_src, toml_src.len(), true, false);
        assert!(toml_items.iter().any(|i| i.label == "dependencies"));

        let lsp_only = vec![CompletionItem {
            label: "my_custom_widget_alpha".into(),
            detail: Some("LSP i32".into()),
            ..Default::default()
        }];
        let merged = build_merged_completions(lsp_only, "rust", rs, rs.len(), true, false);
        let match_item = merged
            .iter()
            .find(|i| i.label == "my_custom_widget_alpha")
            .unwrap();
        assert_eq!(match_item.detail.as_deref(), Some("LSP i32"));
    }

    #[test]
    fn offset_to_editor_position_counts_utf16_surrogate_pairs() {
        let src = "let a = \"🚀\"; x";
        let x_offset = src.rfind('x').unwrap();
        let pos = offset_to_editor_position(src, x_offset);
        assert_eq!(pos.line, 0);
        // "let a = \"" (9) + 🚀 (2 UTF-16 code units) + "\"; " (3) = 14
        assert_eq!(pos.character, 14);
    }
}
