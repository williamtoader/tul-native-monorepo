use std::fmt;
use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};

use crate::locator::LocatorQuery;
use crate::script::TestStep;

pub const PROTOCOL_VERSION: u32 = 1;
pub const ENV_STUDIO_ADDR: &str = "TUL_STUDIO_ADDR";
pub const ENV_STUDIO_SESSION: &str = "TUL_STUDIO_SESSION";
pub const ENV_STUDIO_VIEWPORT: &str = "TUL_STUDIO_VIEWPORT";
pub const ENV_DEVTOOLS_LISTEN: &str = "TUL_DEVTOOLS";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleOverrideDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding_px: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_px: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_px: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_px: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FocusInfoDto {
    pub window_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused_element: Option<ElementInfo>,
    #[serde(default)]
    pub context_stack: Vec<String>,
    #[serde(default)]
    pub available_actions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDescriptor {
    pub pid: u32,
    pub app_name: String,
    pub listen_addr: String,
    pub token: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RectDto {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectDto {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(self) -> (f32, f32) {
        (self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn area(self) -> f32 {
        self.width.max(0.0) * self.height.max(0.0)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub window_id: u64,
    pub index: usize,
    pub width: f32,
    pub height: f32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub is_active: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementInfo {
    pub path: Vec<String>,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub bounds: RectDto,
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indeterminate: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextInfo {
    pub path: Vec<String>,
    pub text: String,
    pub bounds: RectDto,
    pub visible: bool,
    pub is_alternative: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub window: WindowInfo,
    pub elements: Vec<ElementInfo>,
    pub texts: Vec<TextInfo>,
    pub timestamp_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButtonDto {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModifiersDto {
    #[serde(default)]
    pub control: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub platform: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    #[default]
    Idle,
    PickLocator,
    Record,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

impl RpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for RpcError {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionAck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ElementInfo>,
    pub point: (f32, f32),
}

fn default_one() -> usize {
    1
}

fn default_drag_steps() -> usize {
    8
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum AgentRequest {
    Ping,
    ListWindows,
    Snapshot {
        #[serde(default)]
        window_index: Option<usize>,
    },
    Query {
        #[serde(default)]
        window_index: Option<usize>,
        query: LocatorQuery,
    },
    Click {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        query: Option<LocatorQuery>,
        #[serde(default)]
        point: Option<(f32, f32)>,
        #[serde(default)]
        button: MouseButtonDto,
        #[serde(default = "default_one")]
        click_count: usize,
        #[serde(default)]
        modifiers: ModifiersDto,
    },
    Hover {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        query: Option<LocatorQuery>,
        #[serde(default)]
        point: Option<(f32, f32)>,
    },
    Scroll {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        query: Option<LocatorQuery>,
        #[serde(default)]
        point: Option<(f32, f32)>,
        delta_x: f32,
        delta_y: f32,
    },
    Drag {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        from_query: Option<LocatorQuery>,
        #[serde(default)]
        from_point: Option<(f32, f32)>,
        #[serde(default)]
        to_query: Option<LocatorQuery>,
        #[serde(default)]
        to_point: Option<(f32, f32)>,
        #[serde(default = "default_drag_steps")]
        steps: usize,
    },
    Fill {
        #[serde(default)]
        window_index: Option<usize>,
        query: LocatorQuery,
        value: String,
    },
    TypeText {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        query: Option<LocatorQuery>,
        text: String,
    },
    Press {
        #[serde(default)]
        window_index: Option<usize>,
        key: String,
    },
    ResizeWindow {
        #[serde(default)]
        window_index: Option<usize>,
        width: f32,
        height: f32,
    },
    Screenshot {
        #[serde(default)]
        window_index: Option<usize>,
    },
    Highlight {
        #[serde(default)]
        window_index: Option<usize>,
        #[serde(default)]
        bounds: Option<RectDto>,
        #[serde(default)]
        label: Option<String>,
        duration_ms: u64,
    },
    HighlightBoxModel {
        #[serde(default)]
        window_index: Option<usize>,
        bounds: RectDto,
        #[serde(default)]
        parent_bounds: Option<RectDto>,
        #[serde(default)]
        label: Option<String>,
        duration_ms: u64,
    },
    SetPaintFlashing {
        enabled: bool,
    },
    SetEventMonitor {
        enabled: bool,
    },
    GetFocusInfo {
        #[serde(default)]
        window_index: Option<usize>,
    },
    ListStates,
    GetState {
        name: String,
    },
    ListCommands,
    InvokeCommand {
        name: String,
        #[serde(default)]
        args: serde_json::Value,
    },
    SetStyleOverride {
        id: String,
        #[serde(default)]
        style: Option<StyleOverrideDto>,
    },
    ListStyleOverrides,
    SetMode {
        mode: AgentMode,
    },
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum AgentResponse {
    Ok,
    Pong {
        uptime_ms: u64,
    },
    Windows(Vec<WindowInfo>),
    Snapshot(UiSnapshot),
    Matches(Vec<ElementInfo>),
    Action(ActionAck),
    WindowResized(WindowInfo),
    Screenshot {
        width: u32,
        height: u32,
        png_base64: String,
    },
    FocusInfo(FocusInfoDto),
    StateList(Vec<String>),
    StateValue(serde_json::Value),
    CommandList(Vec<String>),
    CommandResult(serde_json::Value),
    StyleOverrides(std::collections::HashMap<String, StyleOverrideDto>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum AgentEvent {
    ElementHovered {
        window_index: usize,
        #[serde(default)]
        element: Option<ElementInfo>,
        #[serde(default)]
        suggested_locator: Option<LocatorQuery>,
    },
    ElementPicked {
        window_index: usize,
        element: ElementInfo,
        suggested_locator: LocatorQuery,
    },
    RecordedStep {
        step: TestStep,
    },
    WindowChanged {
        windows: Vec<WindowInfo>,
    },
    ObservedEvent {
        kind: String,
        detail: String,
        timestamp_ms: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireMessage {
    Hello {
        protocol_version: u32,
        session_token: String,
        app_name: String,
        pid: u32,
    },
    Request {
        id: u64,
        request: AgentRequest,
    },
    Response {
        id: u64,
        result: Result<AgentResponse, RpcError>,
    },
    Event {
        event: AgentEvent,
    },
}

pub fn write_ndjson(writer: &mut impl Write, msg: &WireMessage) -> io::Result<()> {
    let mut line = serde_json::to_vec(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()
}

pub fn read_ndjson(reader: &mut impl BufRead) -> io::Result<Option<WireMessage>> {
    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader.read_line(&mut line)?;
        if bytes == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg = serde_json::from_str(trimmed)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        return Ok(Some(msg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_messages_round_trip() {
        let req_list = AgentRequest::ListCommands;
        let json_list = serde_json::to_string(&req_list).unwrap();
        assert_eq!(
            serde_json::from_str::<AgentRequest>(&json_list).unwrap(),
            req_list
        );

        let req_invoke = AgentRequest::InvokeCommand {
            name: "debugger.load_mock_state".to_string(),
            args: serde_json::json!({ "expand_all": true }),
        };
        let json_invoke = serde_json::to_string(&req_invoke).unwrap();
        assert_eq!(
            serde_json::from_str::<AgentRequest>(&json_invoke).unwrap(),
            req_invoke
        );

        let resp_list = AgentResponse::CommandList(vec!["a".into(), "b".into()]);
        let json_resp_list = serde_json::to_string(&resp_list).unwrap();
        assert_eq!(
            serde_json::from_str::<AgentResponse>(&json_resp_list).unwrap(),
            resp_list
        );

        let resp_res = AgentResponse::CommandResult(serde_json::json!({ "threads": 11 }));
        let json_resp_res = serde_json::to_string(&resp_res).unwrap();
        assert_eq!(
            serde_json::from_str::<AgentResponse>(&json_resp_res).unwrap(),
            resp_res
        );
    }
}
