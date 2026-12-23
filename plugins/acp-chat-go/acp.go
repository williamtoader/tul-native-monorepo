package main

import (
	"encoding/json"
	"fmt"
	"strings"
)

type acpModelInfo struct {
	ID   string `json:"modelId"`
	Name string `json:"name"`
}

type acpModeInfo struct {
	ID          string `json:"id"`
	Name        string `json:"name"`
	Description string `json:"description"`
}

type acpConfigOptionValue struct {
	Value string `json:"value"`
	Name  string `json:"name"`
}

type acpConfigOption struct {
	ID           string                 `json:"id"`
	Name         string                 `json:"name"`
	Category     string                 `json:"category"`
	CurrentValue string                 `json:"currentValue"`
	Options      []acpConfigOptionValue `json:"options"`
}

func sendJsonRpc(method string, params any) int {
	id := nextRpcID
	nextRpcID++
	msg := map[string]any{
		"jsonrpc": "2.0",
		"id":      id,
		"method":  method,
		"params":  params,
	}
	raw, _ := json.Marshal(msg)
	raw = append(raw, '\n')
	if toolHandle > 0 {
		wp, wl := bytesPtrLen(raw)
		hostToolWrite(toolHandle, wp, wl)
	}
	return id
}

func sendJsonRpcResult(id any, result any) {
	msg := map[string]any{
		"jsonrpc": "2.0",
		"id":      id,
		"result":  result,
	}
	raw, _ := json.Marshal(msg)
	raw = append(raw, '\n')
	if toolHandle > 0 {
		wp, wl := bytesPtrLen(raw)
		hostToolWrite(toolHandle, wp, wl)
	}
}

func connectAcp() {
	if toolHandle > 0 {
		hostToolKill(toolHandle)
		toolHandle = -1
	}
	ctx := getActiveContext()
	req, _ := json.Marshal(map[string]any{
		"program": "agy",
		"args":    []string{"acp", "--stdio", "--include-default-customizations"},
		"cwd":     ctx.WorkspaceRoot,
	})
	rp, rl := bytesPtrLen(req)
	h := hostToolSpawn(rp, rl)
	if h <= 0 {
		statusLabel = fmt.Sprintf("Spawn failed (%d)", h)
		toastMsg("error", "Failed to spawn agy acp --stdio")
		return
	}
	toolHandle = h
	sessionID = ""
	readBuf = nil
	isStreaming = false
	statusLabel = "Initializing ACP..."

	mcpList := any([]any{})
	if len(ctx.McpServers) > 0 {
		mcpList = ctx.McpServers
	}
	sendJsonRpc("initialize", map[string]any{
		"protocolVersion":    1,
		"clientCapabilities": map[string]any{},
	})
	sendJsonRpc("session/new", map[string]any{
		"cwd":        ctx.WorkspaceRoot,
		"mcpServers": mcpList,
	})
}

func cancelActivePrompt() {
	if toolHandle > 0 && sessionID != "" {
		msg := map[string]any{
			"jsonrpc": "2.0",
			"method":  "session/cancel",
			"params":  map[string]any{"sessionId": sessionID},
		}
		raw, _ := json.Marshal(msg)
		raw = append(raw, '\n')
		wp, wl := bytesPtrLen(raw)
		hostToolWrite(toolHandle, wp, wl)
	}
	isStreaming = false
	statusLabel = "Cancelled"
}

func setAcpMode(mode string) {
	th := currentThread()
	th.Mode = mode
	if toolHandle > 0 && sessionID != "" {
		sendJsonRpc("session/set_mode", map[string]any{
			"sessionId": sessionID,
			"modeId":    mode,
		})
	}
	saveThreadsToKV()
	saveModelSettingsToKV()
}

func syncEffortFromModel(id string) {
	lower := strings.ToLower(id)
	for _, eff := range []string{"xhigh", "high", "medium", "low"} {
		if strings.HasSuffix(lower, "-"+eff) {
			selectedEffort = eff
			return
		}
	}
}

