package main

import (
	"fmt"
	"path/filepath"
	"strings"
)

type segmentedOption struct {
	ID    string `json:"id"`
	Label string `json:"label"`
}

type uiNode struct {
	Type          string            `json:"type"`
	ID            string            `json:"id,omitempty"`
	Gap           *float32          `json:"gap,omitempty"`
	Pad           *float32          `json:"pad,omitempty"`
	Justify       string            `json:"justify,omitempty"`
	Tone          string            `json:"tone,omitempty"`
	Title         string            `json:"title,omitempty"`
	Subtitle      string            `json:"subtitle,omitempty"`
	Icon          string            `json:"icon,omitempty"`
	Badge         string            `json:"badge,omitempty"`
	Open          bool              `json:"open,omitempty"`
	Text          string            `json:"text,omitempty"`
	Content       string            `json:"content,omitempty"`
	Muted         bool              `json:"muted,omitempty"`
	Bold          bool              `json:"bold,omitempty"`
	Mono          bool              `json:"mono,omitempty"`
	Code          string            `json:"code,omitempty"`
	Language      *string           `json:"language,omitempty"`
	Copyable      bool              `json:"copyable,omitempty"`
	Label         string            `json:"label,omitempty"`
	Primary       bool              `json:"primary,omitempty"`
	Disabled      bool              `json:"disabled,omitempty"`
	Tooltip       string            `json:"tooltip,omitempty"`
	Selected      bool              `json:"selected,omitempty"`
	Value         string            `json:"value,omitempty"`
	Placeholder   string            `json:"placeholder,omitempty"`
	SubmitLabel   string            `json:"submit_label,omitempty"`
	Style         string            `json:"style,omitempty"`
	ClearOnSubmit *bool             `json:"clear_on_submit,omitempty"`
	MinRows       *int              `json:"min_rows,omitempty"`
	MaxRows       *int              `json:"max_rows,omitempty"`
	SubmitOnEnter *bool             `json:"submit_on_enter,omitempty"`
	ActionID      string            `json:"action_id,omitempty"`
	ActionLabel   string            `json:"action_label,omitempty"`
	Left          string            `json:"left,omitempty"`
	Right         string            `json:"right,omitempty"`
	Vertical      bool              `json:"vertical,omitempty"`
	Keys          string            `json:"keys,omitempty"`
	Items         []segmentedOption `json:"items,omitempty"`
	Active        string            `json:"active,omitempty"`
	Children      []uiNode          `json:"children,omitempty"`
}

type uiEvent struct {
	Type  string `json:"type"`
	ID    string `json:"id"`
	Value string `json:"value"`
}

