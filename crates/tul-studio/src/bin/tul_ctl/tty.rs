use std::io::{self, BufRead, IsTerminal as _, Read, Write};
use std::process::{Command, Stdio};

use libdevtuls::{
    broker_complete, broker_eval, broker_repl_reset, read_session_file, send_broker, BrokerCmd,
    ReplHistory,
};

use crate::{parse_common_flags, print_repl_result};

struct RawModeGuard {
    saved_stty: String,
}

impl RawModeGuard {
    fn enter() -> Result<Self, String> {
        let out = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .map_err(|e| format!("stty -g failed: {e}"))?;
        if !out.status.success() {
            return Err("stty -g returned non-zero".to_string());
        }
        let saved_stty = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let status = Command::new("stty")
            .args(["-icanon", "-echo", "min", "1", "time", "0"])
            .stdin(Stdio::inherit())
            .status()
            .map_err(|e| format!("stty raw failed: {e}"))?;
        if !status.success() {
            return Err("stty raw returned non-zero".to_string());
        }
        Ok(Self { saved_stty })
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = Command::new("stty")
            .arg(&self.saved_stty)
            .stdin(Stdio::inherit())
            .status();
    }
}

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
                // Ctrl-C: cancel current line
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
                // Escape sequence (arrows, Home/End)
                let mut seq = [0u8; 2];
                if stdin.read(&mut seq[0..1]).unwrap_or(0) == 0 {
                    continue;
                }
                if seq[0] == b'[' {
                    if stdin.read(&mut seq[1..2]).unwrap_or(0) == 0 {
                        continue;
                    }
                    match seq[1] {
                        b'A' => {
                            let cur_str: String = chars.iter().collect();
                            if let Some(recalled) = history.prev_entry(&cur_str) {
                                chars = recalled.chars().collect();
                                cursor = chars.len();
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        b'B' => {
                            if let Some(recalled) = history.next_entry() {
                                chars = recalled.chars().collect();
                                cursor = chars.len();
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        b'C' => {
                            if cursor < chars.len() {
                                cursor += 1;
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        b'D' => {
                            if cursor > 0 {
                                cursor -= 1;
                                redraw_tty_line(prompt, &chars, cursor);
                            }
                        }
                        b'H' => {
                            cursor = 0;
                            redraw_tty_line(prompt, &chars, cursor);
                        }
                        b'F' => {
                            cursor = chars.len();
                            redraw_tty_line(prompt, &chars, cursor);
                        }
                        b'0'..=b'9' => {
                            // Consume tilde-terminated CSI sequences like Delete (\x1b[3~)
                            let mut extra = [0u8; 1];
                            let _ = stdin.read(&mut extra);
                            if seq[1] == b'3' && extra[0] == b'~' && cursor < chars.len() {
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
                // UTF-8 character assembly
                let width = if b < 0x80 {
                    1
                } else if b & 0xE0 == 0xC0 {
                    2
                } else if b & 0xF0 == 0xE0 {
                    3
                } else {
                    4
                };
                let mut buf = [0u8; 4];
                buf[0] = b;
                if width > 1 {
                    let _ = stdin.read_exact(&mut buf[1..width]);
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
        let maybe_line = if is_tty {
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
            ".help" => {
                let res = broker_eval(&name, "help()", None)?;
                println!("{}", res.formatted.trim_matches('"').replace("\\n", "\n"));
            }
            ".audit" => {
                history.push(trimmed);
                let res = broker_eval(&name, "await audit()", Some(15_000))?;
                print_repl_result(&res);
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

