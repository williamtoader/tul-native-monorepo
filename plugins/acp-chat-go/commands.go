package main

import (
	"fmt"
	"strings"
)

type slashCommand struct {
	Name        string
	Description string
	Source      string // "local" or "acp"
}

var localSlashCommands = []slashCommand{
	{Name: "help", Description: "Show available local & ACP slash commands", Source: "local"},
	{Name: "new", Description: "Create a new conversation thread", Source: "local"},
	{Name: "clear", Description: "Clear messages in the current thread", Source: "local"},
	{Name: "connect", Description: "Connect or reconnect to agy acp --stdio", Source: "local"},
	{Name: "settings", Description: "Toggle ACP model, effort & config settings", Source: "local"},
	{Name: "threads", Description: "Toggle conversation threads list", Source: "local"},
	{Name: "model", Description: "Switch model (e.g. /model gemini-4-neon-high)", Source: "local"},
	{Name: "effort", Description: "Switch effort (low | medium | high | xhigh)", Source: "local"},
	{Name: "mode", Description: "Switch ACP mode (e.g. /mode plan)", Source: "local"},
	{Name: "mcp", Description: "List discovered Antigravity CLI MCP servers", Source: "local"},
	{Name: "context", Description: "Toggle @ Active File context attachment", Source: "local"},
}

func allSlashCommands() []slashCommand {
	seen := map[string]bool{}
	var out []slashCommand
	for _, c := range localSlashCommands {
		seen[c.Name] = true
		out = append(out, c)
	}
	for _, c := range acpCommands {
		if !seen[c.Name] {
			seen[c.Name] = true
			out = append(out, c)
		}
	}
	return out
}

func matchingSlashCommands(rawInput string) []slashCommand {
	q := strings.ToLower(strings.TrimSpace(strings.TrimPrefix(rawInput, "/")))
	var out []slashCommand
	for _, c := range allSlashCommands() {
		if q == "" || strings.Contains(strings.ToLower(c.Name), q) || strings.Contains(strings.ToLower(c.Description), q) {
			out = append(out, c)
		}
	}
	return out
}

func appendLocalInfo(title, markdownBody string) {
	th := currentThread()
	th.Messages = append(th.Messages, chatMessage{
		ID:   nextMsgID(),
		Role: "assistant",
		Body: fmt.Sprintf("**%s**\n\n%s", title, markdownBody),
	})
	saveThreadsToKV()
}

// handleSlashCommand executes local IDE commands and returns true if handled locally.
// Server-advertised ACP commands (e.g. /compact, /plan, /goal) return false so they are
// forwarded as prompts to `agy acp`.
func handleSlashCommand(raw string) bool {
	trimmed := strings.TrimSpace(raw)
	if !strings.HasPrefix(trimmed, "/") {
		return false
	}
	fields := strings.Fields(trimmed)
	if len(fields) == 0 {
		return false
	}
	cmd := strings.ToLower(strings.TrimPrefix(fields[0], "/"))
	arg := ""
	if len(fields) > 1 {
		arg = strings.Join(fields[1:], " ")
	}

	switch cmd {
	case "help":
		var sb strings.Builder
		sb.WriteString("**Local Commands:**\n")
		for _, c := range localSlashCommands {
			sb.WriteString(fmt.Sprintf("- `/%s` — %s\n", c.Name, c.Description))
		}
		if len(acpCommands) > 0 {
			sb.WriteString("\n**ACP Server Commands:**\n")
			for _, c := range acpCommands {
				sb.WriteString(fmt.Sprintf("- `/%s` — %s\n", c.Name, c.Description))
			}
		}
		appendLocalInfo("Slash Commands", sb.String())
		return true

	case "new":
		createNewThread()
		return true

	case "clear":
		th := currentThread()
		th.Messages = nil
		th.Plan = nil
		th.PendingPerm = nil
		pendingIdx = -1
		saveThreadsToKV()
		return true

	case "connect", "reconnect":
		connectAcp()
		return true

	case "settings", "config":
		showSettings = !showSettings
		showHistory = false
		return true

	case "threads":
		showHistory = !showHistory
		showSettings = false
		return true

	case "context":
		includeActiveFile = !includeActiveFile
		return true

	case "mcp":
		ctx := getActiveContext()
		if len(ctx.McpServers) == 0 {
			appendLocalInfo("MCP Servers", "No MCP servers discovered in `~/.gemini/config/mcp_config.json`.")
		} else {
			var sb strings.Builder
			for _, s := range ctx.McpServers {
				sb.WriteString(fmt.Sprintf("- **`%s`**: `%s %s`\n", s.Name, s.Command, strings.Join(s.Args, " ")))
			}
			appendLocalInfo("Discovered Antigravity MCP Servers", sb.String())
		}
		return true

	case "mode":
		if arg == "" {
			showSettings = true
		} else {
			setAcpMode(arg)
			appendLocalInfo("ACP Mode Updated", fmt.Sprintf("Switched mode to `%s`.", arg))
		}
		return true

	case "model":
		if arg == "" {
			showSettings = true
		} else {
			setAcpModel(arg)
			appendLocalInfo("ACP Model Updated", fmt.Sprintf("Switched model to `%s`.", currentModelID))
		}
		return true

	case "effort":
		if arg == "" {
			showSettings = true
		} else if setAcpEffort(arg) {
			appendLocalInfo("ACP Effort Updated", fmt.Sprintf("Set effort to `%s` (model: `%s`).", arg, currentModelID))
		} else {
			appendLocalInfo("ACP Effort", fmt.Sprintf("No matching `%s` variant found for `%s`. Connect or open **Config** to pick a model.", arg, currentModelID))
		}
		return true
	}

	return false
}

func runSlashByName(name string) {
	showCommands = false
	draftInput = ""
	if name == "model" || name == "effort" || name == "mode" {
		showSettings = true
		showHistory = false
		return
	}
	if !handleSlashCommand("/" + name) {
		sendPrompt("/" + name)
	}
}
