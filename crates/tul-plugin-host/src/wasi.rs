use wasmi::{Caller, Linker};

use crate::HostState;

fn write_u32(mem: &wasmi::Memory, store: &mut Caller<'_, HostState>, ptr: u32, val: u32) {
    let _ = mem.write(store, ptr as usize, &val.to_le_bytes());
}

fn read_u32(mem: &wasmi::Memory, store: &Caller<'_, HostState>, ptr: u32) -> u32 {
    let mut buf = [0u8; 4];
    if mem.read(store, ptr as usize, &mut buf).is_ok() {
        u32::from_le_bytes(buf)
    } else {
        0
    }
}

/// Register minimal `wasi_snapshot_preview1` imports so Go 1.25 `GOOS=wasip1` modules
/// instantiate cleanly inside `wasmi` without external WASI runtime dependencies.
pub fn register_wasi_stubs(linker: &mut Linker<HostState>) -> Result<(), String> {
    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_write",
            |mut caller: Caller<'_, HostState>, fd: i32, iovs_ptr: i32, iovs_len: i32, nwritten_ptr: i32| -> i32 {
                let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") else {
                    return 8; // EBADF
                };
                let mut total = 0u32;
                let mut text = String::new();
                for idx in 0..(iovs_len.max(0) as u32) {
                    let base = (iovs_ptr as u32).saturating_add(idx * 8);
                    let buf_ptr = read_u32(&mem, &caller, base) as usize;
                    let buf_len = read_u32(&mem, &caller, base + 4) as usize;
                    if buf_len > 0 && buf_len <= 1024 * 1024 {
                        let mut bytes = vec![0u8; buf_len];
                        if mem.read(&caller, buf_ptr, &mut bytes).is_ok() {
                            text.push_str(&String::from_utf8_lossy(&bytes));
                            total = total.saturating_add(buf_len as u32);
                        }
                    }
                }
                if !text.is_empty() {
                    let level = if fd == 2 { "stderr" } else { "stdout" };
                    caller.data_mut().logs.push((level.into(), text));
                }
                write_u32(&mem, &mut caller, nwritten_ptr as u32, total);
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_close",
            |_caller: Caller<'_, HostState>, _fd: i32| -> i32 { 0 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_fdstat_get",
            |mut caller: Caller<'_, HostState>, _fd: i32, stat_ptr: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    let zeros = [0u8; 24];
                    let _ = mem.write(&mut caller, stat_ptr as usize, &zeros);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_fdstat_set_flags",
            |_caller: Caller<'_, HostState>, _fd: i32, _flags: i32| -> i32 { 0 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_prestat_get",
            |_caller: Caller<'_, HostState>, _fd: i32, _buf: i32| -> i32 { 8 }, // EBADF: no preopens
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "fd_prestat_dir_name",
            |_caller: Caller<'_, HostState>, _fd: i32, _path: i32, _len: i32| -> i32 { 8 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "environ_sizes_get",
            |mut caller: Caller<'_, HostState>, count_ptr: i32, buf_size_ptr: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    write_u32(&mem, &mut caller, count_ptr as u32, 0);
                    write_u32(&mem, &mut caller, buf_size_ptr as u32, 0);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "environ_get",
            |_caller: Caller<'_, HostState>, _env: i32, _buf: i32| -> i32 { 0 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "args_sizes_get",
            |mut caller: Caller<'_, HostState>, argc_ptr: i32, buf_size_ptr: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    write_u32(&mem, &mut caller, argc_ptr as u32, 0);
                    write_u32(&mem, &mut caller, buf_size_ptr as u32, 0);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "args_get",
            |_caller: Caller<'_, HostState>, _argv: i32, _buf: i32| -> i32 { 0 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "clock_time_get",
            |mut caller: Caller<'_, HostState>, _id: i32, _precision: i64, out_ptr: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    let nanos = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0);
                    let _ = mem.write(&mut caller, out_ptr as usize, &nanos.to_le_bytes());
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "random_get",
            |mut caller: Caller<'_, HostState>, buf_ptr: i32, buf_len: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    let len = (buf_len.max(0) as usize).min(65536);
                    let mut bytes = vec![0u8; len];
                    let mut seed = 0x517c_c1b7_2722_0a95u64;
                    for b in &mut bytes {
                        seed ^= seed << 13;
                        seed ^= seed >> 7;
                        seed ^= seed << 17;
                        *b = (seed & 0xff) as u8;
                    }
                    let _ = mem.write(&mut caller, buf_ptr as usize, &bytes);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "sched_yield",
            |_caller: Caller<'_, HostState>| -> i32 { 0 },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "poll_oneoff",
            |mut caller: Caller<'_, HostState>, _in_ptr: i32, _out_ptr: i32, _nsub: i32, nevents_ptr: i32| -> i32 {
                if let Some(wasmi::Extern::Memory(mem)) = caller.get_export("memory") {
                    write_u32(&mem, &mut caller, nevents_ptr as u32, 0);
                }
                0
            },
        )
        .map_err(|e| e.to_string())?;

    linker
        .func_wrap(
            "wasi_snapshot_preview1",
            "proc_exit",
            |_caller: Caller<'_, HostState>, _code: i32| {},
        )
        .map_err(|e| e.to_string())?;

    Ok(())
}