func setAcpModel(modelID string) {
	currentModelID = modelID
	syncEffortFromModel(modelID)
	if toolHandle > 0 && sessionID != "" {
		sendJsonRpc("session/set_model", map[string]any{
			"sessionId": sessionID,
			"modelId":   modelID,
		})
	}
	saveModelSettingsToKV()
}

func findEffortConfigOption() *acpConfigOption {
	for i := range configOptions {
		lower := strings.ToLower(configOptions[i].ID + " " + configOptions[i].Category + " " + configOptions[i].Name)
		if strings.Contains(lower, "effort") || strings.Contains(lower, "thought") || strings.Contains(lower, "thinking") {
			return &configOptions[i]
		}
	}
	return nil
}

func matchConfigOptionValue(opt *acpConfigOption, val string) (string, bool) {
	if opt == nil {
		return "", false
	}
	if len(opt.Options) == 0 {
		return val, true
	}
	for _, o := range opt.Options {
		if strings.EqualFold(o.Value, val) || strings.EqualFold(o.Name, val) {
			return o.Value, true
		}
	}
	return "", false
}

func setAcpConfigOption(configID, value string) {
	canonical := value
	for i := range configOptions {
		if configOptions[i].ID == configID {
			matched, ok := matchConfigOptionValue(&configOptions[i], value)
			if !ok {
				return
			}
			canonical = matched
			configOptions[i].CurrentValue = canonical
			break
		}
	}
	if savedConfigValues == nil {
		savedConfigValues = map[string]string{}
	}
	savedConfigValues[configID] = canonical
	if effOpt := findEffortConfigOption(); effOpt != nil && effOpt.ID == configID {
		selectedEffort = strings.ToLower(canonical)
	}
	if strings.EqualFold(configID, "model") {
		currentModelID = canonical
		syncEffortFromModel(canonical)
	}
	if toolHandle > 0 && sessionID != "" {
		sendJsonRpc("session/set_config_option", map[string]any{
			"sessionId": sessionID,
			"configId":  configID,
			"value":     canonical,
		})
	}
	saveModelSettingsToKV()
}

func currentEffort() string {
	if opt := findEffortConfigOption(); opt != nil && opt.CurrentValue != "" {
		return strings.ToLower(opt.CurrentValue)
	}
	for _, eff := range []string{"xhigh", "high", "medium", "low"} {
		if strings.HasSuffix(strings.ToLower(currentModelID), "-"+eff) {
			return eff
		}
	}
	return selectedEffort
}

func setAcpEffort(effort string) bool {
	eff := strings.ToLower(strings.TrimSpace(effort))
	if eff == "" {
		return false
	}
	if opt := findEffortConfigOption(); opt != nil {
		canonical, ok := matchConfigOptionValue(opt, eff)
		if !ok {
			return false
		}
		selectedEffort = strings.ToLower(canonical)
		setAcpConfigOption(opt.ID, canonical)
		return true
	}
	selectedEffort = eff
	if currentModelID != "" {
		base := currentModelID
		for _, suffix := range []string{"-xhigh", "-high", "-medium", "-low"} {
			base = strings.TrimSuffix(base, suffix)
		}
		candidate := base + "-" + eff
		for _, m := range availableModels {
			if strings.EqualFold(m.ID, candidate) {
				setAcpModel(m.ID)
				return true
			}
		}
	}
	saveModelSettingsToKV()
	return true
}

