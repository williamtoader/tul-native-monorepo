use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const MAX_SCROLLBACK_LINES: usize = 2_000;
const DEFAULT_COLS: usize = 120;
const DEFAULT_ROWS: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermColor {
    Default,
    Ansi(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermSpan {
    pub text: String,
    pub fg: TermColor,
    pub bg: TermColor,
    pub bold: bool,
    pub dim: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermSnapshot {
    pub lines: Vec<Vec<TermSpan>>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub in_alt_screen: bool,
    pub app_cursor_keys: bool,
    pub mouse_reporting: bool,
    pub sgr_mouse_mode: bool,
    pub alternate_scroll: bool,
}

pub fn encode_alt_scroll_event(up: bool, app_cursor_keys: bool) -> &'static [u8] {
    match (up, app_cursor_keys) {
        (true, true) => b"\x1bOA",
        (false, true) => b"\x1bOB",
        (true, false) => b"\x1b[A",
        (false, false) => b"\x1b[B",
    }
}

pub fn encode_mouse_event(
    button: u8,
    col1: usize,
    row1: usize,
    pressed: bool,
    sgr_mode: bool,
) -> Vec<u8> {
    let col1 = col1.max(1);
    let row1 = row1.max(1);
    if sgr_mode {
        let suffix = if pressed { 'M' } else { 'm' };
        format!("\x1b[<{button};{col1};{row1}{suffix}").into_bytes()
    } else {
        let cb = if pressed { button } else { 3 };
        vec![
            0x1b,
            b'[',
            b'M',
            32u8.saturating_add(cb),
            32u8.saturating_add(col1.min(223) as u8),
            32u8.saturating_add(row1.min(223) as u8),
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CellStyle {
    fg: TermColor,
    bg: TermColor,
    bold: bool,
    dim: bool,
    reverse: bool,
}

impl Default for CellStyle {
    fn default() -> Self {
        Self {
            fg: TermColor::Default,
            bg: TermColor::Default,
            bold: false,
            dim: false,
            reverse: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TermCell {
    ch: char,
    fg: TermColor,
    bg: TermColor,
    bold: bool,
    dim: bool,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg: TermColor::Default,
            bold: false,
            dim: false,
        }
    }
}

impl TermCell {
    fn blank_with_bg(bg: TermColor) -> Self {
        Self {
            ch: ' ',
            fg: TermColor::Default,
            bg,
            bold: false,
            dim: false,
        }
    }

    fn is_blank(&self) -> bool {
        self.ch == ' ' && self.bg == TermColor::Default && self.fg == TermColor::Default && !self.bold && !self.dim
    }
}

fn compress_cells(cells: &[TermCell]) -> Vec<TermSpan> {
    let last_non_blank = cells.iter().rposition(|c| !c.is_blank());
    let Some(end_idx) = last_non_blank else {
        return Vec::new();
    };
    let mut out: Vec<TermSpan> = Vec::new();
    for cell in &cells[..=end_idx] {
        if let Some(last) = out.last_mut()
            && last.fg == cell.fg
            && last.bg == cell.bg
            && last.bold == cell.bold
            && last.dim == cell.dim
        {
            last.text.push(cell.ch);
        } else {
            let mut text = String::new();
            text.push(cell.ch);
            out.push(TermSpan {
                text,
                fg: cell.fg,
                bg: cell.bg,
                bold: cell.bold,
                dim: cell.dim,
            });
        }
    }
    out
}

#[derive(Debug, Clone)]
struct ScreenBuffer {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<TermCell>>,
    cursor_row: usize,
    cursor_col: usize,
    scroll_top: usize,
    scroll_bottom: usize,
    saved_cursor: (usize, usize),
}

impl ScreenBuffer {
    fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            cells: vec![vec![TermCell::default(); cols]; rows],
            cursor_row: 0,
            cursor_col: 0,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            saved_cursor: (0, 0),
        }
    }

    fn resize(
        &mut self,
        cols: usize,
        rows: usize,
        mut scrollback: Option<&mut VecDeque<Vec<TermSpan>>>,
    ) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if rows < self.rows {
            let excess = (self.cursor_row + 1).saturating_sub(rows);
            if excess > 0 {
                let drain_count = excess.min(self.cells.len());
                for removed in self.cells.drain(0..drain_count) {
                    if let Some(ref mut sb) = scrollback {
                        sb.push_back(compress_cells(&removed));
                        while sb.len() > MAX_SCROLLBACK_LINES {
                            sb.pop_front();
                        }
                    }
                }
                self.cursor_row = self.cursor_row.saturating_sub(drain_count);
                self.saved_cursor.0 = self.saved_cursor.0.saturating_sub(drain_count);
            }
        }
        for row in &mut self.cells {
            row.resize(cols, TermCell::default());
        }
        self.cells.resize(rows, vec![TermCell::default(); cols]);
        self.cols = cols;
        self.rows = rows;
        self.cursor_row = self.cursor_row.min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.saved_cursor = (
            self.saved_cursor.0.min(rows - 1),
            self.saved_cursor.1.min(cols - 1),
        );
    }

    fn clear_all(&mut self, bg: TermColor) {
        let blank = TermCell::blank_with_bg(bg);
        for row in &mut self.cells {
            row.fill(blank);
        }
    }

    fn clear_below(&mut self, bg: TermColor) {
        self.clear_line(0, bg);
        let blank = TermCell::blank_with_bg(bg);
        for r in (self.cursor_row + 1)..self.rows {
            self.cells[r].fill(blank);
        }
    }

    fn clear_above(&mut self, bg: TermColor) {
        let blank = TermCell::blank_with_bg(bg);
        for r in 0..self.cursor_row {
            self.cells[r].fill(blank);
        }
        self.clear_line(1, bg);
    }

    fn clear_line(&mut self, mode: u16, bg: TermColor) {
        let r = self.cursor_row.min(self.rows - 1);
        let blank = TermCell::blank_with_bg(bg);
        match mode {
            0 => {
                for c in self.cursor_col..self.cols {
                    self.cells[r][c] = blank;
                }
            }
            1 => {
                let end = (self.cursor_col + 1).min(self.cols);
                for c in 0..end {
                    self.cells[r][c] = blank;
                }
            }
            _ => self.cells[r].fill(blank),
        }
    }

    fn scroll_up_region(
        &mut self,
        n: usize,
        bg: TermColor,
        mut scrollback: Option<&mut VecDeque<Vec<TermSpan>>>,
    ) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom {
            return;
        }
        let blank = TermCell::blank_with_bg(bg);
        let count = n.min(bottom - top + 1);
        for _ in 0..count {
            let removed = self.cells.remove(top);
            if top == 0
                && let Some(ref mut sb) = scrollback
            {
                sb.push_back(compress_cells(&removed));
                while sb.len() > MAX_SCROLLBACK_LINES {
                    sb.pop_front();
                }
            }
            self.cells.insert(bottom, vec![blank; self.cols]);
        }
    }

    fn scroll_down_region(&mut self, n: usize, bg: TermColor) {
        let top = self.scroll_top.min(self.rows - 1);
        let bottom = self.scroll_bottom.min(self.rows - 1);
        if top > bottom {
            return;
        }
        let blank = TermCell::blank_with_bg(bg);
        let count = n.min(bottom - top + 1);
        for _ in 0..count {
            self.cells.remove(bottom);
            self.cells.insert(top, vec![blank; self.cols]);
        }
    }

    fn insert_lines(&mut self, n: usize, bg: TermColor) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let saved_top = self.scroll_top;
        self.scroll_top = self.cursor_row;
        self.scroll_down_region(n, bg);
        self.scroll_top = saved_top;
    }

    fn delete_lines(&mut self, n: usize, bg: TermColor) {
        if self.cursor_row < self.scroll_top || self.cursor_row > self.scroll_bottom {
            return;
        }
        let saved_top = self.scroll_top;
        self.scroll_top = self.cursor_row;
        self.scroll_up_region(n, bg, None);
        self.scroll_top = saved_top;
    }

    fn insert_chars(&mut self, n: usize, bg: TermColor) {
        let r = self.cursor_row.min(self.rows - 1);
        let c = self.cursor_col.min(self.cols - 1);
        let blank = TermCell::blank_with_bg(bg);
        let count = n.min(self.cols - c);
        for _ in 0..count {
            self.cells[r].pop();
            self.cells[r].insert(c, blank);
        }
    }

    fn delete_chars(&mut self, n: usize, bg: TermColor) {
        let r = self.cursor_row.min(self.rows - 1);
        let c = self.cursor_col.min(self.cols - 1);
        let blank = TermCell::blank_with_bg(bg);
        let count = n.min(self.cols - c);
        for _ in 0..count {
            self.cells[r].remove(c);
            self.cells[r].push(blank);
        }
    }

    fn erase_chars(&mut self, n: usize, bg: TermColor) {
        let r = self.cursor_row.min(self.rows - 1);
        let c = self.cursor_col.min(self.cols - 1);
        let blank = TermCell::blank_with_bg(bg);
        let end = (c + n).min(self.cols);
        for col in c..end {
            self.cells[r][col] = blank;
        }
    }

    fn newline(&mut self, bg: TermColor, scrollback: Option<&mut VecDeque<Vec<TermSpan>>>) {
        if self.cursor_row == self.scroll_bottom {
            self.scroll_up_region(1, bg, scrollback);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    fn reverse_index(&mut self, bg: TermColor) {
        if self.cursor_row == self.scroll_top {
            self.scroll_down_region(1, bg);
        } else {
            self.cursor_row = self.cursor_row.saturating_sub(1);
        }
    }

    fn put_char(&mut self, ch: char, style: CellStyle, scrollback: Option<&mut VecDeque<Vec<TermSpan>>>) {
        if self.cursor_col >= self.cols {
            self.cursor_col = 0;
            self.newline(style.bg, scrollback);
        }
        let (fg, bg) = if style.reverse {
            (style.bg, style.fg)
        } else {
            (style.fg, style.bg)
        };
        self.cells[self.cursor_row][self.cursor_col] = TermCell {
            ch,
            fg,
            bg,
            bold: style.bold,
            dim: style.dim,
        };
        self.cursor_col += 1;
    }
}

fn map_dec_line_drawing(ch: char) -> char {
    match ch {
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'q' => '─',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'a' => '▒',
        '`' => '◆',
        'f' => '°',
        'g' => '±',
        '~' => '·',
        _ => ch,
    }
}

#[derive(Debug)]
pub struct TerminalGrid {
    main: ScreenBuffer,
    alt: ScreenBuffer,
    in_alt_screen: bool,
    scrollback: VecDeque<Vec<TermSpan>>,
    cursor_visible: bool,
    dec_line_drawing: bool,
    app_cursor_keys: bool,
    /// Bitmask of enabled mouse tracking modes: bit 0 = 1000, bit 1 = 1002, bit 2 = 1003.
    mouse_modes: u8,
    sgr_mouse_mode: bool,
    alternate_scroll: bool,
    style: CellStyle,
    esc_buf: Vec<u8>,
    in_escape: bool,
    esc_charset_g0: bool,
    in_osc: bool,
    osc_esc: bool,
    utf8_pending: Vec<u8>,
    last_char: Option<char>,
}

impl Default for TerminalGrid {
    fn default() -> Self {
        Self {
            main: ScreenBuffer::new(DEFAULT_COLS, DEFAULT_ROWS),
            alt: ScreenBuffer::new(DEFAULT_COLS, DEFAULT_ROWS),
            in_alt_screen: false,
            scrollback: VecDeque::new(),
            cursor_visible: true,
            dec_line_drawing: false,
            app_cursor_keys: false,
            mouse_modes: 0,
            sgr_mouse_mode: false,
            alternate_scroll: true,
            style: CellStyle::default(),
            esc_buf: Vec::new(),
            in_escape: false,
            esc_charset_g0: false,
            in_osc: false,
            osc_esc: false,
            utf8_pending: Vec::new(),
            last_char: None,
        }
    }
}

impl TerminalGrid {
    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.main.resize(cols, rows, Some(&mut self.scrollback));
        self.alt.resize(cols, rows, None);
    }

    pub fn clear(&mut self) {
        if self.in_alt_screen {
            self.alt.clear_all(self.style.bg);
            self.alt.cursor_row = 0;
            self.alt.cursor_col = 0;
        } else {
            self.scrollback.clear();
            self.main.clear_all(self.style.bg);
            self.main.cursor_row = 0;
            self.main.cursor_col = 0;
        }
    }

    pub fn cursor_col(&self) -> usize {
        if self.in_alt_screen {
            self.alt.cursor_col
        } else {
            self.main.cursor_col
        }
    }

    pub fn snapshot(&self) -> TermSnapshot {
        if self.in_alt_screen {
            let lines = self.alt.cells.iter().map(|r| compress_cells(r)).collect();
            return TermSnapshot {
                lines,
                cursor_row: self.alt.cursor_row,
                cursor_col: self.alt.cursor_col,
                cursor_visible: self.cursor_visible,
                in_alt_screen: true,
                app_cursor_keys: self.app_cursor_keys,
                mouse_reporting: self.mouse_modes != 0,
                sgr_mouse_mode: self.sgr_mouse_mode,
                alternate_scroll: self.alternate_scroll,
            };
        }

        let last_non_empty = self
            .main
            .cells
            .iter()
            .rposition(|r| r.iter().any(|c| !c.is_blank()))
            .unwrap_or(0);
        let used_rows = last_non_empty.max(self.main.cursor_row) + 1;
        let mut lines = Vec::with_capacity(self.scrollback.len() + used_rows);
        lines.extend(self.scrollback.iter().cloned());
        for row in &self.main.cells[..used_rows] {
            lines.push(compress_cells(row));
        }
        TermSnapshot {
            lines,
            cursor_row: self.scrollback.len() + self.main.cursor_row,
            cursor_col: self.main.cursor_col,
            cursor_visible: self.cursor_visible,
            in_alt_screen: false,
            app_cursor_keys: self.app_cursor_keys,
            mouse_reporting: self.mouse_modes != 0,
            sgr_mouse_mode: self.sgr_mouse_mode,
            alternate_scroll: self.alternate_scroll,
        }
    }

    pub fn all_lines(&self) -> Vec<Vec<TermSpan>> {
        self.snapshot().lines
    }

    pub fn plain_text(&self) -> String {
        let snap = self.snapshot();
        let mut out = String::new();
        for (idx, line) in snap.lines.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            for span in line {
                out.push_str(&span.text);
            }
        }
        out
    }

    fn parse_csi_nums(params: &str) -> Vec<u16> {
        if params.is_empty() {
            return Vec::new();
        }
        params
            .split(';')
            .map(|p| p.parse::<u16>().unwrap_or(0))
            .collect()
    }

    fn param_or(nums: &[u16], idx: usize, default: usize) -> usize {
        nums.get(idx)
            .copied()
            .filter(|&v| v > 0)
            .map(|v| v as usize)
            .unwrap_or(default)
    }

    fn set_private_mode(&mut self, params: &str, enable: bool) {
        let stripped = params.trim_start_matches('?');
        for part in stripped.split(';') {
            let Ok(code) = part.parse::<u16>() else {
                continue;
            };
            match code {
                1 => self.app_cursor_keys = enable,
                25 => self.cursor_visible = enable,
                1000 => {
                    if enable {
                        self.mouse_modes |= 0b001;
                    } else {
                        self.mouse_modes &= !0b001;
                    }
                }
                1002 => {
                    if enable {
                        self.mouse_modes |= 0b010;
                    } else {
                        self.mouse_modes &= !0b010;
                    }
                }
                1003 => {
                    if enable {
                        self.mouse_modes |= 0b100;
                    } else {
                        self.mouse_modes &= !0b100;
                    }
                }
                1006 => self.sgr_mouse_mode = enable,
                1007 => self.alternate_scroll = enable,
                47 | 1047 | 1049 => {
                    if enable {
                        if code == 1049 {
                            self.main.saved_cursor = (self.main.cursor_row, self.main.cursor_col);
                        }
                        self.in_alt_screen = true;
                        self.alt.clear_all(TermColor::Default);
                        self.alt.cursor_row = 0;
                        self.alt.cursor_col = 0;
                        self.alt.scroll_top = 0;
                        self.alt.scroll_bottom = self.alt.rows.saturating_sub(1);
                    } else {
                        self.in_alt_screen = false;
                        self.mouse_modes = 0;
                        self.sgr_mouse_mode = false;
                        if code == 1049 {
                            self.main.cursor_row =
                                self.main.saved_cursor.0.min(self.main.rows.saturating_sub(1));
                            self.main.cursor_col =
                                self.main.saved_cursor.1.min(self.main.cols.saturating_sub(1));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_csi(&mut self, params: &str, final_byte: u8) {
        if params.starts_with('?') {
            match final_byte {
                b'h' => self.set_private_mode(params, true),
                b'l' => self.set_private_mode(params, false),
                _ => {}
            }
            return;
        }
        if params.starts_with('>') || params.starts_with('<') || params.starts_with('=') {
            return;
        }

        let nums = Self::parse_csi_nums(params);
        let in_alt = self.in_alt_screen;
        let active_bg = self.style.bg;
        let sb = if in_alt { None } else { Some(&mut self.scrollback) };
        let screen = if in_alt { &mut self.alt } else { &mut self.main };

        match final_byte {
            b'm' => self.apply_sgr(params),
            b'b' => {
                if let Some(ch) = self.last_char {
                    let n = Self::param_or(&nums, 0, 1).min(512);
                    let mut sb_opt = sb;
                    for _ in 0..n {
                        screen.put_char(ch, self.style, sb_opt.as_deref_mut());
                    }
                }
            }
            b'H' | b'f' => {
                let row1 = Self::param_or(&nums, 0, 1);
                let col1 = Self::param_or(&nums, 1, 1);
                screen.cursor_row = (row1 - 1).min(screen.rows - 1);
                screen.cursor_col = (col1 - 1).min(screen.cols - 1);
            }
            b'A' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_row = screen.cursor_row.saturating_sub(n);
            }
            b'B' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_row = (screen.cursor_row + n).min(screen.rows - 1);
            }
            b'C' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_col = (screen.cursor_col + n).min(screen.cols - 1);
            }
            b'D' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_col = screen.cursor_col.saturating_sub(n);
            }
            b'E' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_row = (screen.cursor_row + n).min(screen.rows - 1);
                screen.cursor_col = 0;
            }
            b'F' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.cursor_row = screen.cursor_row.saturating_sub(n);
                screen.cursor_col = 0;
            }
            b'G' => {
                let col1 = Self::param_or(&nums, 0, 1);
                screen.cursor_col = (col1 - 1).min(screen.cols - 1);
            }
            b'd' => {
                let row1 = Self::param_or(&nums, 0, 1);
                screen.cursor_row = (row1 - 1).min(screen.rows - 1);
            }
            b's' => {
                screen.saved_cursor = (screen.cursor_row, screen.cursor_col);
            }
            b'u' => {
                screen.cursor_row = screen.saved_cursor.0.min(screen.rows - 1);
                screen.cursor_col = screen.saved_cursor.1.min(screen.cols - 1);
            }
            b'r' => {
                let top1 = Self::param_or(&nums, 0, 1);
                let bot1 = Self::param_or(&nums, 1, screen.rows);
                let top = (top1 - 1).min(screen.rows - 1);
                let bot = (bot1 - 1).min(screen.rows - 1);
                if top < bot {
                    screen.scroll_top = top;
                    screen.scroll_bottom = bot;
                } else {
                    screen.scroll_top = 0;
                    screen.scroll_bottom = screen.rows - 1;
                }
                screen.cursor_row = 0;
                screen.cursor_col = 0;
            }
            b'S' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.scroll_up_region(n, active_bg, sb);
            }
            b'T' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.scroll_down_region(n, active_bg);
            }
            b'L' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.insert_lines(n, active_bg);
            }
            b'M' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.delete_lines(n, active_bg);
            }
            b'@' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.insert_chars(n, active_bg);
            }
            b'P' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.delete_chars(n, active_bg);
            }
            b'X' => {
                let n = Self::param_or(&nums, 0, 1);
                screen.erase_chars(n, active_bg);
            }
            b'J' => match nums.first().copied().unwrap_or(0) {
                0 => screen.clear_below(active_bg),
                1 => screen.clear_above(active_bg),
                2 | 3 => {
                    screen.clear_all(active_bg);
                    if !in_alt && nums.first().copied() == Some(3) {
                        self.scrollback.clear();
                    }
                }
                _ => {}
            },
            b'K' => {
                let mode = nums.first().copied().unwrap_or(0);
                screen.clear_line(mode, active_bg);
            }
            _ => {}
        }
    }

    fn apply_sgr(&mut self, params: &str) {
        if params.is_empty() {
            self.style = CellStyle::default();
            return;
        }
        let nums: Vec<u16> = params
            .split(';')
            .map(|p| p.parse::<u16>().unwrap_or(0))
            .collect();
        let mut i = 0;
        while i < nums.len() {
            match nums[i] {
                0 => self.style = CellStyle::default(),
                1 => self.style.bold = true,
                2 => self.style.dim = true,
                7 => self.style.reverse = true,
                22 => {
                    self.style.bold = false;
                    self.style.dim = false;
                }
                27 => self.style.reverse = false,
                30..=37 => self.style.fg = TermColor::Ansi((nums[i] - 30) as u8),
                39 => self.style.fg = TermColor::Default,
                90..=97 => self.style.fg = TermColor::Ansi((nums[i] - 90 + 8) as u8),
                40..=47 => self.style.bg = TermColor::Ansi((nums[i] - 40) as u8),
                49 => self.style.bg = TermColor::Default,
                100..=107 => self.style.bg = TermColor::Ansi((nums[i] - 100 + 8) as u8),
                38 => {
                    if i + 2 < nums.len() && nums[i + 1] == 5 {
                        self.style.fg = TermColor::Ansi(nums[i + 2].min(255) as u8);
                        i += 2;
                    } else if i + 4 < nums.len() && nums[i + 1] == 2 {
                        self.style.fg = TermColor::Rgb(
                            nums[i + 2].min(255) as u8,
                            nums[i + 3].min(255) as u8,
                            nums[i + 4].min(255) as u8,
                        );
                        i += 4;
                    }
                }
                48 => {
                    if i + 2 < nums.len() && nums[i + 1] == 5 {
                        self.style.bg = TermColor::Ansi(nums[i + 2].min(255) as u8);
                        i += 2;
                    } else if i + 4 < nums.len() && nums[i + 1] == 2 {
                        self.style.bg = TermColor::Rgb(
                            nums[i + 2].min(255) as u8,
                            nums[i + 3].min(255) as u8,
                            nums[i + 4].min(255) as u8,
                        );
                        i += 4;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut combined = std::mem::take(&mut self.utf8_pending);
        combined.extend_from_slice(bytes);
        let mut idx = 0;
        while idx < combined.len() {
            match std::str::from_utf8(&combined[idx..]) {
                Ok(valid) => {
                    for ch in valid.chars() {
                        self.feed_char(ch);
                    }
                    idx = combined.len();
                }
                Err(err) => {
                    let valid_end = idx + err.valid_up_to();
                    if valid_end > idx {
                        if let Ok(valid) = std::str::from_utf8(&combined[idx..valid_end]) {
                            for ch in valid.chars() {
                                self.feed_char(ch);
                            }
                        }
                        idx = valid_end;
                    }
                    if let Some(err_len) = err.error_len() {
                        self.feed_char('\u{FFFD}');
                        idx += err_len;
                    } else {
                        self.utf8_pending.extend_from_slice(&combined[idx..]);
                        break;
                    }
                }
            }
        }
    }

    fn feed_char(&mut self, ch: char) {
        let b = ch as u32;
            if self.in_osc {
                if b == 0x07 {
                    self.in_osc = false;
                    self.osc_esc = false;
                } else if self.osc_esc && ch == '\\' {
                    self.in_osc = false;
                    self.osc_esc = false;
                } else {
                    self.osc_esc = b == 0x1b;
                }
                return;
            }
            if self.esc_charset_g0 {
                self.esc_charset_g0 = false;
                self.dec_line_drawing = ch == '0';
                return;
            }
            if self.in_escape {
                if self.esc_buf.is_empty() {
                    match ch {
                        '[' => self.esc_buf.push(b'['),
                        ']' => {
                            self.in_escape = false;
                            self.in_osc = true;
                            self.osc_esc = false;
                        }
                        '(' | ')' => {
                            self.in_escape = false;
                            self.esc_charset_g0 = ch == '(';
                        }
                        '7' => {
                            self.in_escape = false;
                            let screen = if self.in_alt_screen {
                                &mut self.alt
                            } else {
                                &mut self.main
                            };
                            screen.saved_cursor = (screen.cursor_row, screen.cursor_col);
                        }
                        '8' => {
                            self.in_escape = false;
                            let screen = if self.in_alt_screen {
                                &mut self.alt
                            } else {
                                &mut self.main
                            };
                            screen.cursor_row =
                                screen.saved_cursor.0.min(screen.rows - 1);
                            screen.cursor_col =
                                screen.saved_cursor.1.min(screen.cols - 1);
                        }
                        'M' => {
                            self.in_escape = false;
                            let bg = self.style.bg;
                            let screen = if self.in_alt_screen {
                                &mut self.alt
                            } else {
                                &mut self.main
                            };
                            screen.reverse_index(bg);
                        }
                        'D' => {
                            self.in_escape = false;
                            let bg = self.style.bg;
                            let sb = if self.in_alt_screen {
                                None
                            } else {
                                Some(&mut self.scrollback)
                            };
                            let screen = if self.in_alt_screen {
                                &mut self.alt
                            } else {
                                &mut self.main
                            };
                            screen.newline(bg, sb);
                        }
                        'E' => {
                            self.in_escape = false;
                            let bg = self.style.bg;
                            let sb = if self.in_alt_screen {
                                None
                            } else {
                                Some(&mut self.scrollback)
                            };
                            let screen = if self.in_alt_screen {
                                &mut self.alt
                            } else {
                                &mut self.main
                            };
                            screen.cursor_col = 0;
                            screen.newline(bg, sb);
                        }
                        _ => {
                            self.in_escape = false;
                        }
                    }
                    return;
                }
                if (0x40..=0x7e).contains(&b) {
                    let params = String::from_utf8_lossy(&self.esc_buf[1..]).to_string();
                    self.apply_csi(&params, b as u8);
                    self.esc_buf.clear();
                    self.in_escape = false;
                } else if self.esc_buf.len() < 64 && ch.is_ascii() {
                    self.esc_buf.push(b as u8);
                } else {
                    self.esc_buf.clear();
                    self.in_escape = false;
                }
                return;
            }

            let in_alt = self.in_alt_screen;
            match ch {
                '\x1b' => {
                    self.in_escape = true;
                    self.esc_buf.clear();
                }
                '\n' => {
                    let bg = self.style.bg;
                    let sb = if in_alt { None } else { Some(&mut self.scrollback) };
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    screen.newline(bg, sb);
                }
                '\r' => {
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    screen.cursor_col = 0;
                }
                '\x08' => {
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    screen.cursor_col = screen.cursor_col.saturating_sub(1);
                }
                '\x7f' => {
                    let bg = self.style.bg;
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    if screen.cursor_col > 0 {
                        screen.cursor_col -= 1;
                        screen.delete_chars(1, bg);
                    }
                }
                '\t' => {
                    let sb = if in_alt { None } else { Some(&mut self.scrollback) };
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    let next_tab = ((screen.cursor_col / 8) + 1) * 8;
                    let spaces = (next_tab - screen.cursor_col).max(1).min(8);
                    let mut sb_opt = sb;
                    for _ in 0..spaces {
                        screen.put_char(' ', self.style, sb_opt.as_deref_mut());
                    }
                }
                _ if b < 0x20 => {}
                _ => {
                    let mapped = if self.dec_line_drawing {
                        map_dec_line_drawing(ch)
                    } else {
                        ch
                    };
                    self.last_char = Some(mapped);
                    let sb = if in_alt { None } else { Some(&mut self.scrollback) };
                    let screen = if in_alt { &mut self.alt } else { &mut self.main };
                    screen.put_char(mapped, self.style, sb);
                }
            }
    }
}

pub struct PtySession {
    pub id: String,
    pub title: String,
    pub command_line: String,
    grid: Arc<Mutex<TerminalGrid>>,
    dirty: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
    exit_code: Arc<Mutex<Option<i32>>>,
    wake_tx: async_channel::Sender<()>,
    wake_rx: async_channel::Receiver<()>,
    #[cfg(unix)]
    master_fd: i32,
    #[cfg(not(unix))]
    stdin: Option<std::process::ChildStdin>,
    child: Option<Child>,
}

impl PtySession {
    pub fn spawn_shell(
        id: String,
        title: String,
        cwd: PathBuf,
        cols: u16,
        rows: u16,
    ) -> Result<Self, String> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
        let args = vec!["-l".to_string()];
        Self::spawn_command(id, title, &shell, &args, cwd, &BTreeMap::new(), cols, rows)
    }

    #[cfg(unix)]
    pub fn spawn_command(
        id: String,
        title: String,
        program: &str,
        args: &[String],
        cwd: PathBuf,
        env: &BTreeMap<String, String>,
        cols: u16,
        rows: u16,
    ) -> Result<Self, String> {
        use std::os::unix::io::FromRawFd;
        use std::os::unix::process::CommandExt;

        let mut master_fd: libc::c_int = -1;
        let mut slave_fd: libc::c_int = -1;
        let mut ws = libc::winsize {
            ws_row: rows.max(4),
            ws_col: cols.max(20),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let rc = unsafe {
            libc::openpty(
                &mut master_fd,
                &mut slave_fd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut ws,
            )
        };
        if rc != 0 {
            return Err(format!(
                "openpty failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut cmd = Command::new(program);
        cmd.args(args);
        if cwd.is_dir() {
            cmd.current_dir(&cwd);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in env {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                let _ = libc::ioctl(slave_fd, libc::TIOCSCTTY as _, 0);
                if libc::dup2(slave_fd, 0) == -1
                    || libc::dup2(slave_fd, 1) == -1
                    || libc::dup2(slave_fd, 2) == -1
                {
                    return Err(std::io::Error::last_os_error());
                }
                if slave_fd > 2 {
                    libc::close(slave_fd);
                }
                if master_fd > 2 {
                    libc::close(master_fd);
                }
                Ok(())
            });
        }

        let child = match cmd.spawn() {
            Ok(c) => {
                unsafe {
                    libc::close(slave_fd);
                }
                c
            }
            Err(e) => {
                unsafe {
                    libc::close(slave_fd);
                    libc::close(master_fd);
                }
                return Err(format!("Failed to spawn {program}: {e}"));
            }
        };

        let reader_fd = unsafe { libc::dup(master_fd) };
        if reader_fd < 0 {
            unsafe {
                libc::close(master_fd);
            }
            return Err("Failed to dup PTY master fd".to_string());
        }

        let mut initial_grid = TerminalGrid::default();
        initial_grid.resize(cols.max(20) as usize, rows.max(4) as usize);
        let grid = Arc::new(Mutex::new(initial_grid));
        let dirty = Arc::new(AtomicBool::new(true));
        let exited = Arc::new(AtomicBool::new(false));
        let exit_code = Arc::new(Mutex::new(None));
        let (wake_tx, wake_rx) = async_channel::bounded(1);

        let grid_bg = Arc::clone(&grid);
        let dirty_bg = Arc::clone(&dirty);
        let exited_bg = Arc::clone(&exited);
        let wake_tx_bg = wake_tx.clone();
        let thread_name = format!("tul-pty-read-{id}");
        std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                let mut file = unsafe { std::fs::File::from_raw_fd(reader_fd) };
                let mut buf = [0u8; 4096];
                loop {
                    match file.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Ok(mut g) = grid_bg.lock() {
                                g.feed(&buf[..n]);
                            }
                            dirty_bg.store(true, Ordering::Release);
                            let _ = wake_tx_bg.try_send(());
                        }
                        Err(_) => break,
                    }
                }
                exited_bg.store(true, Ordering::Release);
                dirty_bg.store(true, Ordering::Release);
                let _ = wake_tx_bg.try_send(());
            })
            .ok();

        let command_line = if args.is_empty() {
            program.to_string()
        } else {
            format!("{program} {}", args.join(" "))
        };

        Ok(Self {
            id,
            title,
            command_line,
            grid,
            dirty,
            exited,
            exit_code,
            wake_tx,
            wake_rx,
            master_fd,
            child: Some(child),
        })
    }

    pub fn write_bytes(&self, data: &[u8]) -> Result<(), String> {
        #[cfg(unix)]
        {
            if self.master_fd < 0 {
                return Err("PTY closed".to_string());
            }
            let mut offset = 0;
            while offset < data.len() {
                let n = unsafe {
                    libc::write(
                        self.master_fd,
                        data[offset..].as_ptr() as *const libc::c_void,
                        data.len() - offset,
                    )
                };
                if n <= 0 {
                    return Err(format!(
                        "PTY write failed: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                offset += n as usize;
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = data;
            Err("PTY unsupported on non-unix".to_string())
        }
    }

    pub fn send_line(&self, line: &str) -> Result<(), String> {
        let mut payload = line.as_bytes().to_vec();
        payload.push(b'\r');
        self.write_bytes(&payload)
    }

    pub fn send_ctrl_c(&self) -> Result<(), String> {
        self.write_bytes(&[0x03])
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Ok(mut g) = self.grid.lock() {
            g.resize(cols.max(20) as usize, rows.max(4) as usize);
        }
        #[cfg(unix)]
        if self.master_fd >= 0 {
            let ws = libc::winsize {
                ws_row: rows.max(4),
                ws_col: cols.max(20),
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            unsafe {
                libc::ioctl(self.master_fd, libc::TIOCSWINSZ as _, &ws);
            }
        }
        self.dirty.store(true, Ordering::Release);
        let _ = self.wake_tx.try_send(());
    }

    pub fn subscribe_wake(&self) -> async_channel::Receiver<()> {
        self.wake_rx.clone()
    }

    pub fn poll_child_exit(&mut self) {
        if let Some(ref mut child) = self.child
            && let Ok(Some(status)) = child.try_wait()
        {
            if let Ok(mut code) = self.exit_code.lock() {
                *code = status.code();
            }
            self.exited.store(true, Ordering::Release);
            self.dirty.store(true, Ordering::Release);
            self.child = None;
        }
    }

    pub fn is_running(&self) -> bool {
        !self.exited.load(Ordering::Acquire)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code.lock().ok().and_then(|g| *g)
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.grid.lock() {
            g.clear();
        }
        self.dirty.store(true, Ordering::Release);
        let _ = self.wake_tx.try_send(());
    }

    pub fn lines(&self) -> Vec<Vec<TermSpan>> {
        self.grid
            .lock()
            .map(|g| g.all_lines())
            .unwrap_or_default()
    }

    pub fn snapshot(&self) -> TermSnapshot {
        self.grid
            .lock()
            .map(|g| g.snapshot())
            .unwrap_or_default()
    }

    pub fn plain_text(&self) -> String {
        self.grid
            .lock()
            .map(|g| g.plain_text())
            .unwrap_or_default()
    }

    pub fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.exited.store(true, Ordering::Release);
        #[cfg(unix)]
        if self.master_fd >= 0 {
            unsafe {
                libc::close(self.master_fd);
            }
            self.master_fd = -1;
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.kill();
    }
}

pub struct TerminalManager {
    pub sessions: Vec<PtySession>,
    pub active_id: Option<String>,
    next_seq: u64,
    last_cols: u16,
    last_rows: u16,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self {
            sessions: Vec::new(),
            active_id: None,
            next_seq: 0,
            last_cols: DEFAULT_COLS as u16,
            last_rows: DEFAULT_ROWS as u16,
        }
    }
}

impl TerminalManager {
    pub fn new_shell(&mut self, cwd: PathBuf) -> Result<String, String> {
        self.next_seq += 1;
        let id = format!("term-{}", self.next_seq);
        let title = format!("Shell {}", self.next_seq);
        let session = PtySession::spawn_shell(
            id.clone(),
            title,
            cwd,
            self.last_cols.max(20),
            self.last_rows.max(4),
        )?;
        self.sessions.push(session);
        self.active_id = Some(id.clone());
        Ok(id)
    }

    pub fn spawn_command(
        &mut self,
        title: String,
        program: &str,
        args: &[String],
        cwd: PathBuf,
        env: &BTreeMap<String, String>,
    ) -> Result<String, String> {
        self.next_seq += 1;
        let id = format!("term-{}", self.next_seq);
        let session = PtySession::spawn_command(
            id.clone(),
            title,
            program,
            args,
            cwd,
            env,
            self.last_cols.max(20),
            self.last_rows.max(4),
        )?;
        self.sessions.push(session);
        self.active_id = Some(id.clone());
        Ok(id)
    }

    pub fn resize_all(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        self.last_cols = cols;
        self.last_rows = rows;
        for s in &self.sessions {
            s.resize(cols, rows);
        }
    }

    pub fn resize_session(&mut self, id: &str, cols: u16, rows: u16) {
        let cols = cols.max(20);
        let rows = rows.max(4);
        self.last_cols = cols;
        self.last_rows = rows;
        if let Some(s) = self.session_by_id(id) {
            s.resize(cols, rows);
        }
    }

    pub fn wake_receiver_for(&self, id: &str) -> Option<async_channel::Receiver<()>> {
        self.session_by_id(id).map(|s| s.subscribe_wake())
    }

    pub fn active_session(&self) -> Option<&PtySession> {
        let active = self.active_id.as_deref()?;
        self.sessions.iter().find(|s| s.id == active)
    }

    pub fn session_by_id(&self, id: &str) -> Option<&PtySession> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn set_active(&mut self, id: &str) {
        if self.sessions.iter().any(|s| s.id == id) {
            self.active_id = Some(id.to_string());
        }
    }

    pub fn close_session(&mut self, id: &str) {
        if let Some(pos) = self.sessions.iter().position(|s| s.id == id) {
            let mut removed = self.sessions.remove(pos);
            removed.kill();
            if self.active_id.as_deref() == Some(id) {
                self.active_id = self.sessions.last().map(|s| s.id.clone());
            }
        }
    }

    pub fn poll_dirty(&mut self) -> bool {
        let mut any_dirty = false;
        for s in &mut self.sessions {
            s.poll_child_exit();
            if s.take_dirty() {
                any_dirty = true;
            }
        }
        any_dirty
    }

    pub fn shutdown_all(&mut self) {
        for mut s in self.sessions.drain(..) {
            s.kill();
        }
        self.active_id = None;
    }

    pub fn snapshot_json(&self) -> serde_json::Value {
        let sessions: Vec<_> = self
            .sessions
            .iter()
            .map(|s| {
                let text = s.plain_text();
                let tail_lines: Vec<&str> = text
                    .lines()
                    .rev()
                    .take(24)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                serde_json::json!({
                    "id": s.id,
                    "title": s.title,
                    "command": s.command_line,
                    "running": s.is_running(),
                    "exit_code": s.exit_code(),
                    "tail": tail_lines,
                })
            })
            .collect();
        serde_json::json!({
            "active_id": self.active_id,
            "sessions": sessions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_grid_parses_colors_carriage_return_backspace_and_osc() {
        let mut grid = TerminalGrid::default();
        grid.feed(b"\x1b]0;Window Title\x07");
        grid.feed(b"\x1b[1;32mOK\x1b[0m: build\r\x1b[36mDone\x1b[0mx\x08!\x1b[K\r\nnext");
        let lines = grid.all_lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(grid.plain_text(), "Done!\nnext");
        assert_eq!(lines[0][0].fg, TermColor::Ansi(6));
    }

    #[test]
    fn p10k_left_and_right_prompt_with_256_bg_and_csi_cursor_forward() {
        let mut grid = TerminalGrid::default();
        grid.feed(
            b"\x1b[48;5;31;38;5;255m madnerd \x1b[48;5;238;38;5;31m\xee\x82\xb0\x1b[38;5;250m tul-native \x1b[0m\x1b[10C\x1b[48;5;238;38;5;255m main \x1b[0m\r\x1b[21Cls",
        );
        let text = grid.plain_text();
        assert!(text.contains("madnerd"), "left prompt missing: {text:?}");
        assert!(text.contains("tul-native"), "dir segment missing: {text:?}");
        assert!(text.contains("main"), "right prompt missing: {text:?}");
        assert!(text.contains("ls"), "typed input missing: {text:?}");
        assert_eq!(grid.cursor_col(), 23);
        let line = &grid.all_lines()[0];
        assert_eq!(line[0].bg, TermColor::Ansi(31));
    }

    #[test]
    fn alt_screen_and_2d_cursor_positioning_for_tui_apps() {
        let mut grid = TerminalGrid::default();
        grid.feed(b"shell-prompt$ ");
        grid.feed(b"\x1b[?1049h");
        grid.feed(b"\x1b[1;1H\x1b(0lqqk\x1b(B");
        grid.feed(b"\x1b[1;40H\x1b(0lqqk\x1b(B");
        grid.feed(b"\x1b[24;1H4Edit");
        let alt_snap = grid.snapshot();
        assert!(alt_snap.in_alt_screen);
        assert_eq!(alt_snap.lines.len(), DEFAULT_ROWS);
        let row0: String = alt_snap.lines[0].iter().map(|s| s.text.as_str()).collect();
        assert!(row0.starts_with("┌──┐"), "expected DEC box top-left: {row0:?}");
        assert!(row0.ends_with("┌──┐"), "expected DEC box top-right: {row0:?}");
        let row23: String = alt_snap.lines[23].iter().map(|s| s.text.as_str()).collect();
        assert_eq!(row23, "4Edit");

        grid.feed(b"\x1b[?1049l");
        let main_snap = grid.snapshot();
        assert!(!main_snap.in_alt_screen);
        assert_eq!(grid.plain_text(), "shell-prompt$");
    }

    #[test]
    fn mouse_mode_and_sgr_encoding() {
        let mut grid = TerminalGrid::default();
        grid.feed(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");
        let snap = grid.snapshot();
        assert!(snap.mouse_reporting);
        assert!(snap.sgr_mouse_mode);
        assert!(snap.alternate_scroll);
        // Disabling 1002/1003 (as vim/nvim do on init) must NOT clear active 1000 tracking.
        grid.feed(b"\x1b[?1002l\x1b[?1003l");
        assert!(grid.snapshot().mouse_reporting);
        // Mode 1007 toggles alternate scroll mode.
        grid.feed(b"\x1b[?1007l");
        assert!(!grid.snapshot().alternate_scroll);
        grid.feed(b"\x1b[?1007h");
        assert!(grid.snapshot().alternate_scroll);
        assert_eq!(encode_alt_scroll_event(true, true), b"\x1bOA");
        assert_eq!(encode_alt_scroll_event(false, true), b"\x1bOB");
        assert_eq!(encode_alt_scroll_event(true, false), b"\x1b[A");
        assert_eq!(encode_alt_scroll_event(false, false), b"\x1b[B");
        assert_eq!(
            encode_mouse_event(0, 12, 5, true, true),
            b"\x1b[<0;12;5M"
        );
        assert_eq!(
            encode_mouse_event(0, 12, 5, false, true),
            b"\x1b[<0;12;5m"
        );
        assert_eq!(
            encode_mouse_event(0, 1, 1, true, false),
            vec![0x1b, b'[', b'M', 32, 33, 33]
        );
        grid.feed(b"\x1b[?1049l");
        let after = grid.snapshot();
        assert!(!after.mouse_reporting);
        assert!(!after.sgr_mouse_mode);
    }

    #[test]
    fn utf8_split_across_reads_and_bce_rep() {
        let mut grid = TerminalGrid::default();
        // Split 3-byte UTF-8 box char '│' (E2 94 82) across two feeds
        grid.feed(&[0xE2, 0x94]);
        grid.feed(&[0x82]);
        // Repeat 'a' 4 times with CSI 4 b -> "│aaaaa"
        grid.feed(b"a\x1b[4b");
        assert_eq!(grid.plain_text(), "│aaaaa");

        // BCE: CSI 46m + CSI K fills cleared cells with Ansi(6) background
        grid.feed(b"\r\n\x1b[46mhi\x1b[K");
        let snap = grid.snapshot();
        assert_eq!(snap.lines[1][0].bg, TermColor::Ansi(6));
        assert!(snap.lines[1][0].text.len() > 2);
    }

    #[test]
    fn vertical_shrink_scrolls_top_into_scrollback_preserving_prompt() {
        let mut grid = TerminalGrid::default();
        for i in 0..19 {
            grid.feed(format!("line-{i}\r\n").as_bytes());
        }
        grid.feed(b"prompt$ ");
        assert_eq!(grid.main.cursor_row, 19);

        grid.resize(80, 10);
        assert_eq!(grid.main.cursor_row, 9);
        assert_eq!(grid.scrollback.len(), 10);
        let snap = grid.snapshot();
        assert_eq!(snap.cursor_row, 19);
        let bottom: String = snap.lines[19].iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bottom, "prompt$");
    }

    #[test]
    fn pty_session_runs_command_and_captures_output() {
        let mut mgr = TerminalManager::default();
        let args = vec!["-c".to_string(), "echo hello-pty".to_string()];
        let id = mgr
            .spawn_command(
                "Echo".into(),
                "/bin/sh",
                &args,
                std::env::temp_dir(),
                &BTreeMap::new(),
            )
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            mgr.poll_dirty();
            let s = mgr.session_by_id(&id).unwrap();
            if s.plain_text().contains("hello-pty") && !s.is_running() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for PTY output: {:?}",
                s.plain_text()
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(mgr.session_by_id(&id).unwrap().exit_code(), Some(0));
    }
}
