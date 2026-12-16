import { op_tul_page_op, op_tul_step, op_tul_test_marker } from "ext:core/ops";

function toQuery(input) {
  if (input instanceof Locator) {
    return input.query;
  }
  if (typeof input === "string") {
    if (input.startsWith("#")) {
      return { kind: "by_id", id: input.slice(1) };
    }
    if (input.startsWith("id=")) {
      return { kind: "by_id", id: input.slice(3) };
    }
    if (input.startsWith("text=")) {
      return { kind: "by_text", text: input.slice(5), exact: false };
    }
    return { kind: "by_id", id: input };
  }
  if (input && typeof input === "object" && typeof input.kind === "string") {
    return input;
  }
  throw new TypeError(`Invalid locator argument: ${String(input)}`);
}

class Locator {
  constructor(query) {
    this.query = query;
  }

  within(scope) {
    return new Locator({
      kind: "within",
      scope: toQuery(scope),
      inner: this.query,
    });
  }

  filterText(text, exact = false) {
    return new Locator({
      kind: "filter_text",
      inner: this.query,
      text: String(text),
      exact: Boolean(exact),
    });
  }

  filterVisible() {
    return new Locator({
      kind: "filter_visible",
      inner: this.query,
    });
  }

  first() {
    return new Locator({
      kind: "first",
      inner: this.query,
    });
  }

  last() {
    return new Locator({
      kind: "last",
      inner: this.query,
    });
  }

  nth(index) {
    return new Locator({
      kind: "nth",
      inner: this.query,
      index: Number(index),
    });
  }

  async click() {
    return op_tul_step({ action: "click", locator: this.query });
  }

  async doubleClick() {
    return op_tul_step({ action: "double_click", locator: this.query });
  }

  async rightClick() {
    return op_tul_step({ action: "right_click", locator: this.query });
  }

  async hover() {
    return op_tul_step({ action: "hover", locator: this.query });
  }

  async fill(value) {
    return op_tul_step({
      action: "fill",
      locator: this.query,
      value: String(value),
    });
  }

  async typeText(text) {
    return op_tul_step({
      action: "type_text",
      locator: this.query,
      text: String(text),
    });
  }

  async dragTo(target) {
    return op_tul_step({
      action: "drag_to",
      from: this.query,
      to: toQuery(target),
    });
  }

  async scroll(deltaX = 0, deltaY = 0) {
    return op_tul_step({
      action: "scroll",
      locator: this.query,
      delta_x: Number(deltaX),
      delta_y: Number(deltaY),
    });
  }

  async all() {
    return op_tul_page_op({ op: "query", locator: this.query });
  }

  async count() {
    const els = await this.all();
    return Array.isArray(els) ? els.length : 0;
  }

  async textContent() {
    return op_tul_page_op({ op: "text_content", locator: this.query });
  }

  async bounds() {
    const el = await op_tul_page_op({ op: "element", locator: this.query });
    return el.bounds;
  }
}

