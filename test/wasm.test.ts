/**
 * What the web app and extension rely on, through the built wasm (`npm run build:wasm`), with the browser's
 * storage held in memory. What the app itself decides is tested in Rust; here it is the browser's side of it.
 */
import { readFileSync } from "node:fs";
import { beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { Passcloud, generateFromRoot, initSync } from "../src/wasm/passcloud_wasm";
import type { Did, Screen } from "../ui/main";

const read = (path: string) => readFileSync(new URL(path, import.meta.url));

const vectors = JSON.parse(read("../crates/passcloud-core/tests/vectors.json").toString()) as {
	kdf: { master: string; recoverySecret: string | null; setup: object; fingerprint: string }[];
	generate: { root: string; config: object; year: number; out?: string; error?: string }[];
};

const MASTER = "correct horse battery staple";
const NOW = 1_766_500_000_000;

/** `localStorage`, which runs out of room for the keys that `full` picks. */
const storage = {
	entries: new Map<string, string>(),
	full: (_key: string) => false,
	getItem: (key: string) => storage.entries.get(key) ?? null,
	setItem(key: string, value: string) {
		if (storage.full(key)) throw new DOMException("full", "QuotaExceededError");
		storage.entries.set(key, value);
	},
	removeItem: (key: string) => void storage.entries.delete(key),
	key: (index: number) => [...storage.entries.keys()][index] ?? null,
};

/** A page, freshly loaded. */
function open() {
	const app = new Passcloud(false, false, undefined);
	app.tick(NOW, 2026);
	return app;
}
const screen = (app: Passcloud) => JSON.parse(app.screen()) as Screen;

function send(app: Passcloud, did: Did) {
	app.handle(JSON.stringify(did));
	if (screen(app).lock?.deriving) app.derive();
	app.tick(NOW, 2026);
}
const key = (app: Passcloud, ...names: string[]) => names.forEach((name) => send(app, { do: "key", key: name }));
function enter(app: Passcloud, text: string) {
	send(app, { do: "text", field: "master", text });
	key(app, "enter");
}

/** A new standard vault, with the reminder to save its profile put off. */
function create() {
	const app = open();
	key(app, "1", "enter");
	enter(app, MASTER);
	enter(app, MASTER);
	key(app, "esc");
	return app;
}

function unlock() {
	const app = open();
	enter(app, MASTER);
	return app;
}

/** Saves the account for a site, and returns its password. */
function save(app: Passcloud, site: string) {
	send(app, { do: "text", field: "prompt", text: site });
	key(app, "ctrl+s", "ctrl+o");
	return screen(app).vault!.item!.value!;
}
const titles = (app: Passcloud) => screen(app).vault!.rows.map((row) => row.title);

beforeAll(() => {
	vi.stubGlobal("localStorage", storage);
	initSync({ module: read("../src/wasm/passcloud_wasm_bg.wasm") });
});
beforeEach(() => {
	storage.entries.clear();
	storage.full = () => false;
});

describe("frozen vectors", () => {
	test("passwords", () => {
		for (const { root, config, year, out, error } of vectors.generate) {
			const make = () => generateFromRoot(Buffer.from(root, "hex"), JSON.stringify(config), year);
			if (out === undefined) expect(make).toThrow(error);
			else expect(make(), JSON.stringify(config)).toBe(out);
		}
	});

	test("master password and recovery secret to key, in both modes and every memory size", { timeout: 60_000 }, () => {
		for (const { master, recoverySecret, setup, fingerprint } of vectors.kdf) {
			storage.entries.clear();
			const app = open();
			app.useText("restore", JSON.stringify(setup));
			enter(app, master);
			enter(app, master);
			if (recoverySecret) enter(app, recoverySecret);
			expect(screen(app).vault?.fingerprint).toBe(fingerprint);
			app.free();
		}
	});
});

describe("a vault in the browser's storage", { timeout: 30_000 }, () => {
	test("is there again after a reload, with its accounts", () => {
		const password = save(create(), "github.com");

		const reloaded = unlock();
		expect(titles(reloaded)).toEqual(["github.com"]);
		key(reloaded, "esc", "ctrl+o");
		expect(screen(reloaded).vault!.item!.value).toBe(password);
		expect([...storage.entries.values()].join()).not.toContain(password);
	});

	test("keeps its settings", () => {
		const app = create();
		const loginSetting = "Logins ignore capitals";
		send(app, { do: "act", action: "settings" });
		const dialog = screen(app).vault!.dialog;
		if (dialog?.kind !== "settings") throw new Error("Settings did not open");
		const at = dialog.rows.findIndex((row) => row.label === loginSetting);
		expect(at).toBeGreaterThanOrEqual(0);
		send(app, { do: "point", at });
		key(app, "enter", "esc");

		const reloaded = unlock();
		send(reloaded, { do: "act", action: "settings" });
		expect(screen(reloaded).vault!.dialog).toMatchObject({
			kind: "settings",
			rows: expect.arrayContaining([
				expect.objectContaining({ label: loginSetting, on: false }),
				expect.objectContaining({ label: "Ignore www. in site names", on: true }),
			]),
		});
	});

	test("reminds about the profile until the file has been downloaded", () => {
		create();
		const app = unlock();
		expect(screen(app).vault!.dialog).toMatchObject({ title: "Save your recovery profile" });
		key(app, "enter");
		expect(app.takeFile()).toBe("exportProfile");
		expect(app.exportName()).toBe("passcloud-profile.json");
		expect(JSON.parse(new TextDecoder().decode(app.exportFile()))).toMatchObject({ format: "passcloud-profile" });
		app.exported();

		expect(screen(unlock()).vault!.dialog).toBeNull();
	});

	test("shows what another tab saved", () => {
		const first = create();
		const second = unlock();
		key(second, "esc");
		save(first, "github.com");
		expect(second.tick(NOW + 500, 2026)).toBe(true);
		expect(titles(second)).toEqual(["github.com"]);
	});

	test("says that nothing was saved when the storage is full, and does not show it as saved", () => {
		const app = create();
		storage.full = () => true;
		send(app, { do: "text", field: "prompt", text: "github.com" });
		key(app, "ctrl+s");
		const { status, rows } = screen(app).vault!;
		expect(status).toEqual({ bad: true, text: "Nothing was saved: this browser's storage is full or turned off." });
		expect(rows).toMatchObject([{ group: "Not saved" }]);

		storage.full = () => false;
		expect(titles(unlock())).toEqual([]);
	});

	test("can be made after an attempt that ran out of room", () => {
		storage.full = (name) => name.endsWith("vault.json");
		const app = open();
		key(app, "1", "enter");
		enter(app, MASTER);
		enter(app, MASTER);
		expect(screen(app).lock).toMatchObject({ bad: true, note: expect.stringContaining("Nothing was saved") });

		storage.full = () => false;
		enter(app, MASTER);
		enter(app, MASTER);
		expect(screen(app).vault).not.toBeNull();
	});

	test("asks for the recovery secret once in this browser, and forgets it with the vault", () => {
		const app = open();
		key(app, "1", "2");
		enter(app, MASTER);
		enter(app, MASTER);
		const secret = screen(app).lock!.reveal!;
		enter(app, secret);
		expect(screen(app).vault).not.toBeNull();

		expect(screen(unlock()).vault).not.toBeNull();

		const locked = open();
		key(locked, "ctrl+d");
		enter(locked, "delete");
		expect(screen(locked).lock!.title).toBe("Welcome");
		expect([...storage.entries.keys()]).toEqual(["passcloud.v4.writes"]);
	});
});

describe("what the page does for the app", { timeout: 30_000 }, () => {
	test("keeps an attached picture, shows it and gives it back", () => {
		const app = create();
		send(app, { do: "act", action: "new" });
		send(app, { do: "text", field: "filter", text: "secure note" });
		key(app, "enter");
		send(app, { do: "control", key: "attach/f/attachments", op: "press" });
		expect(app.takeFile()).toBe("attach");
		const picture = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10, 1, 2, 3]);
		app.useBytes("attach", "scan.png", picture);
		send(app, { do: "control", key: "save", op: "press" });
		const [file] = screen(app).vault!.item!.fields.find((f) => f.id === "attachments")!.files;
		expect(file).toMatchObject({ about: "scan.png · image/png · 11 B", image: true, missing: false });
		expect(app.preview(file!.id)).toBe(`data:image/png;base64,${Buffer.from(picture).toString("base64")}`);
		send(app, { do: "saveFile", field: "attachments", file: file!.id });
		expect(app.takeFile()).toBe("exportAs");
		expect(app.exportName()).toBe("scan.png");
		expect(app.exportFile()).toEqual(picture);
	});

	test("fills only the page it looked at, by role", () => {
		create();
		const app = new Passcloud(false, true, "https://github.com/login");
		app.tick(NOW, 2026);
		enter(app, MASTER);
		key(app, "esc", "ctrl+s");
		send(app, { do: "act", action: "fill" });
		const fill = JSON.parse(app.takeFill()!) as { origin: string; values: Record<string, string> };
		expect(fill.origin).toBe("https://github.com");
		expect(Object.keys(fill.values)).toEqual(["current-password"]);
	});
});
