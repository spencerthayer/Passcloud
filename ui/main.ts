/**
 * Paints the screen that the Rust app describes, and tells it what the user did. All decisions are made there,
 * in crates/passcloud-app, so this app and the terminal app always behave the same.
 *
 * Every app with a window or a page is this one. Each gives `start` its way to reach the Rust app.
 */
import shell from "./shell.html?raw";
import "./style.css";

// ── What Rust sends and gets: crates/passcloud-app/src/screen.rs ────────────────────────

type Focus = "prompt" | "list" | "recipe";
type TextField = "master" | "prompt" | "login" | "filter" | { form: number };
type Lines = [label: string, value: string][];
interface PickRow { label: string; side: string }

interface Lock {
	title: string;
	hint: string;
	enter: string;
	back: boolean;
	note: string | null;
	bad: boolean;
	deriving: boolean;
	field: boolean;
	hidden: boolean;
	options: { label: string; detail: string; selected: boolean }[];
	reveal: string | null;
	keys: { key: string; label: string }[];
}
interface Row { id: string; group: string; title: string; side: string; kind: string; selected: boolean }
interface Setting { id: string; label: string; value: string; on: boolean | null; live: boolean }
interface Item {
	title: string; favorite: boolean; origin: string; value: string | null; problem: string | null;
	changes: { old: Lines; new: Lines; note: string } | null; settings: Setting[]; login: string | null;
}
interface Hint { key: string; label: string; action: string }
type Dialog =
	| { kind: "commands"; filter: string; rows: PickRow[]; pick: number }
	| { kind: "history"; rows: PickRow[]; pick: number; shown: boolean }
	| { kind: "form"; title: string; note: string; fields: { label: string; hint: string; text: string; hidden: boolean }[]; at: number; problem: string | null }
	| { kind: "settings"; note: string; rows: { label: string; on: boolean }[]; pick: number }
	| { kind: "confirm"; title: string; question: string; verb: string; cancel: string };
interface Vault {
	fingerprint: string; made: number; kept: number; prompt: string; focus: Focus; rows: Row[]; empty: string;
	item: Item | null; hints: Hint[]; status: { text: string; bad: boolean } | null; dialog: Dialog | null;
}
export interface Screen { version: string; place: string; touch: boolean; lock: Lock | null; vault: Vault | null }

export type Did =
	| { do: "look" }
	| { do: "key"; key: string }
	| { do: "text"; field: TextField; text: string }
	| { do: "act"; action: string }
	| { do: "row"; id: string }
	| { do: "setting"; setting: string; forward: boolean | null }
	| { do: "focus"; focus: Focus }
	| { do: "point"; at: number };

export interface Host {
	handle(did: Did): Promise<Screen>;
	/** The slow part of unlocking, asked for once the screen says it is being done. */
	derive(): Promise<Screen>;
	/** Calls `changed` whenever the screen may differ although nothing was done in it. */
	onChanged(changed: () => void): unknown;
}

// ── Talking to Rust ─────────────────────────────────────────────────────────────────────

let host: Host;
let queue = Promise.resolve();
let waiting = 0;

/** One at a time, in order. Only the last answer is painted, so fast typing is never undone by an older one. */
function send(did: Did) {
	waiting++;
	queue = queue.then(async () => {
		try {
			let screen = await host.handle(did);
			if (screen.lock?.deriving) {
				paint(screen);
				screen = await host.derive();
			}
			if (waiting === 1) paint(screen);
		} catch (e) {
			console.error(e);
		} finally {
			waiting--;
		}
	});
}

const key = (name: string) => send({ do: "key", key: name });

// ── Building elements ───────────────────────────────────────────────────────────────────

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
type Child = Node | string | false | null | undefined;

/** Text only ever goes in as text, never as HTML. */
function h<K extends keyof HTMLElementTagNameMap>(tag: K, attributes: Record<string, string | boolean | null>, ...children: Child[]) {
	const el = document.createElement(tag);
	for (const [name, value] of Object.entries(attributes)) {
		if (value !== null && value !== false) el.setAttribute(name, value === true ? "" : value);
	}
	el.append(...children.filter((child) => child !== false && child != null));
	return el;
}

