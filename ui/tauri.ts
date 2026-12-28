/** The desktop and iPhone apps: the Rust app is in the program around this page (crates/passcloud-desktop). */
import { type Screen, start } from "./main";

declare global {
	interface Window {
		__TAURI__: {
			core: { invoke<T>(command: string, args?: object): Promise<T> };
			event: { listen(event: string, handler: () => void): Promise<unknown> };
			window: { getCurrentWindow(): { label: string } };
		};
	}
}
const { core, event, window: windows } = window.__TAURI__;

void start({
	// The window never leaves the app, so the app asks the system to open a link.
	opensLinks: true,
	palette: windows.getCurrentWindow().label === "palette",
	preview: (id) => core.invoke<string | null>("preview", { id }),
	handle: (did) => core.invoke<Screen>("handle", { did }),
	derive: () => core.invoke<Screen>("derive"),
	onChanged: (changed) => event.listen("changed", changed),
});
