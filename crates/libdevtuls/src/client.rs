use std::collections::HashMap;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;

use crate::locator::{evaluate_query, LocatorQuery};
use crate::protocol::{
    ActionAck, AgentMode, AgentRequest, AgentResponse, ElementInfo, FocusInfoDto, ModifiersDto,
    MouseButtonDto, RectDto, StyleOverrideDto, UiSnapshot, WindowInfo,
};
use crate::runner::SandboxSession;
use crate::script::{evaluate_assertion, AssertionKind};

const POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Clone, Copy)]
pub struct Page<'a> {
    pub session: &'a SandboxSession,
    pub window_index: usize,
    pub default_timeout: Duration,
}

impl<'a> Page<'a> {
    pub fn new(
        session: &'a SandboxSession,
        window_index: usize,
        default_timeout: Duration,
    ) -> Self {
        Self {
            session,
            window_index,
            default_timeout,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.default_timeout = timeout;
        self
    }

    pub fn locator(&self, query: LocatorQuery) -> Locator<'a> {
        Locator {
            page: *self,
            query,
            timeout: self.default_timeout,
        }
    }

    pub fn get_by_id(&self, id: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_id(id))
    }

    pub fn get_by_role(&self, role: impl Into<String>, name: Option<&str>) -> Locator<'a> {
        self.locator(LocatorQuery::by_role(role, name, false))
    }

    pub fn get_by_role_exact(&self, role: impl Into<String>, name: Option<&str>) -> Locator<'a> {
        self.locator(LocatorQuery::by_role(role, name, true))
    }

    pub fn get_by_label(&self, label: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_label(label, false))
    }

    pub fn get_by_label_exact(&self, label: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_label(label, true))
    }

    pub fn get_by_text(&self, text: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_text(text, false))
    }

    pub fn get_by_text_exact(&self, text: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_text(text, true))
    }

    pub fn get_by_placeholder(&self, placeholder: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_placeholder(placeholder, false))
    }

    pub fn get_by_placeholder_exact(&self, placeholder: impl Into<String>) -> Locator<'a> {
        self.locator(LocatorQuery::by_placeholder(placeholder, true))
    }

    fn rpc_timeout(&self) -> Duration {
        self.default_timeout.max(Duration::from_secs(2))
    }

    pub fn ping(&self) -> Result<u64, String> {
        match self.session.send_request(AgentRequest::Ping, self.rpc_timeout())? {
            AgentResponse::Pong { uptime_ms } => Ok(uptime_ms),
            other => Err(format!("Unexpected Ping response: {other:?}")),
        }
    }

    pub fn windows(&self) -> Result<Vec<WindowInfo>, String> {
        match self
            .session
            .send_request(AgentRequest::ListWindows, self.rpc_timeout())?
        {
            AgentResponse::Windows(wins) => Ok(wins),
            other => Err(format!("Unexpected ListWindows response: {other:?}")),
        }
    }

    pub fn snapshot(&self) -> Result<UiSnapshot, String> {
        match self.session.send_request(
            AgentRequest::Snapshot {
                window_index: Some(self.window_index),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Snapshot(snap) => Ok(snap),
            other => Err(format!("Unexpected Snapshot response: {other:?}")),
        }
    }

    pub fn resize(&self, width: f32, height: f32) -> Result<WindowInfo, String> {
        match self.session.send_request(
            AgentRequest::ResizeWindow {
                window_index: Some(self.window_index),
                width,
                height,
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::WindowResized(info) => Ok(info),
            other => Err(format!("Unexpected ResizeWindow response: {other:?}")),
        }
    }

    pub fn press(&self, key: &str) -> Result<ActionAck, String> {
        match self.session.send_request(
            AgentRequest::Press {
                window_index: Some(self.window_index),
                key: key.to_string(),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Action(ack) => Ok(ack),
            other => Err(format!("Unexpected Press response: {other:?}")),
        }
    }

    pub fn type_text(&self, text: &str) -> Result<ActionAck, String> {
        match self.session.send_request(
            AgentRequest::TypeText {
                window_index: Some(self.window_index),
                query: None,
                text: text.to_string(),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Action(ack) => Ok(ack),
            other => Err(format!("Unexpected TypeText response: {other:?}")),
        }
    }

    pub fn click_point(&self, x: f32, y: f32) -> Result<ActionAck, String> {
        match self.session.send_request(
            AgentRequest::Click {
                window_index: Some(self.window_index),
                query: None,
                point: Some((x, y)),
                button: MouseButtonDto::Left,
                click_count: 1,
                modifiers: ModifiersDto::default(),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Action(ack) => Ok(ack),
            other => Err(format!("Unexpected Click response: {other:?}")),
        }
    }

    pub fn drag_points(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        steps: usize,
    ) -> Result<ActionAck, String> {
        match self.session.send_request(
            AgentRequest::Drag {
                window_index: Some(self.window_index),
                from_query: None,
                from_point: Some(from),
                to_query: None,
                to_point: Some(to),
                steps,
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Action(ack) => Ok(ack),
            other => Err(format!("Unexpected Drag response: {other:?}")),
        }
    }

    pub fn screenshot_base64(&self) -> Result<(u32, u32, String), String> {
        match self.session.send_request(
            AgentRequest::Screenshot {
                window_index: Some(self.window_index),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::Screenshot {
                width,
                height,
                png_base64,
            } => Ok((width, height, png_base64)),
            other => Err(format!("Unexpected Screenshot response: {other:?}")),
        }
    }

    pub fn screenshot_png(&self) -> Result<Vec<u8>, String> {
        let (_, _, b64) = self.screenshot_base64()?;
        BASE64.decode(b64).map_err(|e| format!("PNG base64 decode error: {e}"))
    }

    pub fn set_mode(&self, mode: AgentMode) -> Result<(), String> {
        match self
            .session
            .send_request(AgentRequest::SetMode { mode }, self.rpc_timeout())?
        {
            AgentResponse::Ok => Ok(()),
            other => Err(format!("Unexpected SetMode response: {other:?}")),
        }
    }

    pub fn highlight(
        &self,
        bounds: Option<RectDto>,
        label: Option<&str>,
        duration_ms: u64,
    ) -> Result<(), String> {
        self.send_ok(
            AgentRequest::Highlight {
                window_index: Some(self.window_index),
                bounds,
                label: label.map(str::to_string),
                duration_ms,
            },
            "Highlight",
        )
    }

    pub fn highlight_box_model(
        &self,
        bounds: RectDto,
        parent_bounds: Option<RectDto>,
        label: Option<&str>,
        duration_ms: u64,
    ) -> Result<(), String> {
        self.send_ok(
            AgentRequest::HighlightBoxModel {
                window_index: Some(self.window_index),
                bounds,
                parent_bounds,
                label: label.map(str::to_string),
                duration_ms,
            },
            "HighlightBoxModel",
        )
    }

    pub fn set_paint_flashing(&self, enabled: bool) -> Result<(), String> {
        self.send_ok(
            AgentRequest::SetPaintFlashing { enabled },
            "SetPaintFlashing",
        )
    }

    pub fn set_event_monitor(&self, enabled: bool) -> Result<(), String> {
        self.send_ok(
            AgentRequest::SetEventMonitor { enabled },
            "SetEventMonitor",
        )
    }

    pub fn focus_info(&self) -> Result<FocusInfoDto, String> {
        match self.session.send_request(
            AgentRequest::GetFocusInfo {
                window_index: Some(self.window_index),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::FocusInfo(info) => Ok(info),
            other => Err(format!("Unexpected GetFocusInfo response: {other:?}")),
        }
    }

    pub fn list_states(&self) -> Result<Vec<String>, String> {
        match self
            .session
            .send_request(AgentRequest::ListStates, self.rpc_timeout())?
        {
            AgentResponse::StateList(list) => Ok(list),
            other => Err(format!("Unexpected ListStates response: {other:?}")),
        }
    }

    pub fn get_state(&self, name: &str) -> Result<serde_json::Value, String> {
        match self.session.send_request(
            AgentRequest::GetState {
                name: name.to_string(),
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::StateValue(val) => Ok(val),
            other => Err(format!("Unexpected GetState response: {other:?}")),
        }
    }

    pub fn list_commands(&self) -> Result<Vec<String>, String> {
        match self
            .session
            .send_request(AgentRequest::ListCommands, self.rpc_timeout())?
        {
            AgentResponse::CommandList(list) => Ok(list),
            other => Err(format!("Unexpected ListCommands response: {other:?}")),
        }
    }

    pub fn invoke_command(
        &self,
        name: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        match self.session.send_request(
            AgentRequest::InvokeCommand {
                name: name.to_string(),
                args,
            },
            self.rpc_timeout(),
        )? {
            AgentResponse::CommandResult(val) => Ok(val),
            other => Err(format!("Unexpected InvokeCommand response: {other:?}")),
        }
    }

    pub fn set_style_override(
        &self,
        id: &str,
        style: Option<StyleOverrideDto>,
    ) -> Result<(), String> {
        self.send_ok(
            AgentRequest::SetStyleOverride {
                id: id.to_string(),
                style,
            },
            "SetStyleOverride",
        )
    }

    pub fn list_style_overrides(&self) -> Result<HashMap<String, StyleOverrideDto>, String> {
        match self
            .session
            .send_request(AgentRequest::ListStyleOverrides, self.rpc_timeout())?
        {
            AgentResponse::StyleOverrides(map) => Ok(map),
            other => Err(format!("Unexpected ListStyleOverrides response: {other:?}")),
        }
    }

    fn send_ok(&self, req: AgentRequest, label: &str) -> Result<(), String> {
        match self.session.send_request(req, self.rpc_timeout())? {
            AgentResponse::Ok => Ok(()),
            other => Err(format!("Unexpected {label} response: {other:?}")),
        }
    }
}

#[derive(Clone)]
pub struct Locator<'a> {
    pub page: Page<'a>,
    pub query: LocatorQuery,
    pub timeout: Duration,
}

impl<'a> Locator<'a> {
    pub fn within(mut self, scope: LocatorQuery) -> Self {
        self.query = self.query.within(scope);
        self
    }

    pub fn nth(mut self, index: usize) -> Self {
        self.query = self.query.nth(index);
        self
    }

    pub fn first(mut self) -> Self {
        self.query = self.query.first();
        self
    }

    pub fn last(mut self) -> Self {
        self.query = self.query.last();
        self
    }

    pub fn filter_text(mut self, text: impl Into<String>, exact: bool) -> Self {
        self.query = self.query.filter_text(text, exact);
        self
    }

    pub fn filter_visible(mut self) -> Self {
        self.query = self.query.filter_visible();
        self
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn retry_until<T>(&self, mut attempt: impl FnMut() -> Result<T, String>) -> Result<T, String> {
        let deadline = Instant::now() + self.timeout;
        let mut last_err;
        loop {
            match attempt() {
                Ok(val) => return Ok(val),
                Err(err) => {
                    if err.contains("strict_violation") || err.contains("Strict locator violation")
                    {
                        return Err(err);
                    }
                    last_err = err;
                }
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Timed out after {:?} waiting for {}: {last_err}",
                    self.timeout,
                    self.query.to_rust_code()
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub fn all(&self) -> Result<Vec<ElementInfo>, String> {
        let snap = self.page.snapshot()?;
        Ok(evaluate_query(&snap, &self.query))
    }

    pub fn count(&self) -> Result<usize, String> {
        Ok(self.all()?.len())
    }

    pub fn element(&self) -> Result<ElementInfo, String> {
        self.retry_until(|| {
            let snap = self.page.snapshot()?;
            let matches = evaluate_query(&snap, &self.query);
            match matches.len() {
                0 => Err("element not found".to_string()),
                1 => Ok(matches.into_iter().next().expect("len == 1")),
                n => Err(format!("Strict locator violation: matched {n} elements")),
            }
        })
    }

    pub fn wait_for_visible(&self) -> Result<ElementInfo, String> {
        expect(self.clone()).to_be_visible()
    }

    pub fn wait_for_hidden(&self) -> Result<(), String> {
        expect(self.clone()).to_be_hidden()
    }

    fn send_action(&self, req_builder: impl Fn() -> AgentRequest) -> Result<ActionAck, String> {
        self.retry_until(|| {
            let req = req_builder();
            match self
                .page
                .session
                .send_request(req, self.page.rpc_timeout())?
            {
                AgentResponse::Action(ack) => Ok(ack),
                other => Err(format!("Unexpected action response: {other:?}")),
            }
        })
    }

    pub fn click(&self) -> Result<ActionAck, String> {
        self.click_with(MouseButtonDto::Left, 1, ModifiersDto::default())
    }

    pub fn double_click(&self) -> Result<ActionAck, String> {
        self.click_with(MouseButtonDto::Left, 2, ModifiersDto::default())
    }

    pub fn right_click(&self) -> Result<ActionAck, String> {
        self.click_with(MouseButtonDto::Right, 1, ModifiersDto::default())
    }

    pub fn click_with(
        &self,
        button: MouseButtonDto,
        click_count: usize,
        modifiers: ModifiersDto,
    ) -> Result<ActionAck, String> {
        self.send_action(|| AgentRequest::Click {
            window_index: Some(self.page.window_index),
            query: Some(self.query.clone()),
            point: None,
            button,
            click_count,
            modifiers,
        })
    }

    pub fn hover(&self) -> Result<ActionAck, String> {
        self.send_action(|| AgentRequest::Hover {
            window_index: Some(self.page.window_index),
            query: Some(self.query.clone()),
            point: None,
        })
    }

    pub fn fill(&self, value: impl Into<String>) -> Result<ActionAck, String> {
        let val = value.into();
        self.send_action(|| AgentRequest::Fill {
            window_index: Some(self.page.window_index),
            query: self.query.clone(),
            value: val.clone(),
        })
    }

    pub fn type_text(&self, text: impl Into<String>) -> Result<ActionAck, String> {
        let txt = text.into();
        self.send_action(|| AgentRequest::TypeText {
            window_index: Some(self.page.window_index),
            query: Some(self.query.clone()),
            text: txt.clone(),
        })
    }

    pub fn drag_to(&self, target: &Locator<'_>) -> Result<ActionAck, String> {
        self.send_action(|| AgentRequest::Drag {
            window_index: Some(self.page.window_index),
            from_query: Some(self.query.clone()),
            from_point: None,
            to_query: Some(target.query.clone()),
            to_point: None,
            steps: 8,
        })
    }

    pub fn scroll(&self, delta_x: f32, delta_y: f32) -> Result<ActionAck, String> {
        self.send_action(|| AgentRequest::Scroll {
            window_index: Some(self.page.window_index),
            query: Some(self.query.clone()),
            point: None,
            delta_x,
            delta_y,
        })
    }
}

pub struct Expect<'a> {
    locator: Locator<'a>,
}

pub fn expect(locator: Locator<'_>) -> Expect<'_> {
    Expect { locator }
}

impl<'a> Expect<'a> {
    fn assert_kind(&self, assertion: AssertionKind) -> Result<Option<ElementInfo>, String> {
        let deadline = Instant::now() + self.locator.timeout;
        let mut last_err;
        loop {
            match self.locator.page.snapshot() {
                Ok(snap) => match evaluate_assertion(&snap, &self.locator.query, &assertion) {
                    Ok(matched) => return Ok(matched),
                    Err(e) => {
                        if e.contains("Strict locator violation") {
                            return Err(e);
                        }
                        last_err = e;
                    }
                },
                Err(e) => last_err = e,
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "Assertion failed after {:?}: {last_err}",
                    self.locator.timeout
                ));
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub fn to_be_visible(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeVisible)?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_hidden(&self) -> Result<(), String> {
        self.assert_kind(AssertionKind::ToBeHidden)?;
        Ok(())
    }

    pub fn to_exist(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToExist)?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_have_count(&self, count: usize) -> Result<(), String> {
        self.assert_kind(AssertionKind::ToHaveCount { count })?;
        Ok(())
    }

    pub fn to_have_text(&self, text: impl Into<String>) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToHaveText {
            text: text.into(),
            exact: true,
        })?
        .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_contain_text(&self, text: impl Into<String>) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToHaveText {
            text: text.into(),
            exact: false,
        })?
        .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_have_value(&self, value: impl Into<String>) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToHaveValue {
            value: value.into(),
        })?
        .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_checked(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeChecked { expected: true })?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_unchecked(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeChecked { expected: false })?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_disabled(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeDisabled { expected: true })?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_enabled(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeDisabled { expected: false })?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_be_focused(&self) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToBeFocused)?
            .ok_or_else(|| "Expected matched element".to_string())
    }

    pub fn to_have_bounds_min(&self, min_width: f32, min_height: f32) -> Result<ElementInfo, String> {
        self.assert_kind(AssertionKind::ToHaveBoundsMin {
            min_width,
            min_height,
        })?
        .ok_or_else(|| "Expected matched element".to_string())
    }
}
