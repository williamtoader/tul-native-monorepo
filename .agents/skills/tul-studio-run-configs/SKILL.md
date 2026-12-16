---
name: tul-studio-run-configs
description: >-
  Guides the creation, modification, validation, and activation of JetBrains-style
  run, debug, and compound configurations in TulStudio (.tulstudio/run-configs.json).
  Use this skill whenever a TulStudio IDE user asks to add, edit, organize, chain
  (before_launch), or remove run/debug configurations for their project.
---

# TulStudio Run Configurations Skill

TulStudio stores project run, debug, and compound configurations in `<project_root>/.tulstudio/run-configs.json`.
Use this workflow to inspect the project, create or update configurations safely, validate references, and reload/run them in TulStudio.

## Steps

1. **Inspect the Project & Existing Configs**
   - Check the project root for build/language manifests (`Cargo.toml`, `go.mod`, `package.json`, `Makefile`) and list existing configs:
     ```sh
     python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py list --project <project_root>
     ```
   - Choose the appropriate configuration type:
     - `shell`: runs a CLI command/build/test in a dedicated bottom-stack terminal tab (e.g. `cargo test`, `go run .`, `npm test`).
     - `debug`: launches a native binary under `lldb-dap` or a `.go` file / Go module directory under Delve (`dlv dap`).
     - `compound`: runs multiple existing configurations (optionally in parallel).
   - For macOS Rust/Cargo `shell` configs, include `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` in `env` if Xcode tools are needed.
   - For compiled binaries that need rebuilding before debugging, create a `shell` build config and reference its `id` in `before_launch`.

2. **Create or Update the Configuration**
   - Use [upsert_run_config.py](./scripts/upsert_run_config.py) to write `<project_root>/.tulstudio/run-configs.json` atomically.
   - Examples:
     - **Shell config:**
       ```sh
       python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py upsert \
         --project <project_root> \
         --id test-all --name "Cargo Test All" --type shell \
         --program cargo --args "test --workspace" \
         --env DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
       ```
     - **Debug config with `before_launch`:**
       ```sh
       python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py upsert \
         --project <project_root> \
         --id debug-app --name "Debug My App" --type debug \
         --binary <project_root>/target/debug/my-app \
         --before-launch build-app --set-active
       ```
     - **Go Delve Debug config:**
       ```sh
       python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py upsert \
         --project <project_root> \
         --id debug-go --name "Debug Go App" --type debug \
         --binary <project_root>/main.go --cwd <project_root> --set-active
       ```
     - **Compound config:**
       ```sh
       python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py upsert \
         --project <project_root> \
         --id verify-all --name "Compound: Lint + Test" --type compound \
         --configs "tul-lint,test-all" --parallel
       ```
   - See [references/schema.md](./references/schema.md) for full JSON schema details and additional examples.

3. **Validate the Configuration Store**
   - Always validate after editing `.tulstudio/run-configs.json` to catch duplicate IDs, missing `before_launch`/`compound` targets, or dependency cycles:
     ```sh
     python3 .agents/skills/tul-studio-run-configs/scripts/upsert_run_config.py validate --project <project_root>
     ```

4. **Reload & Test in TulStudio (if running)**
   - If TulStudio is open, tell the user they can click **Reload** under **Settings -> Debug & Run** (or reopen the project) to pick up external edits to `.tulstudio/run-configs.json`, or select the config directly from the topbar Run Config dropdown.
   - If a `tul-ctl` DevTools session is attached, you can also trigger execution directly:
     ```sh
     ./target/debug/tul-ctl cmd --name <session> run_config.run --args '{"id":"<id>"}'
     ```
