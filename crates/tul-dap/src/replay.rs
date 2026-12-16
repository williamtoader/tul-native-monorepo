use std::io::{BufReader, Cursor};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::dap::read_dap_message;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceFrame {
    pub direction: String,
    pub payload: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultMode {
    None,
    OversizedFrame,
    Eof,
    CorruptHeader,
}

impl FaultMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.to_ascii_lowercase().as_str() {
            "none" | "" => Ok(Self::None),
            "oversized-frame" | "oversized" => Ok(Self::OversizedFrame),
            "eof" | "truncated" => Ok(Self::Eof),
            "corrupt-header" | "corrupt" => Ok(Self::CorruptHeader),
            other => Err(format!(
                "Invalid --fault {other:?}; expected `none`, `oversized-frame`, `eof`, or `corrupt-header`"
            )),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::OversizedFrame => "oversized-frame",
            Self::Eof => "eof",
            Self::CorruptHeader => "corrupt-header",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReplayReport {
    pub total_frames: usize,
    pub replayed_frames: usize,
    pub rejected_frames: usize,
    pub fault: String,
    pub errors: Vec<String>,
}

pub fn parse_ndjson_trace(raw: &str) -> Result<Vec<TraceFrame>, String> {
    let mut frames = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let frame: TraceFrame = serde_json::from_str(trimmed)
            .map_err(|e| format!("Invalid NDJSON trace line {}: {e}", idx + 1))?;
        frames.push(frame);
    }
    Ok(frames)
}

pub fn format_ndjson_trace(frames: &[TraceFrame]) -> String {
    let mut out = String::new();
    for frame in frames {
        if let Ok(line) = serde_json::to_string(frame) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

fn encode_dap_frame(payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_default();
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut bytes = header.into_bytes();
    bytes.extend_from_slice(&body);
    bytes
}

pub fn replay_frames_with_fault(frames: &[TraceFrame], fault: FaultMode) -> ReplayReport {
    let mut stream = Vec::new();
    for frame in frames {
        stream.extend_from_slice(&encode_dap_frame(&frame.payload));
    }

    match fault {
        FaultMode::None => {}
        FaultMode::OversizedFrame => {
            stream.extend_from_slice(b"Content-Length: 99999999\r\n\r\n{}");
        }
        FaultMode::Eof => {
            let truncated = encode_dap_frame(&serde_json::json!({ "seq": 999, "type": "event" }));
            let cut = truncated.len().saturating_sub(4);
            stream.extend_from_slice(&truncated[..cut]);
        }
        FaultMode::CorruptHeader => {
            stream.extend_from_slice(b"Bad-Header-Without-Length\r\n\r\n{}");
        }
    }

    let mut reader = BufReader::new(Cursor::new(stream));
    let mut replayed_frames = 0usize;
    let mut rejected_frames = 0usize;
    let mut errors = Vec::new();

    loop {
        match read_dap_message(&mut reader) {
            Ok(Some(_)) => replayed_frames += 1,
            Ok(None) => break,
            Err(err) => {
                rejected_frames += 1;
                errors.push(err.to_string());
                break;
            }
        }
    }

    ReplayReport {
        total_frames: frames.len(),
        replayed_frames,
        rejected_frames,
        fault: fault.label().to_string(),
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndjson_trace_roundtrip() {
        let frames = vec![
            TraceFrame {
                direction: "tx".into(),
                payload: serde_json::json!({ "seq": 1, "command": "initialize" }),
            },
            TraceFrame {
                direction: "rx".into(),
                payload: serde_json::json!({ "seq": 1, "type": "response", "success": true }),
            },
        ];
        let raw = format_ndjson_trace(&frames);
        let parsed = parse_ndjson_trace(&raw).unwrap();
        assert_eq!(parsed, frames);
    }

    #[test]
    fn replay_handles_clean_and_fault_injected_streams() {
        let frames = vec![TraceFrame {
            direction: "rx".into(),
            payload: serde_json::json!({ "seq": 1, "type": "event", "event": "initialized" }),
        }];

        let clean = replay_frames_with_fault(&frames, FaultMode::None);
        assert_eq!(clean.replayed_frames, 1);
        assert_eq!(clean.rejected_frames, 0);
        assert!(clean.errors.is_empty());

        for fault in [
            FaultMode::OversizedFrame,
            FaultMode::Eof,
            FaultMode::CorruptHeader,
        ] {
            let rep = replay_frames_with_fault(&frames, fault);
            assert_eq!(rep.replayed_frames, 1);
            assert_eq!(rep.rejected_frames, 1);
            assert_eq!(rep.errors.len(), 1);
        }
    }
}
