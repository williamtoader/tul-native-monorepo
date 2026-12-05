use serde::{Deserialize, Serialize};

use crate::locator::{evaluate_query, match_text, LocatorQuery};
use crate::protocol::{ElementInfo, UiSnapshot};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestScript {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<(f32, f32)>,
    #[serde(default)]
    pub steps: Vec<TestStep>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AssertionKind {
    ToBeVisible,
    ToBeHidden,
    ToExist,
    ToHaveCount { count: usize },
    ToHaveText { text: String, #[serde(default)] exact: bool },
    ToHaveValue { value: String },
    ToBeChecked { #[serde(default = "default_true")] expected: bool },
    ToBeDisabled { #[serde(default = "default_true")] expected: bool },
    ToBeFocused,
    ToHaveBoundsMin { min_width: f32, min_height: f32 },
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TestStep {
    Resize {
        width: f32,
        height: f32,
    },
    Click {
        locator: LocatorQuery,
    },
    DoubleClick {
        locator: LocatorQuery,
    },
    RightClick {
        locator: LocatorQuery,
    },
    Hover {
        locator: LocatorQuery,
    },
    Fill {
        locator: LocatorQuery,
        value: String,
    },
    TypeText {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locator: Option<LocatorQuery>,
        text: String,
    },
    Press {
        key: String,
    },
    DragTo {
        from: LocatorQuery,
        to: LocatorQuery,
    },
    Scroll {
        locator: LocatorQuery,
        delta_x: f32,
        delta_y: f32,
    },
    WaitMs {
        ms: u64,
    },
    Screenshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Assert {
        locator: LocatorQuery,
        assertion: AssertionKind,
    },
}

impl TestStep {
    pub fn summary(&self) -> String {
        match self {
            Self::Resize { width, height } => format!("Resize viewport {width:.0}×{height:.0}"),
            Self::Click { locator } => format!("Click {}", locator.to_rust_code()),
            Self::DoubleClick { locator } => format!("Double-click {}", locator.to_rust_code()),
            Self::RightClick { locator } => format!("Right-click {}", locator.to_rust_code()),
            Self::Hover { locator } => format!("Hover {}", locator.to_rust_code()),
            Self::Fill { locator, value } => {
                format!("Fill {} = {:?}", locator.to_rust_code(), value)
            }
            Self::TypeText { locator, text } => match locator {
                Some(loc) => format!("Type {:?} into {}", text, loc.to_rust_code()),
                None => format!("Type {:?}", text),
            },
            Self::Press { key } => format!("Press {:?}", key),
            Self::DragTo { from, to } => {
                format!("Drag {} -> {}", from.to_rust_code(), to.to_rust_code())
            }
            Self::Scroll {
                locator,
                delta_x,
                delta_y,
            } => format!(
                "Scroll {} ({delta_x:.0}, {delta_y:.0})",
                locator.to_rust_code()
            ),
            Self::WaitMs { ms } => format!("Wait {ms}ms"),
            Self::Screenshot { name } => match name {
                Some(n) => format!("Screenshot ({n})"),
                None => "Screenshot".to_string(),
            },
            Self::Assert { locator, assertion } => {
                format!("Expect {} {:?}", locator.to_rust_code(), assertion)
            }
        }
    }
}

pub fn append_recorded_step(steps: &mut Vec<TestStep>, new_step: TestStep) {
    if let TestStep::TypeText {
        locator: None,
        text,
    } = &new_step
        && let Some(TestStep::TypeText {
            locator: None,
            text: prev_text,
        }) = steps.last_mut()
    {
        prev_text.push_str(text);
        return;
    }
    steps.push(new_step);
}

fn require_single_match(
    snapshot: &UiSnapshot,
    query: &LocatorQuery,
) -> Result<ElementInfo, String> {
    let matches = evaluate_query(snapshot, query);
    match matches.len() {
        0 => Err(format!("No element matched {}", query.to_rust_code())),
        1 => Ok(matches.into_iter().next().expect("checked len == 1")),
        n => Err(format!(
            "Strict locator violation: {} matched {n} elements (use .first() or .nth())",
            query.to_rust_code()
        )),
    }
}

pub fn evaluate_assertion(
    snapshot: &UiSnapshot,
    query: &LocatorQuery,
    assertion: &AssertionKind,
) -> Result<Option<ElementInfo>, String> {
    match assertion {
        AssertionKind::ToExist => {
            let matches = evaluate_query(snapshot, query);
            matches
                .into_iter()
                .next()
                .map(Some)
                .ok_or_else(|| format!("Expected {} to exist, found 0 matches", query.to_rust_code()))
        }
        AssertionKind::ToHaveCount { count } => {
            let matches = evaluate_query(snapshot, query);
            if matches.len() == *count {
                Ok(matches.into_iter().next())
            } else {
                Err(format!(
                    "Expected {} to have count {count}, found {}",
                    query.to_rust_code(),
                    matches.len()
                ))
            }
        }
        AssertionKind::ToBeHidden => {
            let matches = evaluate_query(snapshot, query);
            let visible_count = matches.iter().filter(|el| el.visible).count();
            if visible_count == 0 {
                Ok(None)
            } else {
                Err(format!(
                    "Expected {} to be hidden, but {visible_count} matching element(s) are visible",
                    query.to_rust_code()
                ))
            }
        }
        AssertionKind::ToBeVisible => {
            let el = require_single_match(snapshot, query)?;
            if el.visible {
                Ok(Some(el))
            } else {
                Err(format!("Expected {} to be visible, but it is hidden", query.to_rust_code()))
            }
        }
        AssertionKind::ToHaveText { text, exact } => {
            let el = require_single_match(snapshot, query)?;
            let matched = match_text(el.text.as_deref(), text, *exact)
                || match_text(el.label.as_deref(), text, *exact);
            if matched {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} to have text {text:?} (exact={exact}), got text={:?} label={:?}",
                    query.to_rust_code(),
                    el.text,
                    el.label
                ))
            }
        }
        AssertionKind::ToHaveValue { value } => {
            let el = require_single_match(snapshot, query)?;
            if el.value.as_deref() == Some(value.as_str()) {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} to have value {value:?}, got {:?}",
                    query.to_rust_code(),
                    el.value
                ))
            }
        }
        AssertionKind::ToBeChecked { expected } => {
            let el = require_single_match(snapshot, query)?;
            let actual = el.checked.unwrap_or(false);
            if actual == *expected {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} checked={expected}, got {:?}",
                    query.to_rust_code(),
                    el.checked
                ))
            }
        }
        AssertionKind::ToBeDisabled { expected } => {
            let el = require_single_match(snapshot, query)?;
            let actual = el.disabled.unwrap_or(false);
            if actual == *expected {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} disabled={expected}, got {:?}",
                    query.to_rust_code(),
                    el.disabled
                ))
            }
        }
        AssertionKind::ToBeFocused => {
            let el = require_single_match(snapshot, query)?;
            if el.focused == Some(true) {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} to be focused, got {:?}",
                    query.to_rust_code(),
                    el.focused
                ))
            }
        }
        AssertionKind::ToHaveBoundsMin {
            min_width,
            min_height,
        } => {
            let el = require_single_match(snapshot, query)?;
            if el.bounds.width >= *min_width && el.bounds.height >= *min_height {
                Ok(Some(el))
            } else {
                Err(format!(
                    "Expected {} bounds >= ({min_width}×{min_height}), got ({:.1}×{:.1})",
                    query.to_rust_code(),
                    el.bounds.width,
                    el.bounds.height
                ))
            }
        }
    }
}

