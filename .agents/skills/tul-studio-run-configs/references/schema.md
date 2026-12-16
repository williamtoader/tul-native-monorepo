# TulStudio Run Configuration Schema (`.tulstudio/run-configs.json`)

TulStudio stores project run configurations in `<project_root>/.tulstudio/run-configs.json`.

## Top-Level Structure (`RunConfigStore`)

```json
{
  "active_id": "verify-workspace",
  "configs": [
    {
      "id": "tul-lint",
      "name": "Workspace Lint (tul-lint)",
      "kind": { ... },
      "before_launch": []
    }
  ]
}
```

- `active_id` (`string | null`): ID of the currently selected configuration in the topbar dropdown.
- `configs` (`RunConfig[]`): Ordered list of configurations.

## `RunConfig` Fields

- `id` (`string`, required): Unique lowercase slug (e.g. `cargo-test-core`, `debug-go-app`).
- `name` (`string`, required): Human-readable label shown in the topbar dropdown and Settings.
- `kind` (`object`, required): Tagged union (`"type": "shell" | "debug" | "compound"`).
- `before_launch` (`string[]`, optional): Ordered list of config IDs to execute before this configuration runs. Cycles are rejected.

## `kind` Variants

### 1. `shell`
Spawns a process in a dedicated TulStudio terminal tab.
```json
{
  "type": "shell",
  "program": "cargo",
  "args": ["test", "-p", "tul-core"],
  "cwd": "/path/to/project",
  "env": {
    "DEVELOPER_DIR": "/Applications/Xcode.app/Contents/Developer"
  }
}
```

### 2. `debug`
Launches a target under the native **Debugger** panel (`lldb-dap` for native binaries, or `dlv dap` when `binary` ends in `.go` or points to a directory containing `go.mod`).
```json
{
  "type": "debug",
  "binary": "/path/to/project/examples/go-add/main.go",
  "args": [],
  "cwd": "/path/to/project/examples/go-add",
  "stop_on_entry": false
}
```

### 3. `compound`
Executes multiple existing configurations together.
```json
{
  "type": "compound",
  "configs": ["tul-lint", "cargo-check"],
  "parallel": true
}
```