func sendPrompt(prompt string) {
	prompt = strings.TrimSpace(prompt)
	if prompt == "" {
		return
	}
	th := currentThread()
	ctx := getActiveContext()
	fullPrompt := prompt
	if includeActiveFile && ctx.ActiveFile != nil && *ctx.ActiveFile != "" {
		fullPrompt = fmt.Sprintf("[Active file: %s]\n\n%s", *ctx.ActiveFile, prompt)
	}

	if th.Title == "New Thread" {
		title := prompt
		if len(title) > 36 {
			title = title[:36] + "..."
		}
		th.Title = title
	}
	th.Messages = append(th.Messages, chatMessage{
		ID:   nextMsgID(),
		Role: "user",
		Body: prompt,
	})
	th.Messages = append(th.Messages, chatMessage{
		ID:   nextMsgID(),
		Role: "assistant",
		Body: "",
	})
	pendingIdx = len(th.Messages) - 1
	isStreaming = true
	saveThreadsToKV()

	if toolHandle <= 0 {
		connectAcp()
	}
	if toolHandle <= 0 {
		isStreaming = false
		return
	}
	promptCallID = sendJsonRpc("session/prompt", map[string]any{
		"sessionId": sessionID,
		"prompt": []map[string]any{
			{"type": "text", "text": fullPrompt},
		},
	})
}

func resolvePermission(optionID string) {
	th := currentThread()
	if th.PendingPerm == nil {
		return
	}
	sendJsonRpcResult(th.PendingPerm.RpcID, map[string]any{
		"outcome": map[string]any{
			"outcome":  "selected",
			"optionId": optionID,
		},
	})
	th.PendingPerm = nil
	saveThreadsToKV()
}

func parseSessionNewResult(res map[string]any) {
	wantModel := currentModelID
	wantEffort := selectedEffort
	wantMode := currentThread().Mode

	if modelsObj, ok := res["models"].(map[string]any); ok {
		if cur, ok := modelsObj["currentModelId"].(string); ok && cur != "" {
			currentModelID = cur
			syncEffortFromModel(cur)
		}
		if rawList, ok := modelsObj["availableModels"].([]any); ok {
			availableModels = nil
			for _, item := range rawList {
				if m, ok := item.(map[string]any); ok {
					id, _ := m["modelId"].(string)
					name, _ := m["name"].(string)
					if id != "" {
						if name == "" {
							name = id
						}
						availableModels = append(availableModels, acpModelInfo{ID: id, Name: name})
					}
				}
			}
		}
	}
	if modesObj, ok := res["modes"].(map[string]any); ok {
		if cur, ok := modesObj["currentModeId"].(string); ok && cur != "" {
			currentThread().Mode = cur
		}
		if rawList, ok := modesObj["availableModes"].([]any); ok {
			availableModes = nil
			for _, item := range rawList {
				if m, ok := item.(map[string]any); ok {
					id, _ := m["id"].(string)
					name, _ := m["name"].(string)
					desc, _ := m["description"].(string)
					if id != "" {
						if name == "" {
							name = id
						}
						availableModes = append(availableModes, acpModeInfo{ID: id, Name: name, Description: desc})
					}
				}
			}
		}
	}
	if rawCfg, ok := res["configOptions"]; ok {
		parseConfigOptions(rawCfg)
	}

	if hasSavedModelSettings || wantModel != "" || len(savedConfigValues) > 0 {
		if wantModel != "" && wantModel != currentModelID {
			modelAvailable := len(availableModels) == 0
			for _, m := range availableModels {
				if m.ID == wantModel {
					modelAvailable = true
					break
				}
			}
			if modelAvailable {
				setAcpModel(wantModel)
			}
		}
		for cid, val := range savedConfigValues {
			for i := range configOptions {
				if configOptions[i].ID == cid {
					if canonical, ok := matchConfigOptionValue(&configOptions[i], val); ok && configOptions[i].CurrentValue != canonical {
						setAcpConfigOption(cid, canonical)
					}
					break
				}
			}
		}
		if wantEffort != "" && !strings.EqualFold(wantEffort, currentEffort()) {
			if effOpt := findEffortConfigOption(); effOpt != nil {
				if canonical, ok := matchConfigOptionValue(effOpt, wantEffort); ok {
					setAcpEffort(canonical)
				}
			} else {
				setAcpEffort(wantEffort)
			}
		}
		if wantMode != "" && wantMode != currentThread().Mode {
			modeAvailable := len(availableModes) == 0
			for _, m := range availableModes {
				if m.ID == wantMode {
					modeAvailable = true
					break
				}
			}
			if modeAvailable {
				setAcpMode(wantMode)
			}
		}
	}
}