const painted = new Map<string, string>();
/** Rebuilds a part of the screen, but only when what it shows has changed. */
function part(id: string, shows: unknown, build: () => Child[]) {
	const now = JSON.stringify(shows ?? null);
	if (painted.get(id) === now) return;
	painted.set(id, now);
	const made = h("div", {}, ...build());
	replace($(id), made);
	for (const slot of $(id).querySelectorAll<HTMLElement>("[data-field]:empty")) slot.append(inputs.get(slot.dataset.field!)!);
}

/**
 * Puts in new children, except that the field being typed in stays, with the elements around it.
 * Taking it out, even for a moment, closes a phone's keyboard and interrupts an input method.
 */
function replace(old: Element, made: Element) {
	const typing = document.activeElement;
	const name = old.contains(typing) && typing?.closest<HTMLElement>("[data-field]")?.dataset.field;
	const holds = (field: Element | null) => (el: Element) => !!field && el.contains(field);
	const slot = name && inputs.get(name) === typing ? made.querySelector(`[data-field="${name}"]`) : null;
	const kept = slot && [...old.children].find(holds(typing));
	const fresh = [...made.children].find(holds(slot));
	if (!kept || !fresh) return old.replaceChildren(...made.childNodes);
	for (const node of [...old.childNodes]) if (node !== kept) node.remove();
	const all = [...made.childNodes];
	const at = all.indexOf(fresh);
	kept.before(...all.slice(0, at));
	kept.after(...all.slice(at + 1));
	for (const { name } of [...kept.attributes]) if (!fresh.hasAttribute(name)) kept.removeAttribute(name);
	for (const { name, value } of fresh.attributes) kept.setAttribute(name, value);
	if (fresh !== slot) replace(kept, fresh);
}

const DIALOG_NAMES = { commands: "Commands", history: "Earlier passwords", settings: "Settings" };
const symbols = (key: string) => (/[⌘⇧⌥]/.test(key) ? "mac" : "");
const HATCH = "╱".repeat(400);
const rail = (title: string) => h("h2", { class: "rail" }, h("span", {}, title), h("i", { class: "hatch", "aria-hidden": "true" }, HATCH));

const keysLine = (...keys: [name: string, shown: string, label: string][]) =>
	h("p", { class: "keys" }, ...keys.map(([name, shown, label]) => {
		const button = h("button", { "data-key": name, tabindex: "-1" }, h("kbd", {}, shown), ` ${label}`);
		button.addEventListener("click", () => (name === "unlock" ? unlock() : key(name)));
		return button;
	}));

// ── Text fields ─────────────────────────────────────────────────────────────────────────

/** Kept between paints, so that the cursor, the selection and undo survive. */
const inputs = new Map<string, HTMLInputElement>();

/** A place for a field. `part` puts the field in it. */
function text(name: string, field: TextField, label: string, hint: string, value: string, hidden: boolean, picked?: () => void) {
	let input = inputs.get(name);
	if (!input) {
		const made = h("input", { type: hidden ? "password" : "text", autocomplete: "off", autocapitalize: "none", autocorrect: "off", spellcheck: "false", enterkeyhint: "go" });
		const typed = () => { if (field !== "master") send({ do: "text", field, text: made.value }); };
		made.addEventListener("input", (e) => { if (!(e as InputEvent).isComposing) typed(); });
		made.addEventListener("compositionend", typed);
		if (picked) made.addEventListener("focus", () => { if (!painting) picked(); });
		inputs.set(name, (input = made));
	}
	input.placeholder = hint;
	input.ariaLabel = label;
	// Secrets are not sent back, so what is in the field stays.
	if (!hidden && input.value !== value) input.value = value;
	return h("span", { class: "in", "data-field": name });
}

function unlock() {
	const master = inputs.get("master");
	if (!master) return;
	send({ do: "text", field: "master", text: master.value });
	master.value = "";
	key("enter");
}

// ── Painting ────────────────────────────────────────────────────────────────────────────

let painting = false;
let dialogName = "";

