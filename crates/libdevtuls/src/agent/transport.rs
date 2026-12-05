use std::io::{BufReader, BufWriter};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::protocol::{
    read_ndjson, write_ndjson, AgentRequest, RpcError, TargetDescriptor, WireMessage,
    PROTOCOL_VERSION,
};
use crate::runner::{remove_target_file, write_target_file};

pub(super) type WriterSlot = Arc<Mutex<Option<Sender<WireMessage>>>>;

pub(super) fn emit_wire_to(slot: &WriterSlot, msg: WireMessage) {
    if let Ok(guard) = slot.lock()
        && let Some(tx) = guard.as_ref()
    {
        let _ = tx.send(msg);
    }
}


pub(super) fn spawn_stream_io(
    stream: TcpStream,
    session_token: String,
    app_name: String,
    active_writer: WriterSlot,
    req_tx: async_channel::Sender<(u64, AgentRequest)>,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(None);
    let Ok(write_stream) = stream.try_clone() else {
        return;
    };

    let mut writer = BufWriter::new(write_stream);
    let hello = WireMessage::Hello {
        protocol_version: PROTOCOL_VERSION,
        session_token,
        app_name,
        pid: std::process::id(),
    };
    if write_ndjson(&mut writer, &hello).is_err() {
        return;
    }

    let (out_tx, out_rx) = mpsc::channel::<WireMessage>();
    if let Ok(mut guard) = active_writer.lock() {
        *guard = Some(out_tx);
    }

    std::thread::Builder::new()
        .name("tul-studio-agent-writer".to_string())
        .spawn(move || {
            while let Ok(msg) = out_rx.recv() {
                if let Err(err) = write_ndjson(&mut writer, &msg) {
                    eprintln!("[tul-studio-agent] write_ndjson failed: {err}");
                    if err.kind() == std::io::ErrorKind::InvalidData {
                        if let WireMessage::Response { id, .. } = msg {
                            let fallback = WireMessage::Response {
                                id,
                                result: Err(RpcError::new(
                                    "serialization_error",
                                    format!("Failed to serialize response: {err}"),
                                )),
                            };
                            let _ = write_ndjson(&mut writer, &fallback);
                        }
                        continue;
                    }
                    let _ = writer.get_ref().shutdown(std::net::Shutdown::Both);
                    break;
                }
            }
        })
        .ok();

    let mut reader = BufReader::new(stream);
    while let Ok(Some(msg)) = read_ndjson(&mut reader) {
        if let WireMessage::Request { id, request } = msg
            && req_tx.send_blocking((id, request)).is_err()
        {
            break;
        }
    }

    if let Ok(mut guard) = active_writer.lock() {
        guard.take();
    }
}

pub(super) fn run_tcp_loop(
    addr: String,
    session_token: String,
    app_name: String,
    active_writer: WriterSlot,
    req_tx: async_channel::Sender<(u64, AgentRequest)>,
) {
    let Ok(stream) = TcpStream::connect(&addr) else {
        eprintln!("[tul-studio-agent] failed to connect to {addr}");
        return;
    };
    spawn_stream_io(stream, session_token, app_name, active_writer, req_tx);
}

pub(super) fn run_devtools_listener(
    app_name: String,
    active_writer: WriterSlot,
    req_tx: async_channel::Sender<(u64, AgentRequest)>,
) {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        eprintln!("[tul-studio-agent] failed to bind DevTools listener");
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let token = Uuid::new_v4().to_string();
    let pid = std::process::id();
    let desc = TargetDescriptor {
        pid,
        app_name: app_name.clone(),
        listen_addr: addr.to_string(),
        token: token.clone(),
    };
    if let Err(err) = write_target_file(&desc) {
        eprintln!("[tul-studio-agent] failed to publish target file: {err}");
    }

    struct TargetFileGuard(u32);
    impl Drop for TargetFileGuard {
        fn drop(&mut self) {
            remove_target_file(self.0);
        }
    }
    let _guard = TargetFileGuard(pid);

    for incoming in listener.incoming() {
        let Ok(stream) = incoming else {
            continue;
        };
        spawn_stream_io(
            stream,
            token.clone(),
            app_name.clone(),
            Arc::clone(&active_writer),
            req_tx.clone(),
        );
    }
}

