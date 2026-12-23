package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"runtime/debug"
	"strings"
)

type permOption struct {
	ID   string `json:"id"`
	Name string `json:"name"`
	Kind string `json:"kind"`
}

type pendingPermission struct {
	RpcID   any          `json:"-"`
	Title   string       `json:"title"`
	Options []permOption `json:"options"`
}

type toolCallInfo struct {
	ID     string `json:"id"`
	Title  string `json:"title"`
	Kind   string `json:"kind"`
	Status string `json:"status"`
	Detail string `json:"detail"`
}

type planEntry struct {
	Content string `json:"content"`
	Status  string `json:"status"`
}

type chatMessage struct {
	ID        string         `json:"id"`
	Role      string         `json:"role"`
	Body      string         `json:"body"`
	Thought   string         `json:"thought,omitempty"`
	ToolCalls []toolCallInfo `json:"tool_calls,omitempty"`
}

type chatThread struct {
	ID          string             `json:"id"`
	Title       string             `json:"title"`
	Mode        string             `json:"mode"`
	Messages    []chatMessage      `json:"messages"`
	Plan        []planEntry        `json:"plan,omitempty"`
	PendingPerm *pendingPermission `json:"-"`
}

var (
	toolHandle        int32 = -1
	sessionID         string
	nextRpcID         = 1
	promptCallID      = -1
	statusLabel       = "Disconnected"
	readBuf           []byte
	tickBuf           [8192]byte
	isStreaming       bool
	showHistory       bool
	showSettings      bool
	showCommands      bool
	includeActiveFile = true
	allowAllCommands  = false
	pendingIdx        = -1
	msgSeq            = 1
	threadSeq         = 1
	threads           []*chatThread
	activeThreadID    string
	expandedNodes     = map[string]bool{}
	draftInput        string

	availableModels       []acpModelInfo
	currentModelID        string
	selectedEffort        = "high"
	availableModes        []acpModeInfo
	configOptions         []acpConfigOption
	savedConfigValues     = map[string]string{}
	hasSavedModelSettings bool
	acpCommands           []slashCommand
	usageUsed             int64
	usageSize             int64
)

type persistedModelSettings struct {
	ModelID           string            `json:"model_id,omitempty"`
	Effort            string            `json:"effort,omitempty"`
	Mode              string            `json:"mode,omitempty"`
	IncludeActiveFile *bool             `json:"include_active_file,omitempty"`
	AllowAllCommands  *bool             `json:"allow_all_commands,omitempty"`
	ConfigValues      map[string]string `json:"config_values,omitempty"`
}

func nextMsgID() string {
	id := fmt.Sprintf("m%d", msgSeq)
	msgSeq++
	return id
}

func currentThread() *chatThread {
	for _, t := range threads {
		if t.ID == activeThreadID {
			return t
		}
	}
	if len(threads) == 0 {
		t := &chatThread{ID: "t1", Title: "New Thread", Mode: "default"}
		threads = append(threads, t)
		activeThreadID = t.ID
		return t
	}
	activeThreadID = threads[0].ID
	return threads[0]
}

func createNewThread() {
	threadSeq++
	t := &chatThread{
		ID:    fmt.Sprintf("t%d", threadSeq),
		Title: "New Thread",
		Mode:  currentThread().Mode,
	}
	threads = append(threads, t)
	activeThreadID = t.ID
	pendingIdx = -1
	showHistory = false
	showSettings = false
	saveThreadsToKV()
}

func saveThreadsToKV() {
	if raw, err := json.Marshal(threads); err == nil {
		kvSet("threads_v1", raw)
	}
}

func loadThreadsFromKV() {
	if raw, ok := kvGet("threads_v1"); ok && len(raw) > 0 {
		var loaded []*chatThread
		if err := json.Unmarshal(raw, &loaded); err == nil && len(loaded) > 0 {
			threads = loaded
			activeThreadID = threads[len(threads)-1].ID
			threadSeq = len(threads) + 1
			return
		}
	}
	threads = []*chatThread{{ID: "t1", Title: "New Thread", Mode: "default"}}
	activeThreadID = "t1"
}