const page = {
  locator(query) {
    return new Locator(toQuery(query));
  },
  getById(id) {
    return new Locator({ kind: "by_id", id: String(id) });
  },
  getByTestId(id) {
    return new Locator({ kind: "by_id", id: String(id) });
  },
  getByRole(role, name = null, exact = false) {
    return new Locator({
      kind: "by_role",
      role: String(role),
      name: name == null ? null : String(name),
      exact: Boolean(exact),
    });
  },
  getByLabel(label, exact = false) {
    return new Locator({
      kind: "by_label",
      label: String(label),
      exact: Boolean(exact),
    });
  },
  getByText(text, exact = false) {
    return new Locator({
      kind: "by_text",
      text: String(text),
      exact: Boolean(exact),
    });
  },
  getByPlaceholder(placeholder, exact = false) {
    return new Locator({
      kind: "by_placeholder",
      placeholder: String(placeholder),
      exact: Boolean(exact),
    });
  },
  getByPath(path) {
    return new Locator({
      kind: "by_path",
      path: Array.isArray(path) ? path.map(String) : [String(path)],
    });
  },
  async press(key) {
    return op_tul_step({ action: "press", key: String(key) });
  },
  async clickPoint(x, y) {
    return op_tul_page_op({
      op: "click_point",
      x: Number(x),
      y: Number(y),
    });
  },
  async dragPoints(fromX, fromY, toX, toY, steps = 10) {
    return op_tul_page_op({
      op: "drag_points",
      from_x: Number(fromX),
      from_y: Number(fromY),
      to_x: Number(toX),
      to_y: Number(toY),
      steps: Math.max(1, Number(steps) | 0),
    });
  },
  async typeText(text) {
    return op_tul_step({
      action: "type_text",
      locator: null,
      text: String(text),
    });
  },
  async resize(width, height) {
    return op_tul_step({
      action: "resize",
      width: Number(width),
      height: Number(height),
    });
  },
  async waitForTimeout(ms) {
    return op_tul_step({ action: "wait_ms", ms: Math.max(0, Number(ms) | 0) });
  },
  async screenshot(name = null) {
    return op_tul_step({
      action: "screenshot",
      name: name == null ? null : String(name),
    });
  },
  async snapshot() {
    return op_tul_page_op({ op: "snapshot" });
  },
  async windows() {
    return op_tul_page_op({ op: "windows" });
  },
  async highlight(bounds = null, label = null, durationMs = 1200) {
    return op_tul_page_op({
      op: "highlight",
      bounds,
      label: label == null ? null : String(label),
      duration_ms: Math.max(0, Number(durationMs) | 0),
    });
  },
  async highlightBoxModel(bounds, parentBounds = null, label = null, durationMs = 1500) {
    return op_tul_page_op({
      op: "highlight_box_model",
      bounds,
      parent_bounds: parentBounds || null,
      label: label == null ? null : String(label),
      duration_ms: Math.max(0, Number(durationMs) | 0),
    });
  },
  async setPaintFlashing(enabled = true) {
    return op_tul_page_op({
      op: "set_paint_flashing",
      enabled: Boolean(enabled),
    });
  },
  async setEventMonitor(enabled = true) {
    return op_tul_page_op({
      op: "set_event_monitor",
      enabled: Boolean(enabled),
    });
  },
  async focus() {
    return op_tul_page_op({ op: "focus_info" });
  },
  async states() {
    return op_tul_page_op({ op: "list_states" });
  },
  async state(name) {
    return op_tul_page_op({ op: "get_state", name: String(name) });
  },
  async commands() {
    return op_tul_page_op({ op: "list_commands" });
  },
  async command(name, args = {}) {
    return op_tul_page_op({
      op: "invoke_command",
      name: String(name),
      args: args === undefined ? {} : args,
    });
  },
  async auditScope(scopeId) {
    return op_tul_page_op({
      op: "audit_scope",
      scope_id: scopeId == null ? null : String(scopeId),
    });
  },
  async geometry(scopeId = null) {
    return op_tul_page_op({
      op: "geometry_summary",
      scope_id: scopeId == null ? null : String(scopeId),
    });
  },
  async verifyNesting(prefix, minIndent = 8, scopeId = null) {
    return op_tul_page_op({
      op: "verify_nesting",
      prefix: String(prefix),
      min_indent: Number(minIndent),
      scope_id: scopeId == null ? null : String(scopeId),
    });
  },
  async setStyle(id, style = {}) {
    return op_tul_page_op({
      op: "set_style_override",
      id: String(id),
      style: style || null,
    });
  },
  async clearStyle(id) {
    return op_tul_page_op({
      op: "set_style_override",
      id: String(id),
      style: null,
    });
  },
  async styles() {
    return op_tul_page_op({ op: "list_style_overrides" });
  },
  async renderTree() {
    return op_tul_page_op({ op: "render_tree" });
  },
  async setMode(mode) {
    return op_tul_page_op({ op: "set_mode", mode: String(mode) });
  },
  async audit() {
    return op_tul_page_op({ op: "audit" });
  },
  async tree() {
    return op_tul_page_op({ op: "layout_tree" });
  },
};

