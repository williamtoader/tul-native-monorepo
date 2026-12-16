package main

import (
	"fmt"
	"strings"
)

func renderMarkdownNodes(msgPrefix, raw string) []uiNode {
	if strings.TrimSpace(raw) == "" {
		return nil
	}
	lines := strings.Split(raw, "\n")
	var nodes []uiNode
	var mdBuf []string
	var codeBuf []string
	inCode := false
	codeLang := ""
	mdIdx := 0
	codeIdx := 0

	flushMarkdown := func() {
		if len(mdBuf) == 0 {
			return
		}
		joined := strings.TrimSpace(strings.Join(mdBuf, "\n"))
		mdBuf = nil
		if joined != "" {
			mdIdx++
			nodes = append(nodes, uiNode{
				Type:    "markdown",
				ID:      fmt.Sprintf("%s-md-%d", msgPrefix, mdIdx),
				Content: joined,
			})
		}
	}

	flushCode := func() {
		code := strings.Join(codeBuf, "\n")
		codeBuf = nil
		codeIdx++
		var lang *string
		if codeLang != "" {
			l := codeLang
			lang = &l
		}
		id := fmt.Sprintf("%s-code-%d", msgPrefix, codeIdx)
		nodes = append(nodes, uiNode{
			Type:     "code_block",
			ID:       id,
			Code:     code,
			Language: lang,
			Copyable: true,
		})
	}

	for _, line := range lines {
		trimmed := strings.TrimSpace(line)
		if strings.HasPrefix(trimmed, "```") {
			if !inCode {
				flushMarkdown()
				inCode = true
				codeLang = strings.TrimSpace(strings.TrimPrefix(trimmed, "```"))
			} else {
				inCode = false
				flushCode()
				codeLang = ""
			}
			continue
		}
		if inCode {
			codeBuf = append(codeBuf, line)
		} else {
			mdBuf = append(mdBuf, line)
		}
	}

	if inCode {
		flushCode()
	} else {
		flushMarkdown()
	}
	return nodes
}
