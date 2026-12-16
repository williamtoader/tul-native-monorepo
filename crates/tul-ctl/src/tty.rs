use std::io::{self, BufRead, IsTerminal as _, Read, Write};

use libdevtuls::{
    broker_complete, broker_eval, broker_repl_reset, read_session_file, send_broker, BrokerCmd,
    ReplHistory,
};

use crate::{parse_common_flags, print_repl_result};

#[cfg(unix)]
mod raw_tty {
    use std::mem::MaybeUninit;
    use std::sync::atomic::{AtomicBool, Ordering};

    static RAW_ACTIVE: AtomicBool = AtomicBool::new(false);
    static mut SAVED_TERMIOS: MaybeUninit<libc::termios> = MaybeUninit::uninit();

    extern "C" fn restore_on_signal(sig: libc::c_int) {
        if RAW_ACTIVE.swap(false, Ordering::SeqCst) {
            unsafe {
                let ptr = std::ptr::addr_of!(SAVED_TERMIOS);
                let orig = (*ptr).as_ptr();
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, orig);
            }
        }
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
    }

    pub struct RawModeGuard {
        orig: libc::termios,
    }

    impl RawModeGuard {
        pub fn enter() -> Result<Self, String> {
            let mut orig = MaybeUninit::<libc::termios>::uninit();
            let rc = unsafe { libc::tcgetattr(libc::STDIN_FILENO, orig.as_mut_ptr()) };
            if rc != 0 {
                return Err(format!("tcgetattr failed: {}", std::io::Error::last_os_error()));
            }
            let orig = unsafe { orig.assume_init() };
            let mut raw = orig;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG);
            raw.c_cc[libc::VMIN] = 1;
            raw.c_cc[libc::VTIME] = 0;

            unsafe {
                let ptr = std::ptr::addr_of_mut!(SAVED_TERMIOS);
                (*ptr).write(orig);
            }
            RAW_ACTIVE.store(true, Ordering::SeqCst);

            unsafe {
                libc::signal(libc::SIGTERM, restore_on_signal as *const () as libc::sighandler_t);
                libc::signal(libc::SIGHUP, restore_on_signal as *const () as libc::sighandler_t);
            }

            let rc = unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw) };
            if rc != 0 {
                RAW_ACTIVE.store(false, Ordering::SeqCst);
                return Err(format!("tcsetattr failed: {}", std::io::Error::last_os_error()));
            }
            Ok(Self { orig })
        }
    }

    impl Drop for RawModeGuard {
        fn drop(&mut self) {
            if RAW_ACTIVE.swap(false, Ordering::SeqCst) {
                unsafe {
                    libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &self.orig);
                }
            }
        }
    }
}

#[cfg(not(unix))]
mod raw_tty {
    pub struct RawModeGuard;

    impl RawModeGuard {
        pub fn enter() -> Result<Self, String> {
            Err("Raw TTY mode is only supported on Unix platforms".to_string())
        }
    }
}

use raw_tty::RawModeGuard;

fn redraw_tty_line(prompt: &str, chars: &[char], cursor: usize) {
    let text: String = chars.iter().collect();
    let mut out = io::stdout();
    let _ = write!(out, "\r\x1b[K{prompt}{text}");
    let tail = chars.len().saturating_sub(cursor);
    if tail > 0 {
        let _ = write!(out, "\x1b[{tail}D");
    }
    let _ = out.flush();
}

fn longest_common_prefix(items: &[String]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let mut prefix: Vec<char> = first.chars().collect();
    for item in &items[1..] {
        let cur: Vec<char> = item.chars().collect();
        let common = prefix
            .iter()
            .zip(cur.iter())
            .take_while(|(a, b)| a == b)
            .count();
        prefix.truncate(common);
    }
    prefix.into_iter().collect()
}