function expect(target) {
  if (target instanceof Locator) {
    const assertStep = (assertion) =>
      op_tul_step({
        action: "assert",
        locator: target.query,
        assertion,
      });

    return {
      async toBeVisible() {
        return assertStep({ action: "to_be_visible" });
      },
      async toBeHidden() {
        return assertStep({ action: "to_be_hidden" });
      },
      async toExist() {
        return assertStep({ action: "to_exist" });
      },
      async toHaveCount(count) {
        return assertStep({ action: "to_have_count", count: Number(count) });
      },
      async toHaveText(text, exact = true) {
        return assertStep({
          action: "to_have_text",
          text: String(text),
          exact: Boolean(exact),
        });
      },
      async toContainText(text) {
        return assertStep({
          action: "to_have_text",
          text: String(text),
          exact: false,
        });
      },
      async toHaveValue(value) {
        return assertStep({
          action: "to_have_value",
          value: String(value),
        });
      },
      async toBeChecked(expected = true) {
        return assertStep({
          action: "to_be_checked",
          expected: Boolean(expected),
        });
      },
      async toBeUnchecked() {
        return assertStep({ action: "to_be_checked", expected: false });
      },
      async toBeDisabled(expected = true) {
        return assertStep({
          action: "to_be_disabled",
          expected: Boolean(expected),
        });
      },
      async toBeEnabled() {
        return assertStep({ action: "to_be_disabled", expected: false });
      },
      async toBeFocused() {
        return assertStep({ action: "to_be_focused" });
      },
      async toHaveBoundsMin(minWidth, minHeight) {
        return assertStep({
          action: "to_have_bounds_min",
          min_width: Number(minWidth),
          min_height: Number(minHeight),
        });
      },
    };
  }

  return {
    toBe(expected) {
      if (!Object.is(target, expected)) {
        throw new Error(`Expected ${JSON.stringify(target)} to be ${JSON.stringify(expected)}`);
      }
    },
    toEqual(expected) {
      const a = JSON.stringify(target);
      const b = JSON.stringify(expected);
      if (a !== b) {
        throw new Error(`Expected ${a} to equal ${b}`);
      }
    },
    toBeTruthy() {
      if (!target) {
        throw new Error(`Expected ${JSON.stringify(target)} to be truthy`);
      }
    },
    toBeFalsy() {
      if (target) {
        throw new Error(`Expected ${JSON.stringify(target)} to be falsy`);
      }
    },
    toContain(item) {
      const ok =
        typeof target === "string" || Array.isArray(target)
          ? target.includes(item)
          : false;
      if (!ok) {
        throw new Error(
          `Expected ${JSON.stringify(target)} to contain ${JSON.stringify(item)}`
        );
      }
    },
    toBeGreaterThan(n) {
      if (!(Number(target) > Number(n))) {
        throw new Error(`Expected ${target} > ${n}`);
      }
    },
  };
}

async function test(name, fn) {
  const testName = String(name);
  op_tul_test_marker(testName, "start");
  try {
    await fn();
    op_tul_test_marker(testName, "pass");
  } catch (err) {
    op_tul_test_marker(testName, "fail");
    throw err;
  }
}

function $(query) {
  return page.locator(query);
}

async function $$(query) {
  return page.locator(query).all();
}

async function audit(scopeId = null) {
  if (scopeId != null) {
    return page.auditScope(scopeId);
  }
  return page.audit();
}

async function geometry(scopeId = null) {
  return page.geometry(scopeId);
}

async function verifyNesting(prefix, minIndent = 8, scopeId = null) {
  return page.verifyNesting(prefix, minIndent, scopeId);
}

async function commands() {
  return page.commands();
}