function paint({ version, place, touch, lock, vault }: Screen) {
	painting = true;
	const before = document.activeElement;
	const cursor = before instanceof HTMLInputElement ? ([before.selectionStart, before.selectionEnd] as const) : null;

	document.body.toggleAttribute("data-touch", touch);
	document.body.toggleAttribute("data-locked", !!lock);
	document.body.dataset.view = vault?.focus === "recipe" ? "item" : "list";
	part("version", version, () => [version]);
	part("meta", vault && [place, vault.fingerprint, vault.made, vault.kept], () => vault ? [
		h("span", {}, place),
		h("span", {}, h("i", { "aria-hidden": "true" }, "◆ "), h("b", {}, vault.fingerprint)),
		h("span", {}, `${vault.made} made, ${vault.kept} kept`),
	] : []);
	part("list", vault && [vault.rows, vault.empty], () => (vault ? list(vault) : []));
	$("list").querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
	const selected = vault?.rows.find((row) => row.selected);
	if (selected) $("list").setAttribute("aria-activedescendant", `row-${selected.id}`);
	else $("list").removeAttribute("aria-activedescendant");
	part("item", vault?.item, () => (vault?.item ? item(vault.item) : []));
	const hint = innerWidth < 736 ? "Find or type any site" : "Find an account, or type any site";
	part("prompt", hint, () => [text("prompt", "prompt", "Find an account or type a site", hint, "", false, () => send({ do: "focus", focus: "prompt" }))]);
	const prompt = inputs.get("prompt")!;
	if (prompt.value !== (vault?.prompt ?? "")) prompt.value = vault?.prompt ?? "";
	part("hints", vault?.hints, () => (vault?.hints ?? []).map(({ key, label, action }) => {
		const button = h("button", { "data-act": action, tabindex: "-1" }, h("kbd", { class: symbols(key) }, key), key && " ", label);
		button.addEventListener("click", () => send({ do: "act", action }));
		return button;
	}));
	part("status", vault?.status, () => (vault?.status ? [h("b", {}, vault.status.bad ? "ERROR" : "OKAY!"), vault.status.text] : []));
	$("status").toggleAttribute("data-bad", !!vault?.status?.bad);

	const open = vault?.dialog ?? null;
	const name = lock ? `lock ${lock.title} ${lock.hint}` : open ? `${open.kind} ${"title" in open ? open.title : ""}` : "";
	if (name !== dialogName) {
		// A new dialog starts with empty fields, and secrets do not outlive theirs.
		for (const [field, input] of inputs) {
			if (field === "master" || field === "filter" || field.startsWith("form")) {
				input.value = "";
				inputs.delete(field);
			}
		}
		painted.delete("dialog");
		dialogName = name;
	}
	$("cover").hidden = !name;
	$("dialog").ariaLabel = lock?.title ?? (!open ? null : "title" in open ? open.title : DIALOG_NAMES[open.kind]);
	part("dialog", lock ?? open, () => (lock ? lockScreen(lock) : open ? dialog(open) : []));
	const picked = $("dialog").querySelector('[aria-selected="true"], [data-live]');
	picked?.scrollIntoView({ block: "nearest" });
	// The dialog keeps the focus while its lines are picked with the keys.
	if (picked?.id) $("dialog").setAttribute("aria-activedescendant", picked.id);
	else $("dialog").removeAttribute("aria-activedescendant");

	const target = lock ? (inputs.get("master") ?? $("dialog")) : open ? dialogFocus(open) : vaultFocus(vault);
	// On a phone, focusing a field opens the keyboard. Only a tap does that, or moving on from one field to the next.
	const opens = touch && target instanceof HTMLInputElement && !(name && before instanceof HTMLInputElement);
	if (target && !opens && document.activeElement !== target) target.focus({ preventScroll: true });
	if (target === before && target instanceof HTMLInputElement && cursor) target.setSelectionRange(...cursor);
	painting = false;
	moveCaret();
}

function vaultFocus(vault: Vault | null): HTMLElement | undefined {
	if (vault?.focus === "prompt") return inputs.get("prompt");
	if (vault?.focus === "list") return $("list");
	const live = document.querySelector<HTMLElement>("#item [data-live]");
	return live?.querySelector("input") ?? live ?? $("item");
}

function dialogFocus(dialog: Dialog): HTMLElement | undefined {
	if (dialog.kind === "commands") return inputs.get("filter");
	return dialog.kind === "form" ? inputs.get(`form${dialog.at}`) : $("dialog");
}