func renderChatPanel() uiNode {
	gap := float32(6)
	pad := float32(10)
	th := currentThread()
	ctx := getActiveContext()

	connectLabel := "Connect"
	if toolHandle > 0 {
		connectLabel = "Reconnect"
	}
	var rightTools []uiNode
	if len(ctx.McpServers) > 0 {
		rightTools = append(rightTools, uiNode{
			Type: "badge",
			Text: fmt.Sprintf("MCP:%d", len(ctx.McpServers)),
		})
	}
	allowAllLabel := "Auto: OFF"
	allowAllTone := ""
	if allowAllCommands {
		allowAllLabel = "Auto: ON"
		allowAllTone = "warning"
	}
	rightTools = append(rightTools,
		uiNode{
			Type:    "button",
			ID:      "toggle-allow-all",
			Label:   allowAllLabel,
			Tone:    allowAllTone,
			Primary: allowAllCommands,
			Tooltip: "Allow All Commands — automatically approve ACP permission requests",
		},
		uiNode{
			Type:    "button",
			ID:      "connect-acp",
			Label:   connectLabel,
			Primary: toolHandle <= 0,
			Tooltip: "Connect or reconnect to Antigravity ACP agent",
		},
	)

	toolbar := uiNode{
		Type: "toolbar",
		Children: []uiNode{
			{
				Type: "row",
				Gap:  &gap,
				Children: []uiNode{
					{Type: "button", ID: "toggle-history", Label: "Threads", Primary: showHistory, Tooltip: "Browse conversation threads"},
					{Type: "button", ID: "new-thread", Label: "+ New", Tooltip: "Start a new chat thread"},
					{Type: "button", ID: "toggle-settings", Label: "Config", Primary: showSettings, Tooltip: "Configure ACP model and reasoning effort"},
					{Type: "badge", Text: statusLabel},
				},
			},
			{
				Type:     "row",
				Gap:      &gap,
				Children: rightTools,
			},
		},
	}

	var bodyNode uiNode
	if showSettings {
		bodyNode = renderSettingsView(th, gap, pad)
	} else if showHistory {
		bodyNode = renderHistoryView(gap, pad)
	} else if len(th.Messages) == 0 && th.PendingPerm == nil {
		if toolHandle > 0 {
			bodyNode = uiNode{
				Type:     "empty_state",
				Title:    "Ready — Antigravity ACP",
				Subtitle: "Ask anything below, open Config for model/effort, or type /help for slash commands.",
			}
		} else {
			bodyNode = uiNode{
				Type:        "empty_state",
				Title:       "Antigravity Agent Panel (ACP)",
				Subtitle:    "Zed-style AI chat in Go WASM. Connect to `agy acp --stdio` or type a prompt below.",
				ActionID:    "connect-acp-empty",
				ActionLabel: "Connect ACP",
			}
		}
	} else {
		bodyNode = renderMessageStream(th, gap, pad)
	}

	contextLabel := "Workspace"
	if includeActiveFile {
		if ctx.ActiveFile != nil && *ctx.ActiveFile != "" {
			contextLabel = "@ " + filepath.Base(*ctx.ActiveFile)
		} else {
			contextLabel = "+ Active File"
		}
	}

	var modeButtons []uiNode
	if len(availableModes) > 0 {
		for _, m := range availableModes {
			modeButtons = append(modeButtons, uiNode{
				Type:    "button",
				ID:      "mode-" + m.ID,
				Label:   m.Name,
				Primary: th.Mode == m.ID,
				Tooltip: "Switch agent mode to " + m.Name,
			})
		}
	} else {
		for _, m := range []string{"default", "plan", "ask"} {
			modeButtons = append(modeButtons, uiNode{
				Type:    "button",
				ID:      "mode-" + m,
				Label:   strings.ToUpper(m[:1]) + m[1:],
				Primary: th.Mode == m,
				Tooltip: "Switch agent mode to " + strings.ToUpper(m[:1]) + m[1:],
			})
		}
	}
	modeButtons = append(modeButtons,
		uiNode{
			Type:    "button",
			ID:      "toggle-commands",
			Label:   "/ Cmds",
			Primary: showCommands,
			Tooltip: "Show or hide slash commands",
		},
		uiNode{
			Type:    "button",
			ID:      "toggle-context",
			Label:   contextLabel,
			Primary: includeActiveFile,
			Tooltip: "Toggle attaching active editor file to context",
		},
	)
	if isStreaming {
		modeButtons = append(modeButtons, uiNode{
			Type:    "button",
			ID:      "stop-stream",
			Label:   "Stop",
			Primary: true,
			Tooltip: "Cancel the active ACP response",
		})
	}

	var composerChildren []uiNode
	if showCommands {
		composerChildren = append(composerChildren, renderSlashCommandPopup(gap))
	}
	clearOnSubmit := true
	minRows := 1
	maxRows := 6
	submitOnEnter := true
	composerChildren = append(composerChildren,
		uiNode{
			Type:     "row",
			Gap:      &gap,
			Pad:      &gap,
			Children: modeButtons,
		},
		uiNode{
			Type:          "text_area",
			ID:            "chat-input",
			Placeholder:   "Ask Antigravity (ACP) or type /command (Enter to send, Shift+Enter newline)...",
			Style:         "composer",
			ClearOnSubmit: &clearOnSubmit,
			MinRows:       &minRows,
			MaxRows:       &maxRows,
			SubmitOnEnter: &submitOnEnter,
		},
	)

	composerBar := uiNode{
		Type:     "column",
		Gap:      &gap,
		Children: composerChildren,
	}

	rightStatus := statusLabel
	if usageSize > 0 {
		rightStatus = fmt.Sprintf("Ctx %dk/%dk • %s", usageUsed/1024, usageSize/1024, statusLabel)
	}
	modelShort := currentModelID
	if modelShort == "" {
		modelShort = th.Mode
	}

	return uiNode{
		Type: "column",
		Children: []uiNode{
			toolbar,
			bodyNode,
			composerBar,
			{
				Type:  "status_bar",
				Left:  fmt.Sprintf("%s • %s", th.Title, modelShort),
				Right: rightStatus,
			},
		},
	}
}