async function cmd(name, args = {}) {
  return page.command(name, args);
}

async function tree() {
  return page.tree();
}

async function renderTree() {
  return page.renderTree();
}

async function inspect(query, durationMs = 1500) {
  const matches = await page.locator(query).all();
  if (!Array.isArray(matches) || matches.length === 0) {
    throw new Error(`inspect(): no element matched ${JSON.stringify(query)}`);
  }
  const el = matches[0];
  let parentBounds = null;
  if (Array.isArray(el.path) && el.path.length > 1) {
    const parentKey = el.path.slice(0, -1).join("/");
    const snap = await page.snapshot();
    const parent = (snap.elements || []).find(
      (candidate) => Array.isArray(candidate.path) && candidate.path.join("/") === parentKey
    );
    if (parent) {
      parentBounds = parent.bounds;
    }
  }
  await page.highlightBoxModel(
    el.bounds,
    parentBounds,
    `${el.id || el.text || "inspect"} (${Math.round(el.bounds.width)}x${Math.round(el.bounds.height)})`,
    durationMs
  );
  return el;
}

async function focus() {
  return page.focus();
}

async function states() {
  return page.states();
}

async function state(name = null) {
  if (name == null) {
    const names = await page.states();
    const out = {};
    for (const k of names) {
      out[k] = await page.state(k);
    }
    return out;
  }
  return page.state(name);
}

async function paintFlashing(enabled = true) {
  await page.setPaintFlashing(enabled);
  return { paintFlashing: Boolean(enabled) };
}

async function monitorEvents(enabled = true) {
  await page.setEventMonitor(enabled);
  return { eventMonitor: Boolean(enabled) };
}

async function setStyle(id, opts) {
  await page.setStyle(id, opts);
  return page.styles();
}

async function clearStyle(id) {
  await page.clearStyle(id);
  return page.styles();
}

async function styles() {
  return page.styles();
}

function __tul_set_selection(items) {
  const arr = Array.isArray(items) ? items : [];
  for (let i = 0; i < 5; i++) {
    globalThis[`$${i}`] = i < arr.length ? arr[i] : null;
  }
}