func parseConfigOptions(raw any) {
	b, err := json.Marshal(raw)
	if err != nil {
		return
	}
	var parsed []acpConfigOption
	if json.Unmarshal(b, &parsed) == nil {
		configOptions = parsed
		if opt := findEffortConfigOption(); opt != nil && opt.CurrentValue != "" {
			selectedEffort = strings.ToLower(opt.CurrentValue)
		}
	}
}

func processAcpLine(line string) bool {
	var msg map[string]any
	if err := json.Unmarshal([]byte(line), &msg); err != nil {
		return false
	}

	if res, ok := msg["result"].(map[string]any); ok {
		if sid, ok := res["sessionId"].(string); ok && sid != "" {
			sessionID = sid
			statusLabel = "Connected (" + sid[:min(8, len(sid))] + ")"
			parseSessionNewResult(res)
			return true
		}
		if idFloat, ok := msg["id"].(float64); ok && int(idFloat) == promptCallID {
			isStreaming = false
			saveThreadsToKV()
			return true
		}
	}
	if errObj, ok := msg["error"].(map[string]any); ok {
		isStreaming = false
		errMsg, _ := errObj["message"].(string)
		th := currentThread()
		th.Messages = append(th.Messages, chatMessage{
			ID:   nextMsgID(),
			Role: "error",
			Body: "ACP Error: " + errMsg,
		})
		saveThreadsToKV()
		return true
	}

	method, _ := msg["method"].(string)
	params, _ := msg["params"].(map[string]any)
	switch method {
	case "session/request_permission":
		return handlePermissionRequest(msg["id"], params)
	case "session/update":
		return handleSessionUpdate(params)
	}
	return false
}

func pickAutoApproveOption(opts []permOption) (permOption, bool) {
	for _, o := range opts {
		if strings.EqualFold(o.Kind, "allow_always") {
			return o, true
		}
	}
	for _, o := range opts {
		if strings.EqualFold(o.Kind, "allow_once") {
			return o, true
		}
	}
	for _, o := range opts {
		if strings.Contains(strings.ToLower(o.Kind), "allow") {
			return o, true
		}
	}
	return permOption{}, false
}

func handlePermissionRequest(rpcID any, params map[string]any) bool {
	if params == nil {
		return false
	}
	title := "Permission Required"
	if tc, ok := params["toolCall"].(map[string]any); ok {
		if t, ok := tc["title"].(string); ok && t != "" {
			title = t
		}
	}
	var opts []permOption
	if rawOpts, ok := params["options"].([]any); ok {
		for _, item := range rawOpts {
			if m, ok := item.(map[string]any); ok {
				oid, _ := m["optionId"].(string)
				name, _ := m["name"].(string)
				kind, _ := m["kind"].(string)
				if oid != "" {
					opts = append(opts, permOption{ID: oid, Name: name, Kind: kind})
				}
			}
		}
	}
	if allowAllCommands {
		if opt, ok := pickAutoApproveOption(opts); ok {
			sendJsonRpcResult(rpcID, map[string]any{
				"outcome": map[string]any{
					"outcome":  "selected",
					"optionId": opt.ID,
				},
			})
			appendLocalInfo("Auto-approved", title)
			return true
		}
	}
	th := currentThread()
	th.PendingPerm = &pendingPermission{
		RpcID:   rpcID,
		Title:   title,
		Options: opts,
	}
	return true
}

