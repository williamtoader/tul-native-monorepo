//go:build !wasip1

package main

import (
	"bufio"
	"encoding/json"
	"net"
	"os"
	"sync"
	"time"
)

var (
	nativeBufMu   sync.Mutex
	nativeBufSeq  int32 = 1
	nativeBufs          = map[int32][]byte{}
	proxyMu       sync.Mutex
	proxyConn     net.Conn
	proxyReader   *bufio.Reader
)

func tul_alloc(size int32) int32 {
	if size <= 0 {
		size = 1
	}
	nativeBufMu.Lock()
	defer nativeBufMu.Unlock()
	id := nativeBufSeq
	nativeBufSeq++
	nativeBufs[id] = make([]byte, size)
	return id
}

func tul_free(ptr, _ int32) {
	nativeBufMu.Lock()
	defer nativeBufMu.Unlock()
	delete(nativeBufs, ptr)
}

func takeGuestBytes(ptr, length int32) []byte {
	if ptr == 0 || length <= 0 {
		return nil
	}
	nativeBufMu.Lock()
	defer nativeBufMu.Unlock()
	b := nativeBufs[ptr]
	if len(b) < int(length) {
		return nil
	}
	out := make([]byte, length)
	copy(out, b[:length])
	return out
}

func packHostBytes(b []byte) int64 {
	if len(b) == 0 {
		return 0
	}
	id := tul_alloc(int32(len(b)))
	nativeBufMu.Lock()
	copy(nativeBufs[id], b)
	nativeBufMu.Unlock()
	return (int64(uint32(id)) << 32) | int64(uint32(len(b)))
}

func bytesPtrLen(b []byte) (int32, int32) {
	if len(b) == 0 {
		return 0, 0
	}
	nativeBufMu.Lock()
	id := nativeBufSeq
	nativeBufSeq++
	nativeBufs[id] = b
	nativeBufMu.Unlock()
	return id, int32(len(b))
}

func callProxy(req map[string]any) map[string]any {
	addr := os.Getenv("TUL_PLUGIN_DEBUG_ADDR")
	if addr == "" {
		return map[string]any{"ok": false, "code": float64(-1)}
	}
	proxyMu.Lock()
	defer proxyMu.Unlock()
	if proxyConn == nil {
		c, err := net.DialTimeout("tcp", addr, 2*time.Second)
		if err != nil {
			return map[string]any{"ok": false, "code": float64(-8)}
		}
		proxyConn = c
		proxyReader = bufio.NewReader(c)
	}
	raw, err := json.Marshal(req)
	if err != nil {
		return map[string]any{"ok": false, "code": float64(-6)}
	}
	raw = append(raw, '\n')
	if _, err := proxyConn.Write(raw); err != nil {
		_ = proxyConn.Close()
		proxyConn = nil
		proxyReader = nil
		return map[string]any{"ok": false, "code": float64(-8)}
	}
	line, err := proxyReader.ReadBytes('\n')
	if err != nil {
		_ = proxyConn.Close()
		proxyConn = nil
		proxyReader = nil
		return map[string]any{"ok": false, "code": float64(-8)}
	}
	var resp map[string]any
	if err := json.Unmarshal(line, &resp); err != nil {
		return map[string]any{"ok": false, "code": float64(-6)}
	}
	return resp
}

func respCode(resp map[string]any) int32 {
	if c, ok := resp["code"].(float64); ok {
		return int32(c)
	}
	return -1
}

func logMsg(level, msg string) {
	_ = callProxy(map[string]any{
		"op":      "host_log",
		"level":   level,
		"message": msg,
	})
}

func toastMsg(kind, msg string) {
	_ = callProxy(map[string]any{
		"op":      "host_toast",
		"kind":    kind,
		"message": msg,
	})
}

func clipboardWrite(text string) {
	_ = callProxy(map[string]any{
		"op":   "host_clipboard_write",
		"text": text,
	})
}

func kvGet(key string) ([]byte, bool) {
	resp := callProxy(map[string]any{
		"op":  "host_kv_get",
		"key": key,
	})
	if ok, _ := resp["ok"].(bool); !ok {
		return nil, false
	}
	val, _ := resp["value"].(string)
	return []byte(val), true
}

func kvSet(key string, val []byte) {
	_ = callProxy(map[string]any{
		"op":    "host_kv_set",
		"key":   key,
		"value": string(val),
	})
}

func getActiveContext() activeContext {
	resp := callProxy(map[string]any{
		"op": "host_get_active_context",
	})
	if ok, _ := resp["ok"].(bool); !ok {
		return activeContext{WorkspaceRoot: "."}
	}
	raw, err := json.Marshal(resp["value"])
	if err != nil {
		return activeContext{WorkspaceRoot: "."}
	}
	var ctx activeContext
	if err := json.Unmarshal(raw, &ctx); err != nil || ctx.WorkspaceRoot == "" {
		return activeContext{WorkspaceRoot: "."}
	}
	return ctx
}

func hostToolSpawn(reqPtr, reqLen int32) int32 {
	raw := takeGuestBytes(reqPtr, reqLen)
	tul_free(reqPtr, reqLen)
	var req map[string]any
	if err := json.Unmarshal(raw, &req); err != nil {
		return -6
	}
	resp := callProxy(map[string]any{
		"op":      "host_tool_spawn",
		"request": req,
	})
	if h, ok := resp["handle"].(float64); ok {
		return int32(h)
	}
	return respCode(resp)
}

func hostToolWrite(handle, ptr, length int32) int32 {
	data := takeGuestBytes(ptr, length)
	tul_free(ptr, length)
	resp := callProxy(map[string]any{
		"op":     "host_tool_write",
		"handle": handle,
		"data":   string(data),
	})
	return respCode(resp)
}

func hostToolPollRead(handle, outPtr, outCap int32) int32 {
	resp := callProxy(map[string]any{
		"op":     "host_tool_poll_read",
		"handle": handle,
	})
	data, _ := resp["data"].(string)
	if len(data) == 0 {
		tul_free(outPtr, outCap)
		return respCode(resp)
	}
	n := len(data)
	if n > int(outCap) {
		n = int(outCap)
	}
	nativeBufMu.Lock()
	if buf, ok := nativeBufs[outPtr]; ok && len(buf) >= n {
		copy(buf[:n], data[:n])
	}
	nativeBufMu.Unlock()
	tul_free(outPtr, outCap)
	return int32(n)
}

func hostToolKill(handle int32) int32 {
	resp := callProxy(map[string]any{
		"op":     "host_tool_kill",
		"handle": handle,
	})
	return respCode(resp)
}

func pushUiTree() {
	_ = callProxy(map[string]any{
		"op":   "host_push_ui_tree",
		"tree": renderChatPanel(),
	})
}

func pollUiEvent() ([]byte, bool) {
	resp := callProxy(map[string]any{
		"op": "host_poll_ui_event",
	})
	ev, ok := resp["event"]
	if !ok || ev == nil {
		return nil, false
	}
	raw, err := json.Marshal(ev)
	if err != nil {
		return nil, false
	}
	return raw, true
}

func main() {
	pluginInit()
	pushUiTree()
	for {
		for {
			raw, ok := pollUiEvent()
			if !ok {
				break
			}
			ep, el := bytesPtrLen(raw)
			pluginOnEvent(ep, el)
			tul_free(ep, el)
			pushUiTree()
		}
		if pluginOnTick() != 0 {
			pushUiTree()
		}
		time.Sleep(30 * time.Millisecond)
	}
}