function __tul_complete(prefix, snapshotIds = []) {
  const input = String(prefix || "");
  const quoteMatch = input.match(/(.*['"`])(#?[A-Za-z0-9_:-]*)$/);
  if (quoteMatch && Array.isArray(snapshotIds)) {
    const head = quoteMatch[1];
    const tail = quoteMatch[2];
    const needle = tail.replace(/^#/, "");
    return snapshotIds
      .filter((id) => id && id.startsWith(needle))
      .slice(0, 25)
      .map((id) => `${head}#${id}`);
  }

  const m = input.match(/([A-Za-z0-9_$.]+)$/);
  const token = m ? m[1] : "";
  const before = input.slice(0, input.length - token.length);

  if (token.startsWith("page.")) {
    const sub = token.slice(5);
    return Object.keys(page)
      .filter((k) => k.startsWith(sub))
      .sort()
      .map((k) => `${before}page.${k}`);
  }

  const base = [
    "$",
    "$$",
    "$0",
    "$1",
    "$2",
    "$3",
    "$4",
    "$_",
    "audit(",
    "audit()",
    "clearStyle(",
    "cmd(",
    "commands()",
    "expect(",
    "focus()",
    "geometry(",
    "help()",
    "inspect(",
    "monitorEvents(",
    "page.",
    "paintFlashing(",
    "renderTree()",
    "setStyle(",
    "state(",
    "states()",
    "styles()",
    "tree()",
    "verifyNesting(",
  ];
  const extras = Object.keys(globalThis).filter(
    (k) => !k.startsWith("__tul_") && !base.some((b) => b === k || b.startsWith(`${k}(`))
  );
  const pool = [...new Set([...base, ...extras])].sort();
  return pool.filter((item) => item.startsWith(token)).map((item) => `${before}${item}`);
}

function help() {
  return [
    "Tul DevTools JS REPL:",
    "  $(id_or_query)         -> Locator (e.g. $('#studio-btn-launch').click())",
    "  await $$(query)        -> Array of matched ElementInfo",
    "  await inspect(query)   -> Box-model highlight & element metadata",
    "  await focus()          -> Focused element, KeyContext stack, available actions",
    "  await states()         -> List registered read-only app state slices",
    "  await state(name?)     -> Read one or all app state slices as JSON",
    "  await commands()       -> List registered DevTools commands",
    "  await cmd(name, args)  -> Invoke registered DevTools command",
    "  await paintFlashing(b) -> Toggle green render/paint flash overlay",
    "  await monitorEvents(b) -> Stream keystroke & mousedown events to console",
    "  await setStyle(id, o)  -> Apply live StyleOverrideDto (opt-in elements)",
    "  await clearStyle(id)   -> Clear live style override on id",
    "  await audit(scopeId?)  -> Run layout, text-overlap & overflow audit",
    "  await geometry(scope?) -> Compact bounding-box & overflow tree summary",
    "  await verifyNesting(p) -> Check horizontal tree nesting for prefix p",
    "  await tree()           -> Reconstructed nested layout tree with insets",
    "  await renderTree()     -> Full GPUI render tree (View/Component/Element/Text)",
    "  await page.snapshot()  -> Raw UiSnapshot (window, elements, texts)",
    "  $0..$4 / $_            -> Inspector selection history / last eval result",
  ].join("\n");
}

function __tul_serialize(val) {
  if (val === undefined) {
    return { kind: "undefined", value: null, formatted: "undefined" };
  }
  if (typeof val === "function") {
    const name = val.name || "anonymous";
    return { kind: "function", value: null, formatted: `[Function: ${name}]` };
  }
  if (val instanceof Error) {
    return {
      kind: "error",
      value: { name: val.name, message: val.message, stack: val.stack || null },
      formatted: val.stack || `${val.name}: ${val.message}`,
    };
  }
  try {
    const seen = new WeakSet();
    const jsonText = JSON.stringify(
      val,
      (_k, v) => {
        if (typeof v === "bigint") return v.toString();
        if (typeof v === "function") return `[Function: ${v.name || "anonymous"}]`;
        if (v && typeof v === "object") {
          if (seen.has(v)) return "[Circular]";
          seen.add(v);
        }
        return v;
      },
      2
    );
    const parsed = jsonText === undefined ? null : JSON.parse(jsonText);
    const formatted =
      typeof val === "string"
        ? JSON.stringify(val)
        : jsonText === undefined
          ? String(val)
          : jsonText;
    return { kind: typeof val, value: parsed, formatted };
  } catch (e) {
    return { kind: typeof val, value: null, formatted: String(val) };
  }
}

globalThis.Locator = Locator;
globalThis.page = page;
globalThis.expect = expect;
globalThis.test = test;
globalThis.$ = $;
globalThis.$$ = $$;
globalThis.audit = audit;
globalThis.geometry = geometry;
globalThis.verifyNesting = verifyNesting;
globalThis.commands = commands;
globalThis.cmd = cmd;
globalThis.tree = tree;
globalThis.renderTree = renderTree;
globalThis.inspect = inspect;
globalThis.focus = focus;
globalThis.states = states;
globalThis.state = state;
globalThis.paintFlashing = paintFlashing;
globalThis.monitorEvents = monitorEvents;
globalThis.setStyle = setStyle;
globalThis.clearStyle = clearStyle;
globalThis.styles = styles;
globalThis.help = help;
globalThis.$_ = undefined;
globalThis.$0 = null;
globalThis.$1 = null;
globalThis.$2 = null;
globalThis.$3 = null;
globalThis.$4 = null;
globalThis.__tul_set_selection = __tul_set_selection;
globalThis.__tul_complete = __tul_complete;
globalThis.__tul_serialize = __tul_serialize;
