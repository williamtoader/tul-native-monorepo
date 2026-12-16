//go:build wasip1

package main

//go:wasmexport plugin_init
func plugin_init() int32 {
	return pluginInit()
}

//go:wasmexport plugin_render
func plugin_render(ptr, length int32) int64 {
	return pluginRender(ptr, length)
}

//go:wasmexport plugin_on_event
func plugin_on_event(ptr, length int32) int32 {
	return pluginOnEvent(ptr, length)
}

//go:wasmexport plugin_on_command
func plugin_on_command(ptr, length int32) int32 {
	return pluginOnCommand(ptr, length)
}

//go:wasmexport plugin_on_tick
func plugin_on_tick() int32 {
	return pluginOnTick()
}

func main() {}