func renderSlashCommandPopup(gap float32) uiNode {
	cmds := matchingSlashCommands(draftInput)
	if len(cmds) > 8 {
		cmds = cmds[:8]
	}
	var rows []uiNode
	for _, c := range cmds {
		tag := ""
		if c.Source == "acp" {
			tag = " [ACP]"
		}
		rows = append(rows, uiNode{
			Type:  "selectable_row",
			ID:    "slash-" + c.Name,
			Label: fmt.Sprintf("/%s%s — %s", c.Name, tag, c.Description),
		})
	}
	if len(rows) == 0 {
		rows = append(rows, uiNode{
			Type:  "text",
			Text:  "No matching slash commands.",
			Muted: true,
		})
	}
	return uiNode{
		Type: "card",
		Tone: "accent",
		Gap:  &gap,
		Children: append([]uiNode{
			{Type: "text", Text: "Slash Commands (/help for full list)", Bold: true},
		}, rows...),
	}
}

func renderSettingsView(th *chatThread, gap, pad float32) uiNode {
	sections := []uiNode{
		{
			Type:    "row",
			Justify: "between",
			Children: []uiNode{
				{Type: "text", Text: "ACP Settings", Bold: true},
				{Type: "button", ID: "close-overlay", Label: "Done", Primary: true, Tooltip: "Close ACP settings"},
			},
		},
	}

	// Effort selector
	effOpt := findEffortConfigOption()
	var effBtns []uiNode
	if effOpt != nil && len(effOpt.Options) > 0 {
		for _, opt := range effOpt.Options {
			lbl := opt.Name
			if lbl == "" {
				lbl = opt.Value
			}
			effBtns = append(effBtns, uiNode{
				Type:    "button",
				ID:      "cfg-" + effOpt.ID + "=" + opt.Value,
				Label:   lbl,
				Primary: strings.EqualFold(effOpt.CurrentValue, opt.Value),
				Tooltip: fmt.Sprintf("Set %s to %s", effOpt.Name, lbl),
			})
		}
	} else {
		curEff := currentEffort()
		for _, eff := range []string{"low", "medium", "high", "xhigh"} {
			effBtns = append(effBtns, uiNode{
				Type:    "button",
				ID:      "effort-" + eff,
				Label:   strings.ToUpper(eff[:1]) + eff[1:],
				Primary: curEff == eff,
				Tooltip: "Set reasoning effort to " + eff,
			})
		}
	}
	effortTitle := "Reasoning Effort"
	if effOpt != nil && effOpt.Name != "" {
		effortTitle = effOpt.Name
	}
	sections = append(sections, uiNode{
		Type: "card",
		Tone: "assistant",
		Gap:  &gap,
		Children: []uiNode{
			{Type: "text", Text: effortTitle, Bold: true},
			{Type: "row", Gap: &gap, Children: effBtns},
		},
	})

	// Models exposed by ACP
	var modelRows []uiNode
	if len(availableModels) == 0 {
		modelRows = append(modelRows, uiNode{
			Type:  "text",
			Text:  "Connect to ACP to load available models.",
			Muted: true,
		})
	} else {
		for _, m := range availableModels {
			modelRows = append(modelRows, uiNode{
				Type:     "selectable_row",
				ID:       "model-" + m.ID,
				Label:    fmt.Sprintf("%s (%s)", m.Name, m.ID),
				Selected: m.ID == currentModelID,
			})
		}
	}
	sections = append(sections, uiNode{
		Type:     "section",
		Title:    "ACP Models",
		Children: modelRows,
	})

	// Dynamic ACP ConfigOptions (if server advertises any)
	for _, cfg := range configOptions {
		if effOpt != nil && len(effOpt.Options) > 0 && cfg.ID == effOpt.ID {
			continue
		}
		var optBtns []uiNode
		for _, opt := range cfg.Options {
			optBtns = append(optBtns, uiNode{
				Type:    "button",
				ID:      "cfg-" + cfg.ID + "=" + opt.Value,
				Label:   opt.Name,
				Primary: cfg.CurrentValue == opt.Value,
			})
		}
		sections = append(sections, uiNode{
			Type: "card",
			Gap:  &gap,
			Children: []uiNode{
				{Type: "text", Text: cfg.Name, Bold: true},
				{Type: "row", Gap: &gap, Children: optBtns},
			},
		})
	}

	return uiNode{
		Type:     "scroll_column",
		ID:       "acp-settings-scroll",
		Gap:      &gap,
		Pad:      &pad,
		Children: sections,
	}
}

func renderHistoryView(gap, pad float32) uiNode {
	var rows []uiNode
	for i := len(threads) - 1; i >= 0; i-- {
		t := threads[i]
		rows = append(rows, uiNode{
			Type:     "selectable_row",
			ID:       "thread-" + t.ID,
			Label:    fmt.Sprintf("%s (%d msgs)", t.Title, len(t.Messages)),
			Selected: t.ID == activeThreadID,
		})
	}
	return uiNode{
		Type: "scroll_column",
		ID:   "thread-history-list",
		Gap:  &gap,
		Pad:  &pad,
		Children: []uiNode{
			{
				Type:    "row",
				Justify: "between",
				Children: []uiNode{
					{Type: "text", Text: "Conversation Threads", Bold: true},
					{Type: "button", ID: "close-overlay", Label: "Done", Primary: true, Tooltip: "Close thread history"},
				},
			},
			{Type: "section", Title: "Recent", Children: rows},
		},
	}
}