function list({ rows, empty }: Vault): Child[] {
	if (!rows.length) return [h("p", { class: "none" }, empty)];
	let group: string | undefined;
	return rows.flatMap((row) => {
		const el = h("div", { class: "opt", role: "option", id: `row-${row.id}`, "aria-selected": String(row.selected) },
			h("span", {}, row.title), h("span", { class: `side ${row.kind}` }, row.side));
		el.addEventListener("click", () => {
			send({ do: "row", id: row.id });
			if (matchMedia("(max-width: 46rem)").matches) send({ do: "focus", focus: "recipe" });
		});
		const head = row.group !== group && h("div", { class: "group", role: "presentation" }, row.group);
		group = row.group;
		return [head, el];
	});
}

/** Digits and symbols stand out, so `0` and `O` are easier to tell apart. */
const characters = (value: string) => [...value].map((c) => {
	const kind = /[0-9]/.test(c) ? "digit" : /[\p{Alphabetic}\s]/u.test(c) ? "" : "symbol";
	return kind ? h("span", { class: kind }, c) : c;
});

function item({ title, favorite, origin, value, problem, changes, settings, login }: Item): Child[] {
	const lines = (sign: string, kind: string, all: Lines) =>
		all.map(([label, now]) => h("p", { class: `change ${kind}` }, h("span", {}, sign), h("span", {}, label), h("span", {}, now)));
	return [
		rail(favorite ? `${title} ★` : title),
		h("p", { class: "dim" }, origin),
		h("p", { class: "block" }, ...(problem ? [h("span", { class: "dim" }, problem)]
			: value !== null ? characters(value)
			: [h("span", { role: "img", "aria-label": "Password, hidden" }, "•".repeat(16))])),
		...(changes ? [...lines("-", "del", changes.old), ...lines("+", "add", changes.new), h("p", { class: "note" }, changes.note)] : []),
		...settings.map(setting),
		login !== null && h("div", { class: "f" }, h("span", { class: "k" }, "login"), login || h("span", { class: "dim" }, "none")),
	];
}

function setting({ id, label, value, on, live }: Setting) {
	const go = (forward: boolean | null) => send({ do: "setting", setting: id, forward });
	const k = h("span", { class: "k" }, label);
	if (id === "login") {
		return h("div", { class: "f", "data-live": live }, k, text("login", "login", "Login", "none", value, false, () => go(null)));
	}
	const role = on === null ? "spinbutton" : "switch";
	const el = h("div", {
		class: "f", role, tabindex: "-1", "data-live": live, "aria-label": label,
		"aria-checked": on === null ? null : String(on), "aria-valuetext": on === null ? value : null,
	}, k);
	if (on !== null) {
		el.append(h("i", { "aria-hidden": "true" }, on ? "●" : "○"), value);
		el.addEventListener("click", () => go(true));
		return el;
	}
	const back = h("span", { class: "step", "aria-hidden": "true" }, "‹");
	back.addEventListener("click", (e) => { e.stopPropagation(); go(false); });
	el.append(back, h("span", { class: "value" }, value), h("span", { class: "step", "aria-hidden": "true" }, "›"));
	el.addEventListener("click", () => go(true));
	return el;
}

/** The lines of the first questions, picked with the pointer, the arrows or their number. */
function options(question: string, all: Lock["options"]) {
	return h("div", { class: "picks", role: "listbox", "aria-label": question }, ...all.map(({ label, detail, selected }, at) => {
		const el = h("div", { class: "pick", role: "option", id: `pick-${at}`, "aria-selected": String(selected) },
			h("span", { class: "number", "aria-hidden": "true" }, String(at + 1)), h("span", { class: "label" }, label), h("span", { class: "detail" }, detail));
		el.addEventListener("click", () => send({ do: "point", at }));
		return el;
	}));
}

function lockScreen({ title, hint, enter, back, note, bad, deriving, field, hidden, options: picks, reveal, keys }: Lock): Child[] {
	const answer = deriving ? h("p", { class: "line dim", role: "status" }, "Deriving key…")
		: field ? h("div", { class: "line" }, h("span", { class: "gt", "aria-hidden": "true" }, ">"), text("master", "master", hint, hint, "", hidden))
		: h("div", { class: "form" }, h("p", {}, hint), options(hint, picks));
	const goes: [string, string, string][] = [field ? ["unlock", "enter", enter] : ["enter", "enter", enter]];
	if (!field) goes.unshift(["down", "↑/↓", "choose"]);
	if (back) goes.push(["esc", "esc", "back"]);
	return [
		rail(title),
		reveal && h("p", { class: "secret" }, reveal),
		answer,
		note && h("p", { class: bad ? "problem" : "dim", role: bad ? "alert" : null }, note),
		...keys.map(({ key, label }) => keysLine([key, key, label])),
		keysLine(...goes),
	];
}

