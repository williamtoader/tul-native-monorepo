package main

type acpMcpEnvVar struct {
	Name  string `json:"name"`
	Value string `json:"value"`
}

type acpMcpServer struct {
	Name    string         `json:"name"`
	Command string         `json:"command"`
	Args    []string       `json:"args"`
	Env     []acpMcpEnvVar `json:"env"`
}

type activeContext struct {
	WorkspaceRoot string         `json:"workspace_root"`
	ActiveFile    *string        `json:"active_file"`
	McpServers    []acpMcpServer `json:"mcp_servers"`
}
