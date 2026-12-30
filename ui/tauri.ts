/** The desktop and iPhone apps: the Rust app is in the program around this page (crates/passcloud-desktop). */
import { type Screen, start } from "./main";
import { pairing } from "./pairing";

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
const foreground = new WeakMap<Screen, number>();
let acknowledged = 0;
let touch = false;
const openPair = pairing((command, args) => core.invoke(command, args));

async function frame(command: string, args?: object) {
	const [screen, epoch] = await core.invoke<[Screen, number | null]>(command, args);
	touch = screen.touch;
	if (epoch !== null) foreground.set(screen, epoch);
	return screen;
}

void start({
	// The window never leaves the app, so the app asks the system to open a link.
	opensLinks: true,
	palette: windows.getCurrentWindow().label === "palette",
	preview: (id) => core.invoke<string | null>("preview", { id }),
	handle: (did) => frame("handle", { did }),
	derive: () => frame("derive"),
	onChanged: (changed) => {
		void event.listen("pair", () => openPair(touch));
		return event.listen("changed", changed);
	},
	painted(screen) {
		const epoch = foreground.get(screen);
		if (epoch === undefined || epoch <= acknowledged) return;
		acknowledged = epoch;
		// Let WebKit commit the new frame before UIKit removes the privacy cover.
		requestAnimationFrame(() => requestAnimationFrame(() => void core.invoke("frame_painted", { epoch })));
	},
});