function menu(rows: PickRow[], pick: number, none: string) {
	return h("div", { class: "menu", role: "listbox" }, ...(rows.length ? rows.map((row, at) => {
		const el = h("div", { class: "opt", role: "option", "aria-selected": String(at === pick) }, h("span", {}, row.label), h("span", { class: `side ${symbols(row.side)}` }, row.side));
		el.addEventListener("click", () => { send({ do: "point", at }); key("enter"); });
		return el;
	}) : [h("p", { class: "none" }, none)]));
}

function dialog(open: Dialog): Child[] {
	switch (open.kind) {
		case "commands":
			return [
				rail("Commands"),
				h("div", { class: "line" }, h("span", { class: "gt", "aria-hidden": "true" }, ">"), text("filter", "filter", "Filter commands", "Type to filter", open.filter, false)),
				menu(open.rows, open.pick, "No command matches."),
				keysLine(["down", "↑/↓", "choose"], ["enter", "enter", "confirm"], ["esc", "esc", "cancel"]),
			];
		case "history":
			return [
				rail("Earlier passwords"),
				h("div", { class: "form" }, menu(open.rows, open.pick, "The password has not changed.")),
				keysLine(["down", "↑/↓", "choose"], ["enter", "enter", "copy"], ["r", "r", open.shown ? "hide" : "show"], ["esc", "esc", "close"]),
			];
		case "settings":
			return [
				rail("Settings"),
				h("div", { class: "form menu", role: "group", "aria-label": "Settings" }, ...open.rows.map(({ label, on }, at) => {
					const el = h("div", { class: "opt switch", role: "switch", id: `setting-${at}`, "aria-checked": String(on), "data-live": at === open.pick },
						h("i", { "aria-hidden": "true" }, on ? "●" : "○"), h("span", {}, label), h("span", { class: "side", "aria-hidden": "true" }, on ? "on" : "off"));
					el.addEventListener("click", () => { send({ do: "point", at }); key("enter"); });
					return el;
				})),
				h("p", { class: "dim" }, open.note),
				keysLine(["down", "↑/↓", "choose"], ["enter", "enter", "change"], ["esc", "esc", "close"]),
			];
		case "form":
			return [
				rail(open.title),
				h("p", { class: "dim" }, open.note),
				h("div", { class: "form" }, ...open.fields.map(({ label, hint, text: value, hidden }, at) =>
					h("div", { class: "line" }, h("label", {}, label), h("span", { class: "gt", "aria-hidden": "true" }, ">"),
						text(`form${at}`, { form: at }, label, hint, value, hidden, () => send({ do: "point", at }))))),
				open.problem && h("p", { class: "problem", role: "alert" }, open.problem),
				keysLine(["enter", "enter", open.at + 1 === open.fields.length ? "confirm" : "next"], ["esc", "esc", "cancel"]),
			];
		case "confirm":
			return [rail(open.title), h("p", { class: "form" }, open.question), keysLine(["enter", "enter", open.verb], ["esc", "esc", open.cancel])];
	}
}

// ── Keys and pointer ────────────────────────────────────────────────────────────────────

const NAMED: Record<string, string> = {
	Enter: "enter", Escape: "esc", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
	Home: "home", End: "end", Backspace: "backspace", Delete: "delete",
};
/** Fields do their own editing. Only these keys mean something else in one. */
const FROM_FIELDS: Record<string, true> = {
	enter: true, esc: true, tab: true, backtab: true, up: true, down: true,
	"ctrl+p": true, "ctrl+o": true, "ctrl+s": true, "ctrl+g": true, "ctrl+l": true,
};
/** What else the lock screen's field hands over: the choices listed under it. */
const FROM_MASTER: Record<string, true> = { "ctrl+e": true, "ctrl+t": true, "ctrl+y": true, "ctrl+d": true, "ctrl+b": true, "ctrl+k": true };

