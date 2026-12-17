# Tasks: Git Studio WASM Plugin (`git-studio-rs`)

**Spec**: [spec.md](file:///Users/madnerd/tul-rust/specs/004-git-studio-plugin/spec.md) | **Plan**: [plan.md](file:///Users/madnerd/tul-rust/specs/004-git-studio-plugin/plan.md) | **Linked Plan**: `P-26`

---

## Delivered Baseline (`P-26`)

- [x] **T-100**: Build `plugins/git-studio-rs` on Editor Plugin ABI v2 (gutter diff bars, line highlights, inline blame, Changes/Stage/Commit/Branch/History tabs, and 3-way conflict resolution).
- [x] **B-8**: Fix chunked `ToolProcessManager::poll_read` (>512KB safe), watchdog timeouts, `MAX_PARSED_CHANGES = 2000`, auto-collapsed directory trees, and `>500`-file `Stage All` confirmation.
- [x] **T-108**: Add stash push/pop/drop and branch merge/delete actions.
- [x] **T-112**: Wire `git_studio.toggle_blame` Command Palette action and `FileEditorPanel` blame gutter column.
- [x] **T-114 / T-115 / T-116**: Add expandable History commits (`git diff-tree`), single `Diff` per commit file (`git show -U99999`), collapsible unchanged regions (initially collapsed) + `Show/Hide Unchanged` toggle, and redundant hunk header cleanup.

---

## Follow-Up Backlog (Verified Brown-Field Gaps)

- [ ] **Gap-1 (Staged & Untracked Diffs)**: Distinguish `diff-staged:<path>` (`git diff --cached -U99999 -- <path>`) for files in the `Staged` section, and add fallback preview for untracked (`??`) files (`git diff --no-index -U99999 /dev/null <path>` or opening file).
- [ ] **Gap-2 (Parser Unit Tests)**: Add `#[cfg(test)]` tests in `plugins/git-studio-rs/src/lib.rs` covering `parse_status`, `parse_log`, `parse_branches`, `parse_stashes`, `parse_commit_files`, `parse_hunk_header`, `parse_diff_decorations`, and `parse_blame_decorations`.
- [ ] **Gap-3 (Destructive-Action Guards)**: Add inline confirmation cards for `discard:` (`git checkout -- <path>`), `delete-branch:` (`git branch -d`), and `stash-drop:` (`git stash drop`).
- [ ] **Gap-4 (Pagination & Blame Range)**: Add commit history pagination (`Load More`) beyond 25 commits and dynamic line-range / visible-viewport blaming beyond `-L 1,500`.