func saveModelSettingsToKV() {
	include := includeActiveFile
	allowAll := allowAllCommands
	payload := persistedModelSettings{
		ModelID:           currentModelID,
		Effort:            selectedEffort,
		Mode:              currentThread().Mode,
		IncludeActiveFile: &include,
		AllowAllCommands:  &allowAll,
		ConfigValues:      savedConfigValues,
	}
	if raw, err := json.Marshal(payload); err == nil {
		kvSet("model_settings_v1", raw)
		hasSavedModelSettings = true
	}
}

func saveAllowAllToKV() {
	val := []byte("false")
	if allowAllCommands {
		val = []byte("true")
	}
	kvSet("acp_allow_all_v1", val)
}

func loadAllowAllFromKV() {
	if raw, ok := kvGet("acp_allow_all_v1"); ok && len(raw) > 0 {
		allowAllCommands = strings.EqualFold(strings.TrimSpace(string(raw)), "true")
	}
}

func loadModelSettingsFromKV() {
	raw, ok := kvGet("model_settings_v1")
	if !ok || len(raw) == 0 {
		return
	}
	var loaded persistedModelSettings
	if err := json.Unmarshal(raw, &loaded); err != nil {
		return
	}
	if loaded.ModelID != "" {
		currentModelID = loaded.ModelID
	}
	if loaded.Effort != "" {
		selectedEffort = loaded.Effort
	}
	if loaded.Mode != "" {
		currentThread().Mode = loaded.Mode
	}
	if loaded.IncludeActiveFile != nil {
		includeActiveFile = *loaded.IncludeActiveFile
	}
	if loaded.AllowAllCommands != nil {
		allowAllCommands = *loaded.AllowAllCommands
	}
	if len(loaded.ConfigValues) > 0 {
		savedConfigValues = loaded.ConfigValues
	}
	hasSavedModelSettings = true
}

func pluginInit() int32 {
	debug.SetMemoryLimit(48 << 20)
	loadThreadsFromKV()
	loadModelSettingsFromKV()
	loadAllowAllFromKV()
	logMsg("info", "acp-chat-go (Zed-style) initialized")
	return 0
}

func recoverPluginPanic(name string) {
	if r := recover(); r != nil {
		logMsg("error", fmt.Sprintf("panic in %s: %v", name, r))
	}
}

func pluginRender(_ptr, _len int32) (res int64) {
	defer recoverPluginPanic("pluginRender")
	raw, _ := json.Marshal(renderChatPanel())
	return packHostBytes(raw)
}