function pressed(e: KeyboardEvent) {
	// Shortcuts with the command key belong to the menu bar or the browser.
	if (e.metaKey || e.isComposing) return;
	const typed = e.key.length === 1;
	const name = e.key === "Tab" ? (e.shiftKey ? "backtab" : "tab") : typed && e.ctrlKey ? `ctrl+${e.key}` : typed ? e.key : NAMED[e.key];
	// On a Mac, quitting is ⌘Q.
	if (!name || name === "ctrl+c") return;
	const field = e.target instanceof HTMLInputElement ? e.target : null;
	const master = !!field && field === inputs.get("master");
	const handed = FROM_FIELDS[name] || (master && FROM_MASTER[name]);
	if (field && !handed && !(name === "/" && field === inputs.get("prompt") && !field.value)) return;
	// A browser keeps its own shortcuts, such as reload, where the app has none.
	if (typed && e.ctrlKey && !handed && !FROM_MASTER[name]) return;
	e.preventDefault();
	if (master) {
		if (name === "enter") return unlock();
		if (name === "esc") field.value = "";
		else if (!name.startsWith("ctrl+")) return;
	}
	key(name);
}

// ── Block cursor ────────────────────────────────────────────────────────────────────────

const caret = h("span", { class: "caret", "aria-hidden": "true" });
function moveCaret() {
	const input = document.activeElement;
	if (!(input instanceof HTMLInputElement) || !input.parentElement) return caret.remove();
	const at = input.selectionEnd ?? 0;
	const under = input.value ? (input.type === "password" ? "" : input.value[at]) : input.placeholder[0];
	caret.textContent = under ?? "";
	caret.style.left = `calc(${input.value ? at : 0}ch - ${input.scrollLeft}px)`;
	if (caret.parentElement !== input.parentElement) input.parentElement.append(caret);
}

// ── Header, and go ──────────────────────────────────────────────────────────────────────

const LOGO = [
	"1111 1111 1111 1111 1111 1000 1111 1001 1110",
	"1001 1001 1000 1000 1000 1000 1001 1001 1001",
	"1111 1111 1111 1111 1000 1000 1001 1001 1001",
	"1000 1001 0001 0001 1000 1000 1001 1001 1001",
	"1000 1001 1111 1111 1111 1111 1111 1111 1110",
];
function logo() {
	const svg = (tag: string, attributes: Record<string, string>) => {
		const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
		for (const [name, value] of Object.entries(attributes)) el.setAttribute(name, value);
		return el;
	};
	const shade = svg("linearGradient", { id: "shade", gradientUnits: "userSpaceOnUse", x1: "0", x2: "44", y1: "0", y2: "0" });
	shade.append(svg("stop", { offset: "0" }), svg("stop", { offset: "1" }));
	const pixels = LOGO.flatMap((line, y) => [...line].flatMap((on, x) => (on === "1" ? [svg("rect", { x: String(x), y: String(y), width: "1", height: "1" })] : [])));
	document.querySelector("#logo")!.append(shade, ...pixels);
}

/** A phone's keyboard covers the page instead of shrinking it, so the page has to make room itself. */
function fit() {
	const { height } = visualViewport!;
	document.documentElement.style.setProperty("--height", `${height}px`);
	document.body.toggleAttribute("data-keyboard", height < innerHeight - 100);
	scrollTo(0, 0);
}
/** Puts the app into the page and shows what the host says. */
export async function start(to: Host) {
	host = to;
	document.body.insertAdjacentHTML("afterbegin", shell);
	logo();
	for (const el of document.querySelectorAll(".hatch")) el.textContent = Array(el.closest(".big") ? 4 : 1).fill(HATCH).join("\n");

	document.addEventListener("keydown", pressed);
	// Buttons and rows act without taking the focus, which Rust decides.
	document.addEventListener("mousedown", (e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault(); });
	document.addEventListener("contextmenu", (e) => { if (!(e.target instanceof HTMLInputElement)) e.preventDefault(); });
	document.querySelector(".prompt")!.addEventListener("click", () => inputs.get("prompt")?.focus());
	matchMedia("(max-width: 46rem)").addEventListener("change", () => send({ do: "look" }));
	for (const type of ["selectionchange", "focusin", "focusout", "input", "keyup", "scroll"]) {
		document.addEventListener(type, () => requestAnimationFrame(moveCaret), true);
	}
	visualViewport!.addEventListener("resize", fit);
	visualViewport!.addEventListener("scroll", fit);

	await host.onChanged(() => send({ do: "look" }));
	send({ do: "look" });
}