func handleSessionUpdate(params map[string]any) bool {
	if params == nil {
		return false
	}
	update, ok := params["update"].(map[string]any)
	if !ok {
		return false
	}
	kind, _ := update["sessionUpdate"].(string)
	th := currentThread()

	ensureAssistant := func() *chatMessage {
		if pendingIdx >= 0 && pendingIdx < len(th.Messages) && th.Messages[pendingIdx].Role == "assistant" {
			return &th.Messages[pendingIdx]
		}
		th.Messages = append(th.Messages, chatMessage{
			ID:   nextMsgID(),
			Role: "assistant",
		})
		pendingIdx = len(th.Messages) - 1
		return &th.Messages[pendingIdx]
	}

	switch kind {
	case "agent_message_chunk":
		if content, ok := update["content"].(map[string]any); ok {
			if txt, ok := content["text"].(string); ok && txt != "" {
				m := ensureAssistant()
				m.Body += txt
				return true
			}
		}
	case "agent_thought_chunk":
		if content, ok := update["content"].(map[string]any); ok {
			if txt, ok := content["text"].(string); ok && txt != "" {
				m := ensureAssistant()
				m.Thought += txt
				return true
			}
		}
	case "plan":
		if entries, ok := update["entries"].([]any); ok {
			var plan []planEntry
			for _, item := range entries {
				if e, ok := item.(map[string]any); ok {
					content, _ := e["content"].(string)
					status, _ := e["status"].(string)
					plan = append(plan, planEntry{Content: content, Status: status})
				}
			}
			th.Plan = plan
			return true
		}
	case "tool_call", "tool_call_update":
		tcID, _ := update["toolCallId"].(string)
		title, _ := update["title"].(string)
		status, _ := update["status"].(string)
		tcKind, _ := update["kind"].(string)
		detail := formatToolDetail(update["rawInput"], update["rawOutput"], update["content"])
		m := ensureAssistant()
		for i := range m.ToolCalls {
			if m.ToolCalls[i].ID == tcID {
				if title != "" {
					m.ToolCalls[i].Title = title
				}
				if status != "" {
					m.ToolCalls[i].Status = status
				}
				if detail != "" {
					m.ToolCalls[i].Detail = detail
				}
				return true
			}
		}
		m.ToolCalls = append(m.ToolCalls, toolCallInfo{
			ID:     tcID,
			Title:  title,
			Kind:   tcKind,
			Status: status,
			Detail: detail,
		})
		return true
	case "current_mode_update":
		if modeID, ok := update["currentModeId"].(string); ok && modeID != "" {
			th.Mode = modeID
			return true
		}
	case "available_commands_update":
		if rawCmds, ok := update["availableCommands"].([]any); ok {
			acpCommands = nil
			for _, item := range rawCmds {
				if c, ok := item.(map[string]any); ok {
					name, _ := c["name"].(string)
					desc, _ := c["description"].(string)
					if name != "" {
						acpCommands = append(acpCommands, slashCommand{
							Name:        name,
							Description: desc,
							Source:      "acp",
						})
					}
				}
			}
			return true
		}
	case "usage_update":
		if used, ok := update["used"].(float64); ok {
			usageUsed = int64(used)
		}
		if size, ok := update["size"].(float64); ok {
			usageSize = int64(size)
		}
		return true
	case "config_option_update":
		if rawCfg, ok := update["configOptions"]; ok {
			parseConfigOptions(rawCfg)
			return true
		}
	}
	return false
}

func formatToolDetail(rawInput, rawOutput, content any) string {
	var parts []string
	if rawInput != nil {
		if b, err := json.MarshalIndent(rawInput, "", "  "); err == nil && string(b) != "null" && string(b) != "{}" {
			parts = append(parts, "Input:\n"+string(b))
		}
	}
	if rawOutput != nil {
		switch v := rawOutput.(type) {
		case string:
			if strings.TrimSpace(v) != "" {
				parts = append(parts, "Output:\n"+v)
			}
		default:
			if b, err := json.MarshalIndent(v, "", "  "); err == nil && string(b) != "null" {
				parts = append(parts, "Output:\n"+string(b))
			}
		}
	}
	if len(parts) == 0 && content != nil {
		if b, err := json.MarshalIndent(content, "", "  "); err == nil && string(b) != "null" {
			parts = append(parts, string(b))
		}
	}
	return strings.Join(parts, "\n\n")
}