func pluginOnEvent(ptr, length int32) (res int32) {
	defer recoverPluginPanic("pluginOnEvent")
	raw := takeGuestBytes(ptr, length)
	var ev uiEvent
	if err := json.Unmarshal(raw, &ev); err != nil {
		return 0
	}
	switch ev.Type {
	case "click":
		switch {
		case ev.ID == "connect-acp", ev.ID == "connect-acp-empty":
			connectAcp()
			return 1
		case ev.ID == "toggle-history":
			showHistory = !showHistory
			showSettings = false
			return 1
		case ev.ID == "toggle-settings":
			showSettings = !showSettings
			showHistory = false
			return 1
		case ev.ID == "close-overlay":
			showSettings = false
			showHistory = false
			return 1
		case ev.ID == "toggle-commands":
			showCommands = !showCommands
			return 1
		case ev.ID == "new-thread":
			createNewThread()
			return 1
		case ev.ID == "toggle-context":
			includeActiveFile = !includeActiveFile
			saveModelSettingsToKV()
			return 1
		case ev.ID == "toggle-allow-all":
			allowAllCommands = !allowAllCommands
			saveAllowAllToKV()
			saveModelSettingsToKV()
			if allowAllCommands {
				if th := currentThread(); th.PendingPerm != nil {
					if opt, ok := pickAutoApproveOption(th.PendingPerm.Options); ok {
						title := th.PendingPerm.Title
						resolvePermission(opt.ID)
						appendLocalInfo("Auto-Approved", fmt.Sprintf("Enabled Allow All Commands and approved: %s", title))
					}
				}
			}
			return 1
		case ev.ID == "perm-allow-all":
			allowAllCommands = true
			saveAllowAllToKV()
			saveModelSettingsToKV()
			if th := currentThread(); th.PendingPerm != nil {
				if opt, ok := pickAutoApproveOption(th.PendingPerm.Options); ok {
					title := th.PendingPerm.Title
					resolvePermission(opt.ID)
					appendLocalInfo("Auto-Approved", fmt.Sprintf("Enabled Allow All Commands and approved: %s", title))
				}
			}
			return 1
		case ev.ID == "stop-stream":
			cancelActivePrompt()
			return 1
		case strings.HasPrefix(ev.ID, "mode-"):
			setAcpMode(strings.TrimPrefix(ev.ID, "mode-"))
			return 1
		case strings.HasPrefix(ev.ID, "effort-"):
			setAcpEffort(strings.TrimPrefix(ev.ID, "effort-"))
			return 1
		case strings.HasPrefix(ev.ID, "cfg-"):
			rest := strings.TrimPrefix(ev.ID, "cfg-")
			if cid, val, ok := strings.Cut(rest, "="); ok {
				setAcpConfigOption(cid, val)
			}
			return 1
		case strings.HasPrefix(ev.ID, "perm-"):
			resolvePermission(strings.TrimPrefix(ev.ID, "perm-"))
			return 1
		case strings.HasPrefix(ev.ID, "thought-") || strings.HasPrefix(ev.ID, "tool-"):
			expandedNodes[ev.ID] = !expandedNodes[ev.ID]
			return 1
		}
	case "select_row":
		switch {
		case strings.HasPrefix(ev.ID, "thread-"):
			activeThreadID = strings.TrimPrefix(ev.ID, "thread-")
			pendingIdx = -1
			showHistory = false
			showSettings = false
			return 1
		case strings.HasPrefix(ev.ID, "model-"):
			setAcpModel(strings.TrimPrefix(ev.ID, "model-"))
			return 1
		case strings.HasPrefix(ev.ID, "slash-"):
			runSlashByName(strings.TrimPrefix(ev.ID, "slash-"))
			return 1
		}
	case "input_change":
		if ev.ID == "chat-input" {
			draftInput = ev.Value
			wantsCmds := strings.HasPrefix(strings.TrimSpace(ev.Value), "/")
			if wantsCmds != showCommands {
				showCommands = wantsCmds
				return 1
			}
		}
	case "input_submit":
		if ev.ID == "chat-input" {
			showHistory = false
			showSettings = false
			showCommands = false
			draftInput = ""
			if !handleSlashCommand(ev.Value) {
				sendPrompt(ev.Value)
			}
			return 1
		}
	}
	return 0
}

func pluginOnCommand(ptr, length int32) (res int32) {
	defer recoverPluginPanic("pluginOnCommand")
	cmd := string(takeGuestBytes(ptr, length))
	switch cmd {
	case "acp.new_session":
		createNewThread()
		connectAcp()
		return 1
	case "acp.open_chat":
		return 1
	}
	return 0
}

func pluginOnTick() (res int32) {
	defer recoverPluginPanic("pluginOnTick")
	if toolHandle <= 0 {
		return 0
	}
	bp, bl := bytesPtrLen(tickBuf[:])
	n := hostToolPollRead(toolHandle, bp, bl)
	if n <= 0 {
		return 0
	}
	readBuf = append(readBuf, tickBuf[:n]...)
	dirty := false
	for {
		idx := bytes.IndexByte(readBuf, '\n')
		if idx < 0 {
			break
		}
		line := strings.TrimSpace(string(readBuf[:idx]))
		readBuf = readBuf[idx+1:]
		if line != "" && processAcpLine(line) {
			dirty = true
		}
	}
	if len(readBuf) == 0 {
		if cap(readBuf) > 256*1024 {
			readBuf = nil
		} else {
			readBuf = readBuf[:0]
		}
	}
	if dirty {
		return 1
	}
	return 0
}