func renderMessageStream(th *chatThread, gap, pad float32) uiNode {
	var items []uiNode

	if len(th.Plan) > 0 {
		var planRows []uiNode
		for _, p := range th.Plan {
			icon := "○"
			if p.Status == "completed" {
				icon = "✓"
			} else if p.Status == "in_progress" {
				icon = "◐"
			}
			planRows = append(planRows, uiNode{
				Type:  "text",
				Text:  fmt.Sprintf("%s %s", icon, p.Content),
				Muted: p.Status == "completed",
			})
		}
		items = append(items, uiNode{
			Type: "card",
			Tone: "accent",
			Children: []uiNode{
				{Type: "text", Text: "Agent Plan", Bold: true},
				{Type: "column", Gap: &gap, Children: planRows},
			},
		})
	}

	for msgIdx, m := range th.Messages {
		items = append(items, renderMessageCard(m, msgIdx, gap))
	}

	if th.PendingPerm != nil {
		var optBtns []uiNode
		hasAllow := false
		for _, o := range th.PendingPerm.Options {
			isAllow := strings.Contains(strings.ToLower(o.Kind), "allow")
			if isAllow {
				hasAllow = true
			}
			optBtns = append(optBtns, uiNode{
				Type:    "button",
				ID:      "perm-" + o.ID,
				Label:   o.Name,
				Primary: isAllow,
			})
		}
		if hasAllow && !allowAllCommands {
			optBtns = append(optBtns, uiNode{
				Type:    "button",
				ID:      "perm-allow-all",
				Label:   "Allow All Commands",
				Tone:    "warning",
				Tooltip: "Approve this request and automatically allow future ACP commands",
			})
		}
		items = append(items, uiNode{
			Type: "card",
			Tone: "warning",
			Children: []uiNode{
				{Type: "text", Text: "Permission Request: " + th.PendingPerm.Title, Bold: true},
				{Type: "row", Gap: &gap, Children: optBtns},
			},
		})
	}

	return uiNode{
		Type:     "scroll_column",
		ID:       "chat-history",
		Gap:      &gap,
		Pad:      &pad,
		Children: items,
	}
}

func renderMessageCard(m chatMessage, msgIdx int, gap float32) uiNode {
	tone := "assistant"
	roleTitle := "Antigravity (ACP)"
	if m.Role == "user" {
		tone = "user"
		roleTitle = "You"
	} else if m.Role == "error" {
		tone = "error"
		roleTitle = "Error"
	}

	children := []uiNode{
		{Type: "text", Text: roleTitle, Bold: true, Muted: m.Role != "user"},
	}

	if m.Thought != "" {
		tid := "thought-" + m.ID
		children = append(children, uiNode{
			Type:  "collapsible",
			ID:    tid,
			Title: "Thinking",
			Badge: fmt.Sprintf("%d chars", len(m.Thought)),
			Open:  expandedNodes[tid],
			Children: []uiNode{
				{Type: "text", Text: m.Thought, Muted: true},
			},
		})
	}

	for toolIdx, tc := range m.ToolCalls {
		cid := "tool-" + m.ID + "-" + tc.ID
		var tcChildren []uiNode
		if tc.Detail != "" {
			tcChildren = append(tcChildren, uiNode{
				Type: "code_block",
				ID:   fmt.Sprintf("tool-code-%d-%d", msgIdx, toolIdx),
				Code: tc.Detail,
			})
		}
		badge := tc.Status
		if badge == "" {
			badge = "running"
		}
		children = append(children, uiNode{
			Type:     "collapsible",
			ID:       cid,
			Title:    "Tool: " + tc.Title,
			Badge:    badge,
			Open:     expandedNodes[cid],
			Children: tcChildren,
		})
	}

	mdNodes := renderMarkdownNodes(m.ID, m.Body)
	if len(mdNodes) > 0 {
		children = append(children, mdNodes...)
	} else if m.Role == "assistant" {
		children = append(children, uiNode{Type: "text", Text: "Thinking...", Muted: true})
	}

	return uiNode{
		Type:     "card",
		Tone:     tone,
		Gap:      &gap,
		Children: children,
	}
}
