package main

import "testing"

func resetAcpTestGlobals() {
	toolHandle = -1
	sessionID = ""
	threads = []*chatThread{{ID: "t1", Title: "New Thread", Mode: "default"}}
	activeThreadID = "t1"
	availableModels = nil
	currentModelID = ""
	selectedEffort = "high"
	availableModes = nil
	configOptions = nil
	savedConfigValues = map[string]string{}
	hasSavedModelSettings = false
}

func TestSetAcpEffortRejectsUnsupportedThinkingLevel(t *testing.T) {
	resetAcpTestGlobals()
	currentModelID = "orchestrator-neon"
	configOptions = []acpConfigOption{
		{
			ID:           "thought_level",
			Name:         "Thinking level",
			Category:     "thought_level",
			CurrentValue: "high",
			Options: []acpConfigOptionValue{
				{Value: "low", Name: "Low"},
				{Value: "high", Name: "High"},
			},
		},
	}

	if setAcpEffort("medium") {
		t.Fatalf("expected setAcpEffort(\"medium\") to return false when only low/high offered")
	}
	if got := currentEffort(); got != "high" {
		t.Fatalf("expected currentEffort to remain \"high\", got %q", got)
	}
	if _, exists := savedConfigValues["thought_level"]; exists {
		t.Fatalf("expected unsupported effort not to overwrite savedConfigValues")
	}

	if !setAcpEffort("low") {
		t.Fatalf("expected setAcpEffort(\"low\") to succeed")
	}
	if got := currentEffort(); got != "low" {
		t.Fatalf("expected currentEffort to become \"low\", got %q", got)
	}
}

func TestParseSessionNewResultIgnoresStaleUnsupportedSavedThinkingLevel(t *testing.T) {
	resetAcpTestGlobals()
	hasSavedModelSettings = true
	selectedEffort = "medium"
	savedConfigValues = map[string]string{"thought_level": "medium"}

	parseSessionNewResult(map[string]any{
		"models": map[string]any{
			"currentModelId": "orchestrator-neon",
			"availableModels": []any{
				map[string]any{"modelId": "orchestrator-neon", "name": "Orchestrator (Neon)"},
			},
		},
		"configOptions": []any{
			map[string]any{
				"id":           "thought_level",
				"name":         "Thinking level",
				"category":     "thought_level",
				"currentValue": "high",
				"options": []any{
					map[string]any{"value": "low", "name": "Low"},
					map[string]any{"value": "high", "name": "High"},
				},
			},
		},
	})

	if configOptions[0].CurrentValue != "high" {
		t.Fatalf("expected configOptions[0].CurrentValue to stay \"high\", got %q", configOptions[0].CurrentValue)
	}
	if selectedEffort != "high" {
		t.Fatalf("expected selectedEffort to sync to server value \"high\", got %q", selectedEffort)
	}
}
