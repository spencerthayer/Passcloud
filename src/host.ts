/**
 * The web app and the browser extension: the Rust app runs in the page itself, built as wasm
 * (crates/passcloud-wasm). This does what only a browser can: the clipboard, files and time.
 */
import type { Host, Screen } from "../ui/main";
import "./host.css";
import init, { Passcloud } from "./wasm/passcloud_wasm";

/** Held around every call into the app, so that two tabs never write the vault at once. */
const LOCK = "passcloud.v4";
/** The core takes no larger file, and a larger one need not be read to know it. */
const MAX_FILE = 64 * 1024 * 1024;
/** What the app asks to be given a file for. Anything else it asks about is a file to download. */
const OPENS = ["restore", "import", "importKeyfile", "importSchema", "attach"];

/** What the browser extension's popup adds: the page in front. */
export interface Front {
	address: string;
	/** What to put into the page, as the JSON of `Fill` in `ext/fill.ts`. */
	fill(values: string): Promise<void>;
}

export async function browserHost(front?: Front): Promise<Host> {
	await init();
	const app = new Passcloud(matchMedia("(pointer: coarse)").matches, !!front, front?.address);
	let changed = () => {};

	const tick = () => app.tick(Date.now(), new Date().getFullYear());
	/** Runs `work` while no other tab is in the app. Ticks first, so that a tab that slept locks before anything else. */
	const inside = <T>(work: () => T): Promise<T> =>
		navigator.locks.request(LOCK, () => {
			tick();
			return work();
		});
	const complain = async (problem: string) => {
		await inside(() => app.complain(problem));
		changed();
	};

	// ── Clipboard ──

	/**
	 * Some browsers require the clipboard write to start synchronously in a gesture (Safari).
	 * Browsers with clipboard permissions can wait until the app actually asks to copy.
	 */
	let offer: ((secret: string) => Promise<void>) | undefined;
	let abandon = () => {};
	const offerClipboard = (e: Event) => {
		if (e instanceof KeyboardEvent && e.target instanceof HTMLInputElement && e.key !== "Enter") return;
		try {
			const secret = Promise.withResolvers<Blob>();
			const written = navigator.clipboard.write([new ClipboardItem({ "text/plain": secret.promise })]);
			// One that is given nothing is refused, and the clipboard stays as it was.
			written.catch(() => {});
			abandon();
			abandon = () => secret.reject(new Error("nothing was copied"));
			offer = (text) => {
				secret.resolve(new Blob([text], { type: "text/plain" }));
				return written;
			};
		} catch {
			// No ClipboardItem here: `writeText` does.
			offer = undefined;
		}
	};
	if (typeof navigator.clipboard?.write === "function" && typeof ClipboardItem !== "undefined") {
		try {
			await navigator.permissions.query({ name: "clipboard-write" as PermissionName });
		} catch {
			for (const type of ["keydown", "click"]) document.addEventListener(type, offerClipboard, { capture: true });
		}
	}

	let clearing: number | undefined;
	let due = false;
	const clear = () => {
		// A browser refuses while the page is not in front; then it is done when it is again.
		navigator.clipboard.writeText("").then(() => (due = false), () => {});
	};
	async function copy(secret: string, seconds: number): Promise<void> {
		const given = offer;
		offer = undefined;
		try {
			await (given ? given(secret).catch(() => navigator.clipboard.writeText(secret)) : navigator.clipboard.writeText(secret));
		} catch {
			return complain("Could not copy. Show the password instead.");
		}
		due = false;
		clearTimeout(clearing);
		if (seconds === 0) return;
		clearing = window.setTimeout(() => {
			due = true;
			clear();
		}, seconds * 1000);
	}
	window.addEventListener("focus", () => {
		if (due) clear();
	});

	// ── Files ──

	function pick(action: string): void {
		const input = document.createElement("input");
		input.type = "file";
		// Other programs' exports and key files can be called anything.
		if (action === "restore" || action === "importSchema") input.accept = ".passcloud,.json,application/json";
		if (action === "attach" && app.choosingImage()) input.accept = "image/*";
		input.addEventListener("change", async () => {
			const file = input.files?.[0];
			if (!file) return;
			if (file.size > MAX_FILE) return complain("The file is larger than 64 MiB.");
			if (action === "import" || action === "importKeyfile" || action === "attach") {
				const bytes = new Uint8Array(await file.arrayBuffer());
				await inside(() => app.useBytes(action, file.name, bytes));
				bytes.fill(0);
			} else {
				const text = await file.text();
				await inside(() => app.useText(action, text));
			}
			changed();
		});
		input.click();
	}

	function download(name: string, bytes: Uint8Array<ArrayBuffer>): void {
		const link = document.createElement("a");
		link.href = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
		link.download = name;
		link.click();
		URL.revokeObjectURL(link.href);
	}

	// ── The app ──

	/** After a call: does what the app asked of the page, and returns what to paint. Only inside the lock. */
	function answer(): Screen {
		const secret = app.takeCopy();
		if (secret !== undefined) void copy(secret, app.copySeconds());
		const values = app.takeFill();
		if (values !== undefined) void front?.fill(values).catch((e: Error) => complain(e.message));
		const address = app.takeOpen();
		if (address !== undefined) window.open(address, "_blank", "noopener,noreferrer");
		const action = app.takeFile();
		if (action !== undefined && OPENS.includes(action)) pick(action);
		else if (action !== undefined) {
			const bytes = app.exportFile() as Uint8Array<ArrayBuffer> | undefined;
			if (bytes !== undefined) {
				download(app.exportName(), bytes);
				bytes.fill(0);
				app.exported();
			}
		}
		return JSON.parse(app.screen()) as Screen;
	}

	return {
		handle: (did) =>
			inside(() => {
				app.handle(JSON.stringify(did));
				return answer();
			}),
		async derive() {
			// It takes a while and holds the page, so "Deriving key…" has to be on screen first.
			const painted = Promise.withResolvers<void>();
			if (document.hidden) setTimeout(painted.resolve);
			else requestAnimationFrame(() => setTimeout(painted.resolve));
			await painted.promise;
			return inside(() => {
				app.derive();
				tick();
				return answer();
			});
		},
		preview: (id) => inside(() => app.preview(id) ?? null),
		onChanged(listener) {
			changed = listener;
			// Skipped while another tab is in the app; the next one is half a second away.
			setInterval(() => void navigator.locks.request(LOCK, { ifAvailable: true }, (lock) => lock && tick() && changed()), 500);
			document.addEventListener("visibilitychange", () => void inside(() => {}).then(changed));
			// Another tab wrote, or the whole storage was cleared.
			window.addEventListener("storage", () => void inside(() => {}).then(changed));
		},
	};
}
