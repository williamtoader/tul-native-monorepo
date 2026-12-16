//go:build wasip1

package main

import (
	"encoding/json"
	"unsafe"
)

//go:wasmimport tul_host host_log
func hostLog(lvlPtr, lvlLen, msgPtr, msgLen int32) int32

//go:wasmimport tul_host host_toast
func hostToast(kindPtr, kindLen, msgPtr, msgLen int32) int32

//go:wasmimport tul_host host_clipboard_write
func hostClipboardWrite(ptr, length int32) int32

//go:wasmimport tul_host host_kv_get
func hostKvGet(keyPtr, keyLen, outPtr, outCap int32) int32

//go:wasmimport tul_host host_kv_set
func hostKvSet(keyPtr, keyLen, valPtr, valLen int32) int32

//go:wasmimport tul_host host_get_active_context
func hostGetActiveContext(outPtr, outCap int32) int32

//go:wasmimport tul_host host_tool_spawn
func hostToolSpawn(reqPtr, reqLen int32) int32

//go:wasmimport tul_host host_tool_write
func hostToolWrite(handle, ptr, length int32) int32

//go:wasmimport tul_host host_tool_poll_read
func hostToolPollRead(handle, outPtr, outCap int32) int32

//go:wasmimport tul_host host_tool_kill
func hostToolKill(handle int32) int32

var pinned = map[uintptr][]byte{}

//go:wasmexport tul_alloc
func tul_alloc(size int32) int32 {
	if size <= 0 {
		size = 1
	}
	buf := make([]byte, size)
	ptr := uintptr(unsafe.Pointer(&buf[0]))
	pinned[ptr] = buf
	return int32(ptr)
}

//go:wasmexport tul_free
func tul_free(ptr, _ int32) {
	delete(pinned, uintptr(uint32(ptr)))
}

func takeGuestBytes(ptr, length int32) []byte {
	if ptr == 0 || length <= 0 {
		return nil
	}
	src := unsafe.Slice((*byte)(unsafe.Pointer(uintptr(uint32(ptr)))), length)
	out := make([]byte, length)
	copy(out, src)
	return out
}

func packHostBytes(b []byte) int64 {
	if len(b) == 0 {
		return 0
	}
	ptr := tul_alloc(int32(len(b)))
	dst := unsafe.Slice((*byte)(unsafe.Pointer(uintptr(uint32(ptr)))), len(b))
	copy(dst, b)
	return (int64(uint32(ptr)) << 32) | int64(uint32(len(b)))
}

func bytesPtrLen(b []byte) (int32, int32) {
	if len(b) == 0 {
		return 0, 0
	}
	return int32(uintptr(unsafe.Pointer(&b[0]))), int32(len(b))
}

func logMsg(level, msg string) {
	lp, ll := bytesPtrLen([]byte(level))
	mp, ml := bytesPtrLen([]byte(msg))
	if ll > 0 && ml > 0 {
		hostLog(lp, ll, mp, ml)
	}
}

func toastMsg(kind, msg string) {
	kp, kl := bytesPtrLen([]byte(kind))
	mp, ml := bytesPtrLen([]byte(msg))
	if kl > 0 && ml > 0 {
		hostToast(kp, kl, mp, ml)
	}
}

func clipboardWrite(text string) {
	tp, tl := bytesPtrLen([]byte(text))
	if tl > 0 {
		hostClipboardWrite(tp, tl)
	}
}

func kvGet(key string) ([]byte, bool) {
	kp, kl := bytesPtrLen([]byte(key))
	buf := make([]byte, 64*1024)
	op, oc := bytesPtrLen(buf)
	n := hostKvGet(kp, kl, op, oc)
	if n < 0 {
		return nil, false
	}
	return buf[:n], true
}

func kvSet(key string, val []byte) {
	kp, kl := bytesPtrLen([]byte(key))
	vp, vl := bytesPtrLen(val)
	hostKvSet(kp, kl, vp, vl)
}

func getActiveContext() activeContext {
	buf := make([]byte, 8192)
	op, oc := bytesPtrLen(buf)
	n := hostGetActiveContext(op, oc)
	if n <= 0 {
		return activeContext{WorkspaceRoot: "."}
	}
	var ctx activeContext
	if err := json.Unmarshal(buf[:n], &ctx); err != nil || ctx.WorkspaceRoot == "" {
		return activeContext{WorkspaceRoot: "."}
	}
	return ctx
}