pub fn demo_form_script() -> TestScript {
    TestScript {
        name: "Demo App — Profile Form Flow".to_string(),
        description: "Validates form fill, checkbox gating on Submit, and banner confirmation."
            .to_string(),
        viewport: Some((1100.0, 760.0)),
        steps: vec![
            TestStep::Assert {
                locator: LocatorQuery::by_id("submit-btn"),
                assertion: AssertionKind::ToBeDisabled { expected: true },
            },
            TestStep::Fill {
                locator: LocatorQuery::by_id("name-input"),
                value: "Ada Lovelace".to_string(),
            },
            TestStep::Fill {
                locator: LocatorQuery::by_id("email-input"),
                value: "ada@analytical.org".to_string(),
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("terms-checkbox"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("terms-checkbox"),
                assertion: AssertionKind::ToBeChecked { expected: true },
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("submit-btn"),
                assertion: AssertionKind::ToBeDisabled { expected: false },
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("submit-btn"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("status-banner"),
                assertion: AssertionKind::ToHaveText {
                    text: "Saved Ada Lovelace (ada@analytical.org)".to_string(),
                    exact: false,
                },
            },
            TestStep::Screenshot {
                name: Some("profile-submitted".to_string()),
            },
        ],
    }
}

pub fn demo_tasks_and_resize_script() -> TestScript {
    TestScript {
        name: "Demo App — Tasks & Responsive Resize".to_string(),
        description: "Increments counter, adds tasks, resizes viewport, and verifies layout."
            .to_string(),
        viewport: Some((1200.0, 800.0)),
        steps: vec![
            TestStep::Click {
                locator: LocatorQuery::by_id("inc-btn"),
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("inc-btn"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("counter-value"),
                assertion: AssertionKind::ToHaveText {
                    text: "Count: 2".to_string(),
                    exact: false,
                },
            },
            TestStep::Fill {
                locator: LocatorQuery::by_id("task-input"),
                value: "Verify Playwright IPC".to_string(),
            },
            TestStep::Click {
                locator: LocatorQuery::by_id("add-task-btn"),
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("task-count"),
                assertion: AssertionKind::ToHaveText {
                    text: "3 tasks".to_string(),
                    exact: false,
                },
            },
            TestStep::Resize {
                width: 820.0,
                height: 620.0,
            },
            TestStep::Assert {
                locator: LocatorQuery::by_id("viewport-readout"),
                assertion: AssertionKind::ToHaveText {
                    text: "820x620".to_string(),
                    exact: false,
                },
            },
            TestStep::Screenshot {
                name: Some("resized-820x620".to_string()),
            },
        ],
    }
}

pub fn tul_demo_workspace_script() -> TestScript {
    TestScript {
        name: "TulRUST Demo — Tab Switch & Splitter Resize".to_string(),
        description: "Clicks tabs and drags splitters inside the live tul-demo window."
            .to_string(),
        viewport: Some((1280.0, 820.0)),
        steps: vec![
            TestStep::Assert {
                locator: LocatorQuery::by_text("README.md", true),
                assertion: AssertionKind::ToBeVisible,
            },
            TestStep::Click {
                locator: LocatorQuery::by_text("README.md", true),
            },
            TestStep::Resize {
                width: 1000.0,
                height: 700.0,
            },
            TestStep::Screenshot {
                name: Some("tul-demo-readme".to_string()),
            },
        ],
    }
}