fn utf8_char_width(first_byte: u8) -> Option<usize> {
    match first_byte {
        0x00..=0x7F => Some(1),
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

fn read_tty_line(
    prompt: &str,
    history: &mut ReplHistory,
    session_name: &str,
) -> Result<Option<String>, String> {
    let _raw = RawModeGuard::enter()?;
    let mut stdin = io::stdin().lock();
    let mut chars: Vec<char> = Vec::new();
    let mut cursor: usize = 0;

    redraw_tty_line(prompt, &chars, cursor);

    let mut byte = [0u8; 1];
    loop {
        if stdin.read(&mut byte).map_err(|e| e.to_string())? == 0 {
            println!();
            return Ok(None);
        }
        match byte[0] {
            b'\t' => {
                let before_cursor: String = chars[..cursor].iter().collect();
                if let Ok(cands) = broker_complete(session_name, &before_cursor)
                    && !cands.is_empty()
                {
                    let replacement = if cands.len() == 1 {
                        cands[0].clone()
                    } else {
                        let lcp = longest_common_prefix(&cands);
                        if lcp.chars().count() > before_cursor.chars().count() {
                            lcp
                        } else {
                            println!();
                            println!("  {}", cands.join("  "));
                            redraw_tty_line(prompt, &chars, cursor);
                            continue;
                        }
                    };
                    let mut next: Vec<char> = replacement.chars().collect();
                    let new_cursor = next.len();
                    next.extend_from_slice(&chars[cursor..]);
                    chars = next;
                    cursor = new_cursor;
                    history.reset_cursor();
                    redraw_tty_line(prompt, &chars, cursor);
                }
            }
            b'\r' | b'\n' => {
                println!();
                return Ok(Some(chars.into_iter().collect()));
            }
            0x03 => {
                // Ctrl-C: cancel current line cleanly (ISIG cleared in raw mode)
                println!("^C");
                history.reset_cursor();
                return Ok(Some(String::new()));
            }
            0x04 => {
                // Ctrl-D: EOF on empty line
                if chars.is_empty() {
                    println!();
                    return Ok(None);
                }
            }
            0x01 => {
                // Ctrl-A: Home
                cursor = 0;
                redraw_tty_line(prompt, &chars, cursor);
            }
            0x05 => {
                // Ctrl-E: End
                cursor = chars.len();
                redraw_tty_line(prompt, &chars, cursor);
            }
            0x15 => {
                // Ctrl-U: Clear line
                chars.clear();
                cursor = 0;
                history.reset_cursor();
                redraw_tty_line(prompt, &chars, cursor);
            }
            0x7f | 0x08 => {
                // Backspace
                if cursor > 0 {
                    chars.remove(cursor - 1);
                    cursor -= 1;
                    history.reset_cursor();
                    redraw_tty_line(prompt, &chars, cursor);
                }
            }
            0x1b => {
                // Escape / CSI sequence (arrows, Home/End, Delete, multi-byte CSI)
                let mut lead = [0u8; 1];
                if stdin.read(&mut lead).unwrap_or(0) == 0 {
                    continue;
                }
                if lead[0] == b'[' {
                    let mut params = Vec::with_capacity(8);
                    let mut final_byte = None;
                    for _ in 0..16 {
                        let mut b = [0u8; 1];
                        if stdin.read(&mut b).unwrap_or(0) == 0 {
                            break;
                        }
                        if (0x40..=0x7E).contains(&b[0]) {
                            final_byte = Some(b[0]);
                            break;
                        }
                        params.push(b[0]);
                    }
                    match (params.as_slice(), final_byte) {
                        ([], Some(b'A')) => {
                            let cur_str: String = chars.iter().collect();
                            if let Some(recalled) = history.prev_entry(&cur_str) {
                                chars = recalled.chars().collect();
                                cursor = chars.len();
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        ([], Some(b'B')) => {
                            if let Some(recalled) = history.next_entry() {
                                chars = recalled.chars().collect();
                                cursor = chars.len();
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        ([], Some(b'C')) => {
                            if cursor < chars.len() {
                                cursor += 1;
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        ([], Some(b'D')) => {
                            if cursor > 0 {
                                cursor -= 1;
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        ([], Some(b'H')) => {
                            cursor = 0;
                            redraw_tty_line(prompt, &chars, cursor);
                        }
                        ([], Some(b'F')) => {
                            cursor = chars.len();
                            redraw_tty_line(prompt, &chars, cursor);
                        }
                        (b"3", Some(b'~')) => {
                            if cursor < chars.len() {
                                chars.remove(cursor);
                                history.reset_cursor();
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        _ => {}
                    }
                }
            }
            b if b >= 0x20 => {
                let Some(width) = utf8_char_width(b) else {
                    continue;
                };
                let mut buf = [0u8; 4];
                buf[0] = b;
                if width > 1 && stdin.read_exact(&mut buf[1..width]).is_err() {
                    continue;
                }
                if let Ok(s) = std::str::from_utf8(&buf[..width]) {
                    for ch in s.chars() {
                        chars.insert(cursor, ch);
                        cursor += 1;
                    }
                    history.reset_cursor();
                    redraw_tty_line(prompt, &chars, cursor);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn cmd_repl(args: &[String]) -> Result<(), String> {
    let (name, _win, rest) = parse_common_flags(args)?;
    if !rest.is_empty() {
        return Err(format!("Unknown repl flags: {rest:?}"));
    }

    let desc = read_session_file(&name)?;
    send_broker(&desc, BrokerCmd::Status)?;
    println!(
        "Connected to {} (session={:?}, pid={}). Use ↑/↓ for history, or .help / .history / .reset / .audit / .exit.",
        desc.app_name, desc.name, desc.app_pid
    );

    let mut history = ReplHistory::load_default();
    let is_tty = io::stdin().is_terminal();

    loop {
        let maybe_line = if cfg!(unix) && is_tty {
            read_tty_line("tul> ", &mut history, &name)?
        } else {
            print!("tul> ");
            let _ = io::stdout().flush();
            let mut line = String::new();
            let n = io::stdin()
                .lock()
                .read_line(&mut line)
                .map_err(|e| format!("stdin read error: {e}"))?;
            if n == 0 {
                println!();
                None
            } else {
                Some(line)
            }
        };

        let Some(line) = maybe_line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            ".exit" | ".quit" => break,
            ".history" => {
                for (idx, entry) in history.entries().iter().enumerate() {
                    println!("{:>3}  {entry}", idx + 1);
                }
            }
            ".reset" => match broker_repl_reset(&name) {
                Ok(()) => println!("REPL context reset."),
                Err(e) => eprintln!("✗ {e}"),
            },
            ".help" => match broker_eval(&name, "help()", None) {
                Ok(res) if !res.ok => {
                    eprintln!("✗ {}", res.error.unwrap_or_else(|| "help() failed".into()));
                }
                Ok(res) => println!("{}", res.formatted.trim_matches('"').replace("\\n", "\n")),
                Err(e) => eprintln!("✗ {e}"),
            },
            ".audit" => {
                history.push(trimmed);
                match broker_eval(&name, "await audit()", Some(15_000)) {
                    Ok(res) => print_repl_result(&res),
                    Err(e) => eprintln!("✗ {e}"),
                }
            }
            code => {
                history.push(code);
                match broker_eval(&name, code, None) {
                    Ok(res) => print_repl_result(&res),
                    Err(e) => eprintln!("✗ {e}"),
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_char_width_validates_lead_bytes() {
        assert_eq!(utf8_char_width(b'a'), Some(1));
        assert_eq!(utf8_char_width(0xC3), Some(2));
        assert_eq!(utf8_char_width(0xE2), Some(3));
        assert_eq!(utf8_char_width(0xF0), Some(4));
        // Continuation / overlong / invalid bytes must be rejected
        assert_eq!(utf8_char_width(0x80), None);
        assert_eq!(utf8_char_width(0xBF), None);
        assert_eq!(utf8_char_width(0xC0), None);
        assert_eq!(utf8_char_width(0xF5), None);
    }

    #[test]
    fn longest_common_prefix_handles_empty_and_shared() {
        assert_eq!(longest_common_prefix(&[]), "");
        let items = vec![
            "page.getById".to_string(),
            "page.getByText".to_string(),
            "page.getBounds".to_string(),
        ];
        assert_eq!(longest_common_prefix(&items), "page.getB");
    }
}
