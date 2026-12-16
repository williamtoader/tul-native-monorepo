#!/usr/bin/env python3
"""Manage and validate TulStudio .tulstudio/run-configs.json files."""

from __future__ import annotations

import argparse
import json
import os
import shlex
import sys
from pathlib import Path
from typing import Any


def config_path(project_root: Path) -> Path:
    return project_root / ".tulstudio" / "run-configs.json"


def load_store(path: Path) -> dict[str, Any]:
    if not path.is_file():
        return {"active_id": None, "configs": []}
    with path.open("r", encoding="utf-8") as f:
        data = json.load(f)
    if not isinstance(data, dict) or not isinstance(data.get("configs"), list):
        raise ValueError(f"Invalid run-configs.json format in {path}")
    data.setdefault("active_id", None)
    return data


def save_store(path: Path, store: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    with tmp.open("w", encoding="utf-8") as f:
        json.dump(store, f, indent=2)
        f.write("\n")
    os.replace(tmp, path)


def validate_store(store: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    configs = store.get("configs", [])
    by_id: dict[str, dict[str, Any]] = {}
    for idx, cfg in enumerate(configs):
        if not isinstance(cfg, dict):
            errors.append(f"configs[{idx}] must be an object")
            continue
        cid = cfg.get("id")
        name = cfg.get("name")
        kind = cfg.get("kind")
        if not isinstance(cid, str) or not cid.strip():
            errors.append(f"configs[{idx}] missing non-empty string 'id'")
            continue
        if cid in by_id:
            errors.append(f"Duplicate config id '{cid}'")
        by_id[cid] = cfg
        if not isinstance(name, str) or not name.strip():
            errors.append(f"Config '{cid}' missing non-empty 'name'")
        if not isinstance(kind, dict) or kind.get("type") not in {"shell", "debug", "compound"}:
            errors.append(f"Config '{cid}' has invalid 'kind'")
        else:
            ctype = kind["type"]
            if ctype == "shell" and not isinstance(kind.get("program"), str):
                errors.append(f"Shell config '{cid}' missing string 'program'")
            elif ctype == "debug" and not isinstance(kind.get("binary"), str):
                errors.append(f"Debug config '{cid}' missing string 'binary'")
            elif ctype == "compound" and not isinstance(kind.get("configs"), list):
                errors.append(f"Compound config '{cid}' missing list 'configs'")

    active_id = store.get("active_id")
    if active_id is not None and active_id not in by_id:
        errors.append(f"active_id '{active_id}' does not match any config")

    def check_cycle(cid: str, visiting: set[str]) -> None:
        if cid in visiting:
            errors.append(f"Cycle detected involving '{cid}'")
            return
        cfg = by_id.get(cid)
        if cfg is None:
            return
        visiting.add(cid)
        for pre in cfg.get("before_launch") or []:
            if pre not in by_id:
                errors.append(f"Config '{cid}' references unknown before_launch '{pre}'")
            else:
                check_cycle(pre, visiting)
        kind = cfg.get("kind") or {}
        if kind.get("type") == "compound":
            for child in kind.get("configs") or []:
                if child not in by_id:
                    errors.append(f"Compound '{cid}' references unknown config '{child}'")
                else:
                    check_cycle(child, visiting)
        visiting.remove(cid)

    for cid in by_id:
        check_cycle(cid, set())

    return errors


def parse_args_list(raw: str | None) -> list[str]:
    if not raw or not raw.strip():
        return []
    return shlex.split(raw)


def parse_csv(raw: str | None) -> list[str]:
    if not raw or not raw.strip():
        return []
    return [part.strip() for part in raw.split(",") if part.strip()]


def cmd_list(args: argparse.Namespace) -> int:
    path = config_path(Path(args.project))
    store = load_store(path)
    active = store.get("active_id")
    print(f"File: {path} ({len(store['configs'])} configs, active={active})")
    for cfg in store["configs"]:
        marker = "*" if cfg.get("id") == active else " "
        ctype = (cfg.get("kind") or {}).get("type", "?")
        print(f" {marker} [{ctype}] {cfg.get('id')} — {cfg.get('name')}")
    return 0


def cmd_validate(args: argparse.Namespace) -> int:
    path = config_path(Path(args.project))
    store = load_store(path)
    errors = validate_store(store)
    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1
    print(f"OK: {path} ({len(store['configs'])} valid configs)")
    return 0


def cmd_upsert(args: argparse.Namespace) -> int:
    project = Path(args.project).resolve()
    path = config_path(project)
    store = load_store(path)

    cwd = args.cwd or str(project)
    env: dict[str, str] = {}
    for item in args.env or []:
        if "=" not in item:
            print(f"ERROR: --env expects KEY=VALUE, got {item!r}", file=sys.stderr)
            return 2
        k, v = item.split("=", 1)
        env[k] = v

    if args.type == "shell":
        if not args.program:
            print("ERROR: --program is required for --type shell", file=sys.stderr)
            return 2
        kind: dict[str, Any] = {
            "type": "shell",
            "program": args.program,
            "args": parse_args_list(args.args),
            "cwd": cwd,
            "env": env,
        }
    elif args.type == "debug":
        if not args.binary:
            print("ERROR: --binary is required for --type debug", file=sys.stderr)
            return 2
        kind = {
            "type": "debug",
            "binary": args.binary,
            "args": parse_args_list(args.args),
            "cwd": cwd,
            "stop_on_entry": bool(args.stop_on_entry),
        }
    else:
        children = parse_csv(args.configs)
        if not children:
            print("ERROR: --configs is required for --type compound", file=sys.stderr)
            return 2
        kind = {
            "type": "compound",
            "configs": children,
            "parallel": bool(args.parallel),
        }

    new_cfg = {
        "id": args.id,
        "name": args.name,
        "kind": kind,
        "before_launch": parse_csv(args.before_launch),
    }

    configs = store["configs"]
    replaced = False
    for idx, existing in enumerate(configs):
        if existing.get("id") == args.id:
            configs[idx] = new_cfg
            replaced = True
            break
    if not replaced:
        configs.append(new_cfg)

    if args.set_active or store.get("active_id") is None:
        store["active_id"] = args.id

    errors = validate_store(store)
    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    save_store(path, store)
    action = "Updated" if replaced else "Added"
    print(f"{action} '{args.id}' in {path}")
    return 0


def cmd_remove(args: argparse.Namespace) -> int:
    path = config_path(Path(args.project))
    store = load_store(path)
    before = len(store["configs"])
    store["configs"] = [c for c in store["configs"] if c.get("id") != args.id]
    if len(store["configs"]) == before:
        print(f"Not found: '{args.id}'", file=sys.stderr)
        return 1
    if store.get("active_id") == args.id:
        store["active_id"] = store["configs"][0]["id"] if store["configs"] else None
    save_store(path, store)
    print(f"Removed '{args.id}' from {path}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Manage TulStudio run configurations.")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_list = sub.add_parser("list", help="List run configurations")
    p_list.add_argument("--project", required=True)
    p_list.set_defaults(func=cmd_list)

    p_val = sub.add_parser("validate", help="Validate run-configs.json")
    p_val.add_argument("--project", required=True)
    p_val.set_defaults(func=cmd_validate)

    p_up = sub.add_parser("upsert", help="Create or update a run configuration")
    p_up.add_argument("--project", required=True)
    p_up.add_argument("--id", required=True)
    p_up.add_argument("--name", required=True)
    p_up.add_argument("--type", required=True, choices=["shell", "debug", "compound"])
    p_up.add_argument("--program")
    p_up.add_argument("--binary")
    p_up.add_argument("--configs", help="Comma-separated child config IDs (compound)")
    p_up.add_argument("--args", help="Quoted argument string")
    p_up.add_argument("--cwd")
    p_up.add_argument("--env", action="append", help="KEY=VALUE (repeatable)")
    p_up.add_argument("--before-launch", help="Comma-separated config IDs")
    p_up.add_argument("--stop-on-entry", action="store_true")
    p_up.add_argument("--parallel", action="store_true")
    p_up.add_argument("--set-active", action="store_true")
    p_up.set_defaults(func=cmd_upsert)

    p_rm = sub.add_parser("remove", help="Remove a run configuration by ID")
    p_rm.add_argument("--project", required=True)
    p_rm.add_argument("--id", required=True)
    p_rm.set_defaults(func=cmd_remove)

    ns = parser.parse_args()
    return ns.func(ns)


if __name__ == "__main__":
    raise SystemExit(main())
