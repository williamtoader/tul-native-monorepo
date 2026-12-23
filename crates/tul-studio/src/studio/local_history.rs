use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_HISTORY_FILE_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
pub const MAX_ENTRIES_PER_FILE: usize = 100;
pub const MAX_TOTAL_HISTORY_BYTES: usize = 50 * 1024 * 1024; // 50 MiB

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalHistoryEntry {
    pub id: String,
    pub timestamp_ms: u64,
    pub label: String,
    pub blob_sha256: String,
    pub byte_len: usize,
    pub added_lines: usize,
    pub removed_lines: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct LocalHistoryIndex {
    #[serde(default)]
    files: BTreeMap<String, Vec<LocalHistoryEntry>>,
}

#[derive(Clone)]
pub struct LocalHistoryStore {
    project_root: PathBuf,
    history_root: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl LocalHistoryStore {
    pub fn new(project_root: PathBuf) -> Self {
        let history_root = project_root.join(".tul-studio").join("history");
        Self {
            project_root,
            history_root,
            lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn history_root(&self) -> &Path {
        &self.history_root
    }

    fn index_path(&self) -> PathBuf {
        self.history_root.join("index.json")
    }

    fn blob_path(&self, sha256: &str) -> PathBuf {
        let prefix = if sha256.len() >= 2 { &sha256[..2] } else { "00" };
        self.history_root.join("blobs").join(prefix).join(format!("{sha256}.blob"))
    }

    fn relative_key(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.project_root).unwrap_or(path);
        rel.to_string_lossy().replace('\\', "/")
    }

    fn load_index(&self) -> LocalHistoryIndex {
        let Ok(raw) = fs::read_to_string(self.index_path()) else {
            return LocalHistoryIndex::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn save_index(&self, index: &LocalHistoryIndex) -> Result<(), String> {
        fs::create_dir_all(&self.history_root)
            .map_err(|e| format!("Failed to create history directory: {e}"))?;
        let body = serde_json::to_string_pretty(index)
            .map_err(|e| format!("Failed to serialize history index: {e}"))?;
        let idx_path = self.index_path();
        let tmp = idx_path.with_extension("json.tmp");
        fs::write(&tmp, &body)
            .and_then(|()| fs::rename(&tmp, &idx_path))
            .or_else(|_| {
                let _ = fs::remove_file(&tmp);
                fs::write(&idx_path, body)
            })
            .map_err(|e| format!("Failed to write history index: {e}"))
    }

    pub fn should_skip_bytes(path: &Path, bytes: &[u8]) -> bool {
        let path_str = path.to_string_lossy();
        if tul_plugin_abi::is_secret_path(&path_str) {
            return true;
        }
        if bytes.len() > MAX_HISTORY_FILE_BYTES {
            return true;
        }
        bytes.contains(&0)
    }

    pub fn record_snapshot(
        &self,
        path: &Path,
        bytes: &[u8],
        label: &str,
    ) -> Result<Option<LocalHistoryEntry>, String> {
        if Self::should_skip_bytes(path, bytes) {
            return Ok(None);
        }

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = self.relative_key(path);
        let sha = sha256_hex(bytes);
        let mut index = self.load_index();

        let prev_blob = index
            .files
            .get(&key)
            .and_then(|entries| entries.last())
            .cloned();

        if let Some(ref prev) = prev_blob
            && prev.blob_sha256 == sha
        {
            return Ok(None);
        }

        let blob_path = self.blob_path(&sha);
        if !blob_path.is_file() {
            if let Some(parent) = blob_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create history blob dir: {e}"))?;
            }
            let tmp = blob_path.with_extension("blob.tmp");
            fs::write(&tmp, bytes)
                .and_then(|()| fs::rename(&tmp, &blob_path))
                .or_else(|_| {
                    let _ = fs::remove_file(&tmp);
                    fs::write(&blob_path, bytes)
                })
                .map_err(|e| format!("Failed to store history blob: {e}"))?;
        }

        let new_text = String::from_utf8_lossy(bytes);
        let (added_lines, removed_lines) = if let Some(ref prev) = prev_blob
            && let Ok(old_bytes) = fs::read(self.blob_path(&prev.blob_sha256))
        {
            let old_text = String::from_utf8_lossy(&old_bytes);
            compute_line_delta(&old_text, &new_text)
        } else {
            (new_text.lines().count(), 0)
        };

        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let id = format!("{timestamp_ms}-{}", &sha[..sha.len().min(8)]);
        let entry = LocalHistoryEntry {
            id,
            timestamp_ms,
            label: label.to_string(),
            blob_sha256: sha,
            byte_len: bytes.len(),
            added_lines,
            removed_lines,
        };

        let list = index.files.entry(key).or_default();
        list.push(entry.clone());
        if list.len() > MAX_ENTRIES_PER_FILE {
            let drain = list.len() - MAX_ENTRIES_PER_FILE;
            list.drain(..drain);
        }

        self.prune_index_and_blobs(&mut index);
        self.save_index(&index)?;
        Ok(Some(entry))
    }

    pub fn list_entries(&self, path: &Path) -> Vec<LocalHistoryEntry> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let key = self.relative_key(path);
        let index = self.load_index();
        let mut entries = index.files.get(&key).cloned().unwrap_or_default();
        entries.reverse(); // newest first
        entries
    }

    pub fn read_blob(&self, sha256: &str) -> Result<String, String> {
        let p = self.blob_path(sha256);
        let bytes = fs::read(&p).map_err(|e| format!("Failed to read history blob {sha256}: {e}"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn prune_index_and_blobs(&self, index: &mut LocalHistoryIndex) {
        let compute_total = |idx: &LocalHistoryIndex| -> usize {
            let mut seen = HashSet::new();
            let mut total = 0usize;
            for list in idx.files.values() {
                for e in list {
                    if seen.insert(e.blob_sha256.clone()) {
                        total = total.saturating_add(e.byte_len);
                    }
                }
            }
            total
        };

        while compute_total(index) > MAX_TOTAL_HISTORY_BYTES {
            let oldest = index
                .files
                .iter()
                .filter_map(|(k, list)| list.first().map(|e| (e.timestamp_ms, k.clone())))
                .min_by_key(|(ts, _)| *ts);
            let Some((_, key)) = oldest else {
                break;
            };
            if let Some(list) = index.files.get_mut(&key) {
                if !list.is_empty() {
                    list.remove(0);
                }
                if list.is_empty() {
                    index.files.remove(&key);
                }
            }
        }

        let referenced: HashSet<&str> = index
            .files
            .values()
            .flat_map(|list| list.iter().map(|e| e.blob_sha256.as_str()))
            .collect();
        let blobs_dir = self.history_root.join("blobs");
        if let Ok(prefixes) = fs::read_dir(&blobs_dir) {
            for pref in prefixes.flatten() {
                if let Ok(files) = fs::read_dir(pref.path()) {
                    for f in files.flatten() {
                        let p = f.path();
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                            && !referenced.contains(stem)
                        {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
    }
}

pub fn compute_line_delta(old_text: &str, new_text: &str) -> (usize, usize) {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < old_lines.len()
        && prefix + suffix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed = old_lines.len().saturating_sub(prefix + suffix);
    let added = new_lines.len().saturating_sub(prefix + suffix);
    (added, removed)
}

pub fn format_unified_diff(old_text: &str, new_text: &str, display_path: &str) -> String {
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    if old_lines == new_lines {
        return format!("--- a/{display_path}\n+++ b/{display_path}\n");
    }
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < old_lines.len()
        && prefix + suffix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let ctx_before = prefix.saturating_sub(3);
    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    let ctx_after_old = (old_end + 3).min(old_lines.len());
    let ctx_after_count = ctx_after_old.saturating_sub(old_end);
    let old_count = ctx_after_old.saturating_sub(ctx_before);
    let new_count = (new_end + ctx_after_count)
        .min(new_lines.len())
        .saturating_sub(ctx_before);

    let mut out = format!(
        "--- a/{display_path}\n+++ b/{display_path}\n@@ -{},{} +{},{} @@\n",
        ctx_before + 1,
        old_count,
        ctx_before + 1,
        new_count
    );
    for l in &old_lines[ctx_before..prefix] {
        out.push(' ');
        out.push_str(l);
        out.push('\n');
    }
    for l in &old_lines[prefix..old_end] {
        out.push('-');
        out.push_str(l);
        out.push('\n');
    }
    for l in &new_lines[prefix..new_end] {
        out.push('+');
        out.push_str(l);
        out.push('\n');
    }
    let tail_end = (old_end + ctx_after_count).min(old_lines.len());
    for l in &old_lines[old_end..tail_end] {
        out.push(' ');
        out.push_str(l);
        out.push('\n');
    }
    out
}

pub fn format_relative_age(timestamp_ms: u64) -> String {
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let secs = now_ms.saturating_sub(timestamp_ms) / 1000;
    if secs < 5 {
        "just now".to_string()
    } else if secs < 60 {
        format!("{secs}s ago")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86_400)
    }
}

/// Self-contained FIPS 180-4 SHA-256 returning lowercase 64-char hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_standard_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn records_dedups_skips_secrets_binary_and_oversized() {
        let dir = std::env::temp_dir().join(format!("tul-history-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = LocalHistoryStore::new(dir.clone());
        let file = dir.join("src/main.rs");

        let e1 = store
            .record_snapshot(&file, b"fn main() {}\n", "Initial")
            .unwrap()
            .expect("first snapshot stored");
        assert_eq!(e1.added_lines, 1);

        // Identical write deduplicated
        assert!(
            store
                .record_snapshot(&file, b"fn main() {}\n", "Save")
                .unwrap()
                .is_none()
        );

        let e2 = store
            .record_snapshot(&file, b"fn main() {\n    println!(\"hi\");\n}\n", "Save")
            .unwrap()
            .expect("second snapshot stored");
        assert!(e2.added_lines >= 2);
        assert_eq!(store.list_entries(&file).len(), 2);
        assert_eq!(store.read_blob(&e1.blob_sha256).unwrap(), "fn main() {}\n");

        // Secret, binary, and oversized skipped
        assert!(
            store
                .record_snapshot(&dir.join(".env"), b"SECRET=1", "Save")
                .unwrap()
                .is_none()
        );
        assert!(
            store
                .record_snapshot(&dir.join("bin.dat"), b"abc\0def", "Save")
                .unwrap()
                .is_none()
        );
        let huge = vec![b'a'; MAX_HISTORY_FILE_BYTES + 1];
        assert!(
            store
                .record_snapshot(&dir.join("big.txt"), &huge, "Save")
                .unwrap()
                .is_none()
        );

        let diff = format_unified_diff("a\nb\n", "a\nc\n", "src/main.rs");
        assert!(diff.contains("-b"));
        assert!(diff.contains("+c"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enforces_per_file_entry_retention_limit() {
        let dir = std::env::temp_dir().join(format!("tul-history-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = LocalHistoryStore::new(dir.clone());
        let file = dir.join("notes.md");

        for i in 0..(MAX_ENTRIES_PER_FILE + 10) {
            let body = format!("version {i}\n");
            let _ = store.record_snapshot(&file, body.as_bytes(), "Save");
        }
        let entries = store.list_entries(&file);
        assert_eq!(entries.len(), MAX_ENTRIES_PER_FILE);
        assert_eq!(
            store.read_blob(&entries[0].blob_sha256).unwrap(),
            format!("version {}\n", MAX_ENTRIES_PER_FILE + 9)
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
