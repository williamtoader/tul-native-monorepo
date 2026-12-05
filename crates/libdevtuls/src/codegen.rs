use crate::script::{AssertionKind, TestScript, TestStep};

fn sanitize_fn_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_underscore = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "recorded_sandbox_test".to_string()
    } else if trimmed.starts_with(|c: char| c.is_ascii_digit()) {
        format!("test_{trimmed}")
    } else {
        trimmed.to_string()
    }
}

pub fn generate_rust_test(script: &TestScript, binary_expr: &str) -> String {
    let fn_name = sanitize_fn_name(&script.name);
    let mut lines = Vec::new();
    lines.push("use tul_studio::{expect, LaunchConfig, LocatorQuery, SandboxSession};".to_string());
    lines.push(String::new());
    lines.push("#[test]".to_string());
    lines.push(format!("fn {fn_name}() -> Result<(), String> {{"));
    if let Some((w, h)) = script.viewport {
        lines.push(format!(
            "    let config = LaunchConfig::binary({binary_expr}).with_viewport({w:.1}, {h:.1});"
        ));
    } else {
        lines.push(format!("    let config = LaunchConfig::binary({binary_expr});"));
    }
    lines.push("    let session = SandboxSession::launch(config)?;".to_string());
    lines.push("    let page = session.page();".to_string());
    lines.push(String::new());

    for step in &script.steps {
        match step {
            TestStep::Resize { width, height } => {
                lines.push(format!("    page.resize({width:.1}, {height:.1})?;"));
            }
            TestStep::Click { locator } => {
                lines.push(format!("    {}.click()?;", locator.to_rust_code()));
            }
            TestStep::DoubleClick { locator } => {
                lines.push(format!("    {}.double_click()?;", locator.to_rust_code()));
            }
            TestStep::RightClick { locator } => {
                lines.push(format!("    {}.right_click()?;", locator.to_rust_code()));
            }
            TestStep::Hover { locator } => {
                lines.push(format!("    {}.hover()?;", locator.to_rust_code()));
            }
            TestStep::Fill { locator, value } => {
                lines.push(format!(
                    "    {}.fill({value:?})?;",
                    locator.to_rust_code()
                ));
            }
            TestStep::TypeText { locator, text } => match locator {
                Some(loc) => lines.push(format!(
                    "    {}.type_text({text:?})?;",
                    loc.to_rust_code()
                )),
                None => lines.push(format!("    page.type_text({text:?})?;")),
            },
            TestStep::Press { key } => {
                lines.push(format!("    page.press({key:?})?;"));
            }
            TestStep::DragTo { from, to } => {
                lines.push(format!(
                    "    {}.drag_to(&{})?;",
                    from.to_rust_code(),
                    to.to_rust_code()
                ));
            }
            TestStep::Scroll {
                locator,
                delta_x,
                delta_y,
            } => {
                lines.push(format!(
                    "    {}.scroll({delta_x:.1}, {delta_y:.1})?;",
                    locator.to_rust_code()
                ));
            }
            TestStep::WaitMs { ms } => {
                lines.push(format!(
                    "    std::thread::sleep(std::time::Duration::from_millis({ms}));"
                ));
            }
            TestStep::Screenshot { name } => {
                let comment = name
                    .as_deref()
                    .map(|n| format!(" // {n}"))
                    .unwrap_or_default();
                lines.push(format!("    let _png = page.screenshot_png()?;{comment}"));
            }
            TestStep::Assert { locator, assertion } => {
                let loc = locator.to_rust_code();
                let call = match assertion {
                    AssertionKind::ToBeVisible => format!("expect({loc}).to_be_visible()?;"),
                    AssertionKind::ToBeHidden => format!("expect({loc}).to_be_hidden()?;"),
                    AssertionKind::ToExist => format!("expect({loc}).to_exist()?;"),
                    AssertionKind::ToHaveCount { count } => {
                        format!("expect({loc}).to_have_count({count})?;")
                    }
                    AssertionKind::ToHaveText { text, exact: true } => {
                        format!("expect({loc}).to_have_text({text:?})?;")
                    }
                    AssertionKind::ToHaveText { text, exact: false } => {
                        format!("expect({loc}).to_contain_text({text:?})?;")
                    }
                    AssertionKind::ToHaveValue { value } => {
                        format!("expect({loc}).to_have_value({value:?})?;")
                    }
                    AssertionKind::ToBeChecked { expected: true } => {
                        format!("expect({loc}).to_be_checked()?;")
                    }
                    AssertionKind::ToBeChecked { expected: false } => {
                        format!("expect({loc}).to_be_unchecked()?;")
                    }
                    AssertionKind::ToBeDisabled { expected: true } => {
                        format!("expect({loc}).to_be_disabled()?;")
                    }
                    AssertionKind::ToBeDisabled { expected: false } => {
                        format!("expect({loc}).to_be_enabled()?;")
                    }
                    AssertionKind::ToBeFocused => format!("expect({loc}).to_be_focused()?;"),
                    AssertionKind::ToHaveBoundsMin {
                        min_width,
                        min_height,
                    } => {
                        format!("expect({loc}).to_have_bounds_min({min_width:.1}, {min_height:.1})?;")
                    }
                };
                lines.push(format!("    {call}"));
            }
        }
    }

    lines.push(String::new());
    lines.push("    Ok(())".to_string());
    lines.push("}".to_string());
    lines.join("\n")
}
