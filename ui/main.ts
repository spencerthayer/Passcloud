/**
 * Paints the screen that the Rust app describes, and tells it what the user did. All decisions are made there,
 * in crates/passcloud-app, so this app and the terminal app always behave the same.
 *
 * Every app with a window or a page is this one. Each gives `start` its way to reach the Rust app.
 */
import { type Child, dot, h, tool } from "./dom";
import { type Chart, type Character, type Code, type Meter, characters as largeType, chart as drawChart, code as drawCode, meter as drawMeter } from "./draw";
import { type Actions, type Layout, type Row, layout as drawLayout } from "./layouts";
import { lastWorn, picture as iconArt, wear } from "./wear";
import shell from "./shell.html?raw";
import palettes from "./palettes.json";
import gogh from "./gogh.json";
import "./style.css";

// ── What Rust sends and gets: crates/passcloud-app/src/screen.rs ────────────────────────

type Focus = "prompt" | "list" | "recipe";
type TextField = "master" | "prompt" | "login" | "filter" | { form: number };
type Lines = [label: string, value: string][];
interface PickRow { label: string; side: string; group: string; on: boolean | null; tool: string | null; tone: string; color: string | null; folderContext: boolean; theme?: Theme; icon?: string }
interface KeyName { key: string; label: string }

interface Lock {
	title: string;
	vault: string | null;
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
	keys: KeyName[];
}
interface Setting { id: string; label: string; value: string; on: boolean | null; live: boolean; copy: boolean }
interface Linked { id: string; title: string; side: string }
/** A field of the open record: crates/passcloud-app/src/present.rs. */
interface FileView { id: string; about: string; missing: boolean; image: boolean }
interface FieldView {
	id: string; label: string; section: string; lines: string[]; tone: string; block: boolean; swatch: string | null;
	href: string | null; links: Linked[]; copy: boolean; reveal: boolean | null; problem: string | null; live: boolean;
	files: FileView[]; code: Code | null; chart: Chart | null; meter: Meter | null; large: boolean;
	checks: boolean[];
}
interface Item {
	tags: { name: string; color: string }[];
	title: string; favorite: boolean; origin: string; about: string; password: boolean; value: string | null; problem: string | null;
	changes: { old: Lines; new: Lines; note: string } | null; settings: Setting[]; fields: FieldView[]; referrers: Linked[]; actions: Hint[];
}
/** A line of a sheet: crates/passcloud-app/src/sheet.rs. */
interface Control {
	key: string;
	kind: "heading" | "note" | "text" | "area" | "number" | "slider" | "toggle" | "radio" | "select" | "check" | "date" | "time" | "month" | "open" | "button" | "readonly" | "file";
	label: string; value: string; hint: string; help: string; options: string[]; on: boolean | null; range: [number, number, number] | null;
	error: string | null; secret: boolean; filled: boolean; revealed: boolean; required: boolean; remove: boolean; edit: boolean;
	moves: boolean; generate: boolean; swatch: string | null; preview: string | null; rev: number; live: boolean; depth: number;
}
interface Hint { key: string; label: string; action: string }
type Dialog =
	| { kind: "commands"; filter: string; rows: PickRow[]; pick: number }
	| { kind: "history"; rows: PickRow[]; pick: number; shown: boolean }
	| { kind: "form"; title: string; note: string; fields: { label: string; hint: string; text: string; hidden: boolean }[]; at: number; problem: string | null }
	| { kind: "settings"; note: string; rows: { label: string; on: boolean; value: string | null }[]; pick: number }
	| { kind: "confirm"; title: string; question: string; verb: string; cancel: string }
	| { kind: "pick"; title: string; context: boolean; note: string; filter: string; rows: PickRow[]; pick: number; keys: KeyName[] }
	| { kind: "sheet"; title: string; note: string; problem: string | null; controls: Control[]; keys: KeyName[] }
	| { kind: "show"; title: string; note: string; characters: Character[]; code: Code | null; keys: KeyName[] };
interface Scope { label: string; actions: Hint[] }
interface Vault {
	fingerprint: string; made: number; kept: number; other: number; prompt: string; focus: Focus; scope: Scope | null;
	columns: string[]; layout: Layout | null; rows: Row[]; empty: string; deriving: boolean;
	filters: { query: string; label: string; count: number }[];
	item: Item | null; hints: Hint[]; status: { text: string; bad: boolean } | null; dialog: Dialog | null;
	/** The first keys of shortcuts the user changed, and whether one of several keys is half typed. */
	shortcuts: string[]; pending: boolean;
}
type Theme = "passcloud" | keyof typeof palettes | { gogh: string } | { custom: string };
interface ThemePalette { name: string; background: string; foreground: string; cursor: string; colors: string[] }
interface Appearance { theme: Theme; mode: "system" | "light" | "dark"; header?: "logo" | "compact"; icon?: string; palette?: ThemePalette | null }
const goghBySlug = new Map(gogh.map(theme => [theme.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, ""), theme]));
function importedPalette(theme: Theme, palette?: ThemePalette | null) {
	if (palette) return palette;
	const source = typeof theme === "string" || !("gogh" in theme) ? undefined : goghBySlug.get(theme.gogh);
	if (!source) return undefined;
	const { background, foreground, cursor } = source;
	const colors = Array.from({ length: 16 }, (_, at) => source[`color_${String(at + 1).padStart(2, "0")}` as keyof typeof source]);
	return { background, foreground, cursor, colors };
}
export interface Screen { version: string; place: string; touch: boolean; palette: boolean; appearance: Appearance; lock: Lock | null; vault: Vault | null }

type ContextTarget = { kind: "row" | "field"; id: string } | { kind: "folder"; at: number }
	| { kind: "password" | "activeFolder" };

export type Did =
	| { do: "look" }
	| { do: "key"; key: string }
	| { do: "text"; field: TextField; text: string }
	| { do: "act"; action: string }
	| { do: "row"; id: string }
	| { do: "context"; target: ContextTarget }
	| { do: "setting"; setting: string; forward: boolean | null }
	| { do: "focus"; focus: Focus }
	| { do: "point"; at: number }
	| { do: "control"; key: string; op: Op }
	| { do: "field"; id: string; op: "focus" | "copy" | "reveal" | "follow" | { check: { at: number; done: boolean } } }
	| { do: "open"; id: string }
	| { do: "card"; id: string; lane: string }
	| { do: "saveFile"; field: string; file: string };
export type Op = "focus" | "press" | "remove" | "edit" | "reveal" | "generate" | "check"
	| { text: string } | { set: string } | { step: boolean } | { move: boolean };

export interface Host {
	/** Set where the page cannot open a link itself, and has the app do it. */
	opensLinks?: boolean;
	handle(did: Did): Promise<Screen>;
	/** The slow part of unlocking, asked for once the screen says it is being done. */
	derive(): Promise<Screen>;
	/** Calls `changed` whenever the screen may differ although nothing was done in it. */
	onChanged(changed: () => void): unknown;
	/** An image file on show, as a `data:` address. */
	preview(id: string): Promise<string | null>;
	/** Set in the quick-access palette's own window. */
	palette?: boolean;
	/** Lets the native host uncover a freshly drawn foreground frame. */
	painted?(screen: Screen): void;
	/** Dresses what is around the page in the chosen icon: a toolbar button, a Dock or a home screen. */
	wear?(icon: string, art: string): void;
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
			if (screen.lock?.deriving || screen.vault?.deriving) {
				show(screen);
				screen = await host.derive();
			}
			if (waiting === 1) show(screen);
		} catch (e) {
			console.error(e);
		} finally {
			waiting--;
		}
	});
}

const key = (name: string) => send({ do: "key", key: name });

/** The palette's window paints only the palette, and the full window leaves it alone. */
function show(screen: Screen) {
	if (host.palette) document.body.toggleAttribute("data-away", !screen.palette);
	if (screen.palette === !!host.palette) {
		paint(screen);
		host.painted?.(screen);
	}
}

// ── Building elements ───────────────────────────────────────────────────────────────────

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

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
	const slot = name && inputs.get(name) === typing ? made.querySelector(`[data-field="${CSS.escape(name)}"]`) : null;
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

const DIALOG_NAMES = { commands: "Commands", history: "Earlier versions", settings: "Settings" };
function keyCap(key: string) {
	const text = key.replaceAll("⌃", "Ctrl+").replaceAll("⌥", "Alt+")
		.replaceAll("⇧", "Shift+").replaceAll("⌘", "Cmd+").toUpperCase();
	return h("kbd", { class: "keycap" }, text);
}
function actionFace(key: string, label: string) {
	return [
		h("span", { class: "bracket", "aria-hidden": "true" }, "["),
		key && keyCap(key),
		h("span", { class: "action-label" }, label),
		h("span", { class: "bracket", "aria-hidden": "true" }, "]"),
	];
}
const HATCH = "╱".repeat(400);
const rail = (title: string) => h("h2", { class: "rail" }, h("span", {}, title), h("i", { class: "hatch", "aria-hidden": "true" }, HATCH));

const keysLine = (...keys: [name: string, shown: string, label: string][]) =>
	h("p", { class: "keys" }, ...keys.map(([name, shown, label]) => {
		const button = h("button", { class: "action", "data-key": name, tabindex: "-1" }, ...actionFace(shown, label));
		button.addEventListener("click", () => (name === "unlock" ? unlock() : key(name)));
		return button;
	}));

// ── Text fields ─────────────────────────────────────────────────────────────────────────

type TextInput = HTMLInputElement | HTMLTextAreaElement;
const isText = (el: unknown): el is TextInput =>
	el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && el.type !== "range");

/** Kept between paints, so that the cursor, the selection and undo survive. */
const inputs = new Map<string, TextInput>();

interface Slot {
	label: string;
	hint: string;
	value: string;
	hidden: boolean;
	/** A field of several lines. */
	area?: boolean;
	/** `date`, `time` or `month`, for the system's own picker. */
	type?: string;
	/** Bumped when the value changed other than by typing. */
	rev?: number;
	typed?: (value: string) => void;
	picked?: () => void;
}

/** A place for a field. `part` puts the field in it. */
function slot(name: string, { label, hint, value, hidden, area, type, rev, typed, picked }: Slot) {
	let input = inputs.get(name);
	const tag = area ? "TEXTAREA" : "INPUT";
	if (!input || input.tagName !== tag) {
		const attributes = { autocomplete: "off", autocapitalize: "none", autocorrect: "off", spellcheck: "false", enterkeyhint: area ? null : "go" };
		const made: TextInput = area ? h("textarea", attributes) : h("input", attributes);
		const send = () => {
			if (made.hasAttribute("data-range-value")) {
				if (!/^\d*$/.test(made.value)) {
					made.value = made.dataset.wholeValue ?? "";
					return;
				}
				made.dataset.wholeValue = made.value;
			}
			(made as TextInput & { typed?: (value: string) => void }).typed?.(made.value);
		};
		made.addEventListener("input", (e) => { if (!(e as InputEvent).isComposing) send(); });
		made.addEventListener("compositionend", send);
		made.addEventListener("focus", () => { if (!painting) (made as TextInput & { picked?: () => void }).picked?.(); });
		inputs.set(name, (input = made));
	}
	Object.assign(input, { typed, picked });
	input.placeholder = hint;
	input.ariaLabel = label;
	if (input instanceof HTMLInputElement) input.type = hidden ? "password" : (type ?? "text");
	else {
		input.classList.toggle("concealed", hidden);
		input.rows = Math.min(Math.max(value.split("\n").length, 2), 10);
	}
	// A concealed value is not sent back, so what is in the field stays until something else changes it.
	const changed = rev !== undefined && input.dataset.rev !== String(rev);
	if (changed) input.dataset.rev = String(rev);
	if ((changed || !hidden) && input.value !== value) input.value = value;
	return h("span", { class: "in", "data-field": name });
}

/** A field of a form, or one that stays on screen. */
function text(name: string, field: TextField, label: string, hint: string, value: string, hidden: boolean, picked?: () => void) {
	const typed = field === "master" ? undefined : (text: string) => send({ do: "text", field, text });
	return slot(name, { label, hint, value, hidden, typed, picked });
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
let bound = new Set<string>();
let pending = false;
let dialogName = "";
let contextPoint: { x: number; y: number } | null = null;
let liveLine: string | null = null;
let listSelection = "";
let itemSelection: string | undefined;
const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
let dialogArrival: Animation | undefined;
let themeProperties: string[] = [];

function goghColors({ background, foreground, cursor, colors }: { background: string; foreground: string; cursor: string; colors: string[] }): Record<string, string> {
	const blend = (weight: number) => `color-mix(in srgb, ${foreground} ${weight}%, ${background})`;
	return { ground: background, ink: foreground, block: blend(10), iron: blend(37), "ink-2": blend(78), "ink-3": blend(64),
		select: foreground, "on-select": background, "on-caret": background, pink: cursor,
		violet: colors[5]!, green: colors[2]!, blue: colors[4]!, amber: colors[3]!, "bad-text": colors[1]! };
}

function paint({ version, place, touch, appearance, lock, vault }: Screen) {
	painting = true;
	const before = document.activeElement;
	const cursor = isText(before) ? ([before.selectionStart, before.selectionEnd] as const) : null;

	const root = document.documentElement;
	const theme = appearance.theme;
	const themeName = typeof theme === "string" ? theme : "gogh" in theme ? `gogh:${theme.gogh}` : `custom:${theme.custom}`;
	if (root.dataset.theme !== themeName) {
		for (const name of themeProperties) root.style.removeProperty(`--${name}`);
		const imported = importedPalette(theme, appearance.palette);
		const builtIn = typeof theme === "string" && theme !== "passcloud" ? palettes[theme] : null;
		const colors = imported ? goghColors(imported) : builtIn && Object.fromEntries(
			Object.entries(builtIn).map(([name, [light, dark]]) => [name, `light-dark(${light}, ${dark})`]),
		);
		themeProperties = Object.keys(colors || {});
		for (const [name, value] of Object.entries(colors || {})) root.style.setProperty(`--${name}`, value);
		root.dataset.theme = themeName;
	}
	if (root.dataset.colorMode !== appearance.mode) root.dataset.colorMode = appearance.mode;
	if (!host.palette) document.body.dataset.header = appearance.header === "compact" ? "compact" : "logo";
	// A locked vault has no choice to give, so the last one stays.
	if (!host.palette && !lock) wear(appearance.icon ?? "cloudLock", host.wear);
	document.body.toggleAttribute("data-touch", touch);
	bound = new Set(vault?.shortcuts);
	pending = !!vault?.pending;
	// Pictures of one vault do not outlive it.
	if (lock) pictures.clear();
	document.body.toggleAttribute("data-locked", !!lock);
	document.body.toggleAttribute("data-palette", !!host.palette);
	document.body.dataset.view = vault?.focus === "recipe" ? "item" : "list";
	const layout = vault?.layout?.kind ?? (vault?.columns.length ? "table" : "list");
	document.body.dataset.layout = layout;
	// Everything but a plain list takes the whole width, and a record takes its place once opened.
	document.body.toggleAttribute("data-wide", layout !== "list");
	part("version", version, () => [version]);
	part("meta", vault && [place, vault.fingerprint, vault.made, vault.kept, vault.other], () => vault ? [
		h("span", {}, place),
		h("span", {}, h("i", { "aria-hidden": "true" }, "◆ "), h("b", {}, vault.fingerprint)),
		h("span", {}, `${vault.made} made, ${vault.kept} kept${vault.other ? `, ${vault.other} other` : ""}`),
	] : []);
	part("scope", vault?.scope, () => (vault?.scope ? [
		h("b", {}, vault.scope.label),
		h("span", { class: "tools" }, ...vault.scope.actions.map(actionButton)),
	] : []));
	part("list", vault && [vault.rows, vault.empty, vault.columns, vault.layout], () => (vault ? list(vault) : []));
	$("list").style.setProperty("--columns", String(vault?.columns.length ?? 0));
	const selected = $("list").querySelector('[aria-selected="true"]');
	const selection = selected?.id ?? "";
	if (selection !== listSelection) arriveAt(selected);
	listSelection = selection;
	if (selected) $("list").setAttribute("aria-activedescendant", selected.id);
	else $("list").removeAttribute("aria-activedescendant");
	part("filters", vault && [vault.filters, vault.prompt], () => (vault?.filters ?? []).map(({ query, label, count }) => {
		const on = vault!.prompt.trim() === query;
		const chip = h("button", { type: "button", class: "chip", "aria-pressed": String(on), tabindex: "-1" }, label, h("span", {}, String(count)));
		chip.addEventListener("click", () => send({ do: "text", field: "prompt", text: on ? "" : query }));
		return chip;
	}));
	part("item", vault?.item, () => (vault?.item ? item(vault.item) : []));
	const itemPane = $("item");
	const liveField = itemPane.querySelector<HTMLElement>("[data-live]");
	const liveItem = liveField?.dataset.fieldId ?? liveField?.ariaLabel ?? undefined;
	if (itemSelection !== liveItem && selection === itemPane.dataset.selection) {
		arriveAt(liveField);
	}
	if (itemPane.dataset.selection !== selection) itemPane.scrollTop = 0;
	itemPane.dataset.selection = selection;
	itemSelection = liveItem;
	const hint = innerWidth < 736 ? "Find or type any site" : "Find an account, or type any site";
	part("prompt", hint, () => [text("prompt", "prompt", "Find an account or type a site", hint, "", false, () => send({ do: "focus", focus: "prompt" }))]);
	const prompt = inputs.get("prompt")!;
	if (prompt.value !== (vault?.prompt ?? "")) prompt.value = vault?.prompt ?? "";
	part("hints", vault?.hints, () => (vault?.hints ?? []).map(actionButton));
	const workspace = !host.palette && vault?.hints.filter(({ action }) => action === "new" || action === "folders" || action === "commands");
	part("workspace", workspace, () => workspace ? [
		h("h2", { class: "pane-title" }, "Workspace"),
		...workspace.map(actionButton),
		actionButton({ key: "", label: "saved views", action: "views" }),
	] : []);
	part("status", vault?.status, () => (vault?.status ? [h("b", {}, vault.status.bad ? "ERROR" : "OKAY!"), vault.status.text] : []));
	$("status").toggleAttribute("data-bad", !!vault?.status?.bad);

	const open = vault?.dialog ?? null;
	// The security dashboard's title has its score in it, which changes without it being another list.
	const context = open?.kind === "pick" && open.context;
	const kind = context ? "context" : open?.kind ?? "lock";
	const name = lock ? `lock ${lock.vault} ${lock.title} ${lock.hint}` : open ? `${kind} ${"title" in open ? open.title.replace(/\d+/g, "") : ""}` : "";
	const newDialog = name !== dialogName;
	if (newDialog) {
		// A new dialog starts with empty fields, and secrets do not outlive theirs.
		for (const [field, input] of inputs) {
			if (field === "master" || field === "filter" || field.startsWith("form") || field.startsWith("control:")) {
				input.value = "";
				inputs.delete(field);
			}
		}
		painted.delete("dialog");
		dialogName = name;
		liveLine = null;
	}
	$("cover").hidden = !name;
	document.querySelector<HTMLElement>(".term")!.inert = !!name;
	const panel = $("dialog");
	const previousBody = panel.querySelector<HTMLElement>(".dialog-body");
	const scrollTop = newDialog ? 0 : previousBody?.scrollTop ?? 0;
	panel.dataset.kind = kind;
	panel.ariaLabel = lock?.title ?? (!open ? null : "title" in open ? open.title : DIALOG_NAMES[open.kind]);
	part("dialog", lock ?? open, () => lock ? dialogFrame(lockScreen(lock)) : open ? dialogFrame(dialog(open)) : []);
	const body = panel.querySelector<HTMLElement>(".dialog-body");
	if (body && body.scrollTop !== scrollTop) body.scrollTop = scrollTop;
	positionContext();
	const picked = panel.querySelector<HTMLElement>('[aria-selected="true"], [data-live]');
	// Updates to values and the clock must not snap a list back while the user is scrolling.
	const live = picked?.id || picked?.dataset.control || null;
	if (live !== liveLine) arriveAt(picked);
	liveLine = live;
	// The dialog keeps the focus while its lines are picked with the keys.
	if (picked?.id) $("dialog").setAttribute("aria-activedescendant", picked.id);
	else $("dialog").removeAttribute("aria-activedescendant");

	const target = lock ? (inputs.get("master") ?? $("dialog")) : open ? dialogFocus(open) : vaultFocus(vault);
	// On a phone, focusing a field opens the keyboard. Only a tap does that, or moving on from one field to the next.
	const opens = touch && isText(target) && !(name && !newDialog && isText(before));
	if (opens && name && !panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
	else if (target && !opens && document.activeElement !== target) target.focus({ preventScroll: true });
	if (target === before && isText(target) && cursor && cursor[0] !== null) target.setSelectionRange(...cursor);
	painting = false;
	moveCaret();
	if (newDialog) {
		dialogArrival?.cancel();
		if (name && !reducedMotion.matches) {
			dialogArrival = panel.animate(
				context
					? [{ opacity: 0.65, scale: "0.975" }, { opacity: 1, scale: "1" }]
					: [{ opacity: 0.7, transform: "translateY(5px) scale(.992)" }, { opacity: 1, transform: "none" }],
				{ duration: 200, easing: "cubic-bezier(.22, 1.45, .42, 1)" },
			);
		}
	}
}

function arriveAt(row: Element | null | undefined) {
	row?.scrollIntoView({ block: "nearest", inline: "nearest" });
	row?.setAttribute("data-arrived", "");
}

function dialogFrame(children: Child[]): Child[] {
	const title = children.shift();
	const last = children.at(-1);
	const keys = last instanceof HTMLElement && last.classList.contains("keys") ? children.pop() : null;
	return [title ?? false, h("div", { class: "dialog-body" }, ...children), keys ?? false];
}

function positionContext() {
	const panel = $("dialog");
	if (panel.dataset.kind !== "context" || !contextPoint) return;
	const { offsetWidth: width, offsetHeight: height } = panel;
	const { paddingTop, paddingRight, paddingBottom, paddingLeft } = getComputedStyle($("cover"));
	const viewportHeight = document.body.clientHeight;
	panel.style.left = `${Math.max(parseFloat(paddingLeft) + 4, Math.min(contextPoint.x, innerWidth - parseFloat(paddingRight) - width - 4))}px`;
	panel.style.top = `${Math.max(parseFloat(paddingTop) + 4, Math.min(contextPoint.y, viewportHeight - parseFloat(paddingBottom) - height - 4))}px`;
}

function vaultFocus(vault: Vault | null): HTMLElement | undefined {
	if (vault?.focus === "prompt") return inputs.get("prompt");
	if (vault?.focus === "list") return $("list");
	const live = document.querySelector<HTMLElement>("#item [data-live]");
	return live?.querySelector("input") ?? live ?? $("item");
}

function actionButton({ key, label, action }: Hint) {
	const button = h("button", { class: "action", "data-act": action, tabindex: "-1" }, ...actionFace(key, label));
	button.addEventListener("click", () => send({ do: "act", action }));
	return button;
}

function dialogFocus(dialog: Dialog): HTMLElement | undefined {
	if (dialog.kind === "pick" && dialog.context) return $("dialog");
	if (dialog.kind === "commands" || dialog.kind === "pick") return inputs.get("filter");
	if (dialog.kind === "sheet") {
		const live = dialog.controls.find((c) => c.live);
		return (live && inputs.get(`control:${live.key}`)) ?? $("dialog");
	}
	return dialog.kind === "form" ? inputs.get(`form${dialog.at}`) : $("dialog");
}

/** A click or tap on a record of the list. */
function choose(row: Row) {
	send({ do: "row", id: row.id });
	if (host.palette) return;
	// Where only one pane is on screen, a tap opens the record.
	if (document.body.hasAttribute("data-wide") || matchMedia("(max-width: 46rem)").matches) send({ do: "focus", focus: "recipe" });
}

const layoutActions: Actions = {
	choose,
	open: (id) => send({ do: "open", id }),
	move: (id, lane) => send({ do: "card", id, lane }),
	picture,
};

function list({ rows, empty, columns, layout }: Vault): Child[] {
	if (layout) return drawLayout(rows, layout, empty, layoutActions);
	if (!rows.length) return [h("p", { class: "none" }, empty)];
	let group: string | undefined;
	const all = rows.flatMap((row) => {
		const cells = columns.length
			? row.cells.map((cell, at) => h("span", {}, at === 0 && dot(row.color), cell))
			: [h("span", {}, dot(row.color), row.title),
				...(row.login ? [h("span", { class: "side login" }, row.login)] : []),
				h("span", { class: `side ${row.kind}` }, row.side)];
		const el = h("div", { class: columns.length ? "opt cells" : "opt", role: "option", id: `row-${row.id}`, "data-row": row.id, "aria-selected": String(row.selected) }, ...cells);
		el.addEventListener("click", () => choose(row));
		// What a search finds is ranked, and has no groups.
		const head = row.group !== group && !!row.group && h("div", { class: "group", role: "presentation" }, row.group);
		group = row.group;
		return [head, el];
	});
	if (columns.length) all.unshift(h("div", { class: "opt cells head", role: "presentation" }, ...columns.map((label) => h("span", {}, label))));
	return all;
}

/** Digits and symbols stand out, so `0` and `O` are easier to tell apart. */
const characters = (value: string) => [...value].map((c) => {
	const kind = /[0-9]/.test(c) ? "digit" : /[\p{Alphabetic}\s]/u.test(c) ? "" : "symbol";
	return kind ? h("span", { class: kind }, c) : c;
});

function item({ title, favorite, origin, about, tags, password, value, problem, changes, settings, fields, referrers, actions }: Item): Child[] {
	const lines = (sign: string, kind: string, all: Lines) =>
		all.map(([label, now]) => h("p", { class: `change ${kind}` }, h("span", {}, sign), h("span", {}, label), h("span", {}, now)));
	let section = "";
	return [h("div", { class: "record-layout" },
		h("div", { class: "record-main" },
			rail(favorite ? `${title} ★` : title),
			h("p", { class: "dim" }, origin),
			about && h("p", { class: "dim" }, about),
			tags.length > 0 && h("p", { class: "tags" }, ...tags.map((tag) => h("span", { class: "tag" }, dot(tag.color), tag.name))),
			password && passwordBlock(value, problem),
			password && !problem && h("p", { class: "password-tools" },
				tool("copy", () => send({ do: "act", action: "copyPassword" }), "Copy password"),
				tool(value === null ? "show" : "hide", () => send({ do: "field", id: "password", op: "reveal" }), value === null ? "Show password" : "Hide password")),
			(settings.length > 0 || !!changes) && h("section", { class: changes ? "record-recipe draft" : "record-recipe", "aria-label": "Derivation recipe" },
				h("h2", { class: "pane-title" }, changes ? "Recipe draft" : "Recipe"),
				...(changes ? [...lines("-", "del", changes.old), ...lines("+", "add", changes.new), h("p", { class: "note" }, changes.note)] : []),
				...settings.map(setting))),
		h("div", { class: "record-details" },
			...fields.flatMap((field) => {
				const head = field.section !== section && h("div", { class: "group" }, field.section);
				section = field.section;
				return [head, fieldRow(field)];
			}),
			referrers.length > 0 && h("div", { class: "group" }, "Referenced by"),
			...referrers.map((linked) => h("div", { class: "f link" }, recordLink(linked), h("span", { class: "side dim" }, linked.side))),
			actions.length > 0 && h("p", { class: "keys actions" }, ...actions.map(actionButton))),
	)];
}

function recordLink({ id, title }: Linked) {
	return tool(title, () => send({ do: "open", id }));
}

function swatch(color: string | null) {
	if (!color) return false;
	const el = h("i", { class: "swatch", "aria-hidden": "true" });
	el.style.background = color;
	return el;
}

/** Kept by content, which never changes under one ID. */
const pictures = new Map<string, string>();

function passwordBlock(value: Item["value"], problem: Item["problem"]) {
	const button = h("button", { type: "button", class: "block password-block", "data-context-password": true,
		"aria-label": "Copy and briefly show password", disabled: !!problem },
		...(problem ? [h("span", { class: "dim" }, problem)] : value !== null ? characters(value)
			: [h("span", { "aria-hidden": "true" }, "•".repeat(16))]));
	button.addEventListener("click", () => send({ do: "act", action: "flashPassword" }));
	return button;
}

function picture(id: string, about: string) {
	const img = h("img", { class: "preview", alt: about, "data-preview": id });
	const known = pictures.get(id);
	if (known) img.src = known;
	else void host.preview(id).then((address) => {
		if (!address) return;
		pictures.set(id, address);
		for (const el of document.querySelectorAll<HTMLImageElement>(`img[data-preview="${CSS.escape(id)}"]`)) el.src = address;
	});
	return img;
}

function file(field: string, { id, about, missing, image }: FileView) {
	return h("div", { class: "file" },
		h("div", { class: "about" }, h("span", {}, about),
			!missing && tool("save", () => send({ do: "saveFile", field, file: id }), `Save a copy of ${about}`)),
		missing && h("div", { class: "problem", role: "alert" }, "This file is not on this device."),
		image && picture(id, about));
}

function fieldRow({ id, label, lines, checks, tone, block, swatch: color, href, links, copy, reveal, problem, live, files, code, chart, meter, large }: FieldView) {
	const go = (op: "focus" | "copy" | "reveal" | "follow") => send({ do: "field", id, op });
	// What is drawn stands in for its lines of block characters. A meter comes after the value's own.
	const written = code || chart ? [] : meter ? lines.slice(0, -1) : lines;
	const shown: Child[] = files.length ? files.map((one) => file(id, one)) : links.length
		? links.map((linked) => h("div", {}, linked.id ? recordLink(linked) : linked.title, linked.side && h("span", { class: "dim" }, ` ${linked.side}`)))
		: written.map((line, at) => {
			if (checks[at] === undefined) return h("div", {}, ...(reveal ? characters(line) : [line || "\u00a0"]));
			const done = checks[at];
			const check = h("button", { class: "tool", type: "button", "aria-pressed": String(done), "aria-label": `${label} ${at + 1} used` }, ...characters(line));
			check.addEventListener("click", (event) => {
				event.stopPropagation();
				send({ do: "field", id, op: { check: { at, done: !done } } });
			});
			return h("div", {}, check);
		});
	let open: Node | false = false;
	if (href && host.opensLinks) open = tool("open", () => go("follow"), `Open ${label}`);
	else if (href) open = h("a", { class: "tool", href, target: "_blank", rel: "noopener noreferrer", tabindex: "-1", "aria-label": `Open ${label}` }, "open");
	const el = h("div", { class: "f field", tabindex: "-1", "data-live": live, "data-field-id": id },
		h("span", { class: "k" }, label),
		h("div", { class: `v ${tone}${block ? " code" : ""}${large ? " big-type" : ""}` }, swatch(color), ...shown,
			code && drawCode(code), chart && drawChart(chart), meter && drawMeter(meter),
			problem && h("div", { class: "problem" }, problem)),
		h("span", { class: "tools" },
			reveal !== null && tool(reveal ? "hide" : "show", () => go("reveal"), `${reveal ? "Hide" : "Show"} ${label}`),
			open,
			copy && tool("copy", () => go("copy"), `Copy ${label}`)));
	el.addEventListener("click", (e) => { if (!(e.target instanceof HTMLAnchorElement)) go("focus"); });
	return el;
}

function setting({ id, label, value, on, live, copy }: Setting) {
	const go = (forward: boolean | null) => send({ do: "setting", setting: id, forward });
	const k = h("span", { class: "k" }, label);
	if (id === "login") {
		return h("div", { class: "f", "data-live": live }, k, text("login", "login", "Login", "none", value, false, () => go(null)),
			copy && h("span", { class: "tools" }, tool("copy", () => send({ do: "field", id: "username", op: "copy" }), "Copy login")));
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

// ── Sheets ──────────────────────────────────────────────────────────────────────────────

/** One line of a sheet. */
function control(c: Control): Node {
	const op = (op: Op) => send({ do: "control", key: c.key, op });
	const name = c.label + (c.required ? " *" : "");
	const tools = h("span", { class: "tools" },
		c.secret && tool(c.revealed ? "hide" : "show", () => op("reveal"), `${c.revealed ? "Hide" : "Show"} ${c.label}`),
		c.kind === "file" && tool("save", () => op("press"), `Save a copy of ${c.label}`),
		c.generate && tool("generate", () => op("generate"), `Generate ${c.label}`),
		c.moves && tool("↑", () => op({ move: false }), `Move ${c.label} up`),
		c.moves && tool("↓", () => op({ move: true }), `Move ${c.label} down`),
		c.edit && tool(c.kind === "file" ? "replace" : "edit", () => op("edit"), c.kind === "file" ? `Replace ${c.label}` : `Change ${c.label}`),
		c.remove && tool("×", () => op("remove"), `Remove ${c.label}`));
	const attributes = (more: Record<string, string | boolean | null> = {}) => ({ "data-control": c.key, "data-live": c.live, ...more });
	const indent = (el: HTMLElement) => {
		el.style.setProperty("--depth", String(c.depth));
		return el;
	};
	const notes = [c.error && h("p", { class: "problem", role: "alert" }, c.error), c.live && c.help && h("p", { class: "help dim" }, c.help)];
	const row = (...shown: Child[]) => indent(h("div", { class: "control" }, ...shown, ...notes));

	if (c.kind === "note") return row(h("p", { class: "dim" }, c.label));
	if (c.kind === "heading") return row(h("div", attributes({ class: "group" }), h("span", {}, name), tools));
	if (c.kind === "button") {
		const button = h("button", attributes({ class: "button", tabindex: "-1" }), c.label);
		button.addEventListener("click", () => op("press"));
		return row(button);
	}

	const k = h("span", { class: "k" }, name);
	let shown: Child[];
	let click: (() => void) | undefined;
	let role: Record<string, string | null> = {};
	const field = (hint: string, area: boolean, type?: string) => slot(`control:${c.key}`, {
		label: c.label, hint, value: c.value, hidden: c.secret && !c.revealed, area, type, rev: c.rev,
		typed: (text) => op({ text }), picked: () => { if (!c.live) op("focus"); },
	});
	const concealed = c.secret && !c.revealed && c.filled;
	const concealedHint = concealed ? "•••••••• type to replace" : c.hint;
	const value = concealed ? "••••••••" : c.value;
	const slider = (preview: (value: string) => void) => {
		const [min, max, step] = c.range ?? [0, 100, 1];
		const range = h("input", { type: "range", min: String(min), max: String(max), step: String(step), "aria-label": `${c.label} slider`, tabindex: "-1" });
		range.value = c.value || String(min);
		const meter = h("span", { class: "range-track", "aria-hidden": "true" });
		const draw = () => {
			const filled = max > min ? Math.round((range.valueAsNumber - min) / (max - min) * 10) : 0;
			meter.style.setProperty("--range-fill", `${filled * 10}%`);
		};
		draw();
		// Repainting the sheet mid-drag would replace the native input and interrupt the drag.
		range.addEventListener("input", () => {
			draw();
			preview(range.value);
		});
		range.addEventListener("change", () => op({ set: range.value }));
		range.addEventListener("click", (event) => event.stopPropagation());
		return h("span", { class: "range-meter" }, meter, range);
	};
	switch (c.kind) {
		case "text":
		case "number": {
			const input = field(concealedHint, false);
			const made = inputs.get(`control:${c.key}`) as HTMLInputElement;
			const sized = c.kind === "number" && c.range !== null;
			made.inputMode = sized ? "numeric" : c.kind === "number" ? "decimal" : "text";
			made.toggleAttribute("data-range-value", sized);
			if (sized) made.dataset.wholeValue = made.value;
			const list = c.options.length ? `list-${c.key}` : null;
			if (list) made.setAttribute("list", list);
			else made.removeAttribute("list");
			shown = [swatch(c.swatch), sized ? h("span", { class: "range-field" }, slider((next) => { made.value = made.dataset.wholeValue = next; }), input) : input,
				list && h("datalist", { id: list }, ...c.options.map((value) => h("option", { value })))];
			break;
		}
		case "date":
		case "time":
		case "month":
			// The system's picker takes only what it can read; anything else stays typed text.
			shown = [field(c.hint, false, !c.value || /^\d{4}-\d{2}(-\d{2})?$|^\d{2}:\d{2}(:\d{2})?$/.test(c.value) ? c.kind : undefined)];
			break;
		case "area":
			shown = [field(concealedHint, true)];
			break;
		case "slider": {
			const readout = h("span", { class: "value" }, value || "none");
			shown = [h("span", { class: "range-field" }, slider((next) => { readout.textContent = next; }), readout)];
			break;
		}
		case "toggle":
			role = { role: "switch", "aria-checked": String(c.on), "aria-label": c.label };
			shown = [h("i", { "aria-hidden": "true" }, c.on ? "●" : "○"), h("span", { class: "value" }, c.value)];
			click = () => op({ step: true });
			break;
		case "radio":
			role = { role: "radiogroup", "aria-label": c.label };
			shown = [h("span", { class: "radios" }, ...c.options.map((option) => {
				const chosen = option === c.value;
				const button = h("button", { role: "radio", "aria-checked": String(chosen), tabindex: "-1" }, h("i", { "aria-hidden": "true" }, chosen ? "●" : "○"), option);
				button.addEventListener("click", (e) => { e.stopPropagation(); op({ set: option }); });
				return button;
			}))];
			break;
		case "select":
			role = { role: "combobox", "aria-label": c.label, "aria-expanded": "false" };
			shown = [
				tool("‹", () => op({ step: false }), `Previous ${c.label}`),
				h("span", { class: "value" }, value || "none"),
				tool("›", () => op({ step: true }), `Next ${c.label}`),
			];
			click = () => op("press");
			break;
		case "check": {
			const box = h("button", { class: "box", role: "checkbox", "aria-checked": String(c.on), "aria-label": c.hint ? `Done: ${c.label}` : c.label, tabindex: "-1" }, c.on ? "☒" : "☐");
			box.addEventListener("click", (e) => { e.stopPropagation(); op("check"); });
			// An entry with words of its own, or a choice to mark.
			if (c.hint) return row(h("div", attributes({ class: "f" }), k, box, field(concealedHint, false), tools));
			const el = h("div", attributes({ class: "f choice", tabindex: "-1" }), box, h("span", { class: "value" }, c.label));
			el.addEventListener("click", () => op("check"));
			return row(el);
		}
		case "open":
			shown = [h("span", { class: value ? "value" : "value dim" }, value || c.hint || "none"), h("span", { class: "step", "aria-hidden": "true" }, "›")];
			click = () => op("press");
			break;
		case "file":
			shown = [h("span", { class: "value" }, value)];
			break;
		default:
			shown = [h("span", { class: "value dim" }, value)];
	}
	const el = h("div", attributes({ class: `f ${c.kind}`, tabindex: "-1", ...role }), k, ...shown, tools);
	el.addEventListener("click", (e) => {
		if (isText(e.target)) return;
		if (click) click();
		else if (!c.live) op("focus");
	});
	return c.preview ? row(el, picture(c.preview, c.value)) : row(el);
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

function lockScreen({ title, vault, hint, enter, back, note, bad, deriving, field, hidden, options: picks, reveal, keys }: Lock): Child[] {
	const answer = deriving ? h("p", { class: "line dim", role: "status" }, "Deriving key…")
		: field ? h("div", { class: "line" }, h("span", { class: "gt", "aria-hidden": "true" }, ">"), text("master", "master", hint, hint, "", hidden))
		: h("div", { class: "form" }, h("p", {}, hint), options(hint, picks));
	const goes: [string, string, string][] = [field ? ["unlock", "enter", enter] : ["enter", "enter", enter]];
	if (!field) goes.unshift(["down", "↑/↓", "choose"]);
	if (back) goes.push(["esc", "esc", "back"]);
	return [
		rail(vault ? `${title} · ${vault}` : title),
		reveal && h("p", { class: "secret" }, reveal),
		answer,
		note && h("p", { class: bad ? "problem" : "dim", role: bad ? "alert" : null }, note),
		// What carries on comes before the other ways, one of which deletes.
		keysLine(...goes),
		...keys.map(({ key, label }) => keysLine([key, key, label])),
	];
}

function themeSample(theme: Theme) {
	const palette = importedPalette(theme);
	const builtIn = typeof theme === "string" && theme !== "passcloud" ? palettes[theme] : null;
	const swatches = palette?.colors ?? (builtIn
		? [builtIn.ground, builtIn.ink, builtIn.green, builtIn.blue, builtIn.violet, builtIn.pink, builtIn.amber, builtIn.iron]
			.flatMap(([light, dark]) => [light, dark])
		: ["#201f26", "#ff577d", "#12c78f", "#ffb587", "#4fbefe", "#8b75ff", "#ff60ff", "#ecebf0",
			"#4d4c57", "#b8123c", "#087a57", "#8a5300", "#0068a8", "#5b40ec", "#b3209a", "#f7f6fb"]);
	const sample = h("div", { class: "theme-sample", "aria-hidden": "true" },
		h("div", { class: "theme-swatches" }, ...swatches.map(color => {
			const tile = h("i", {});
			tile.style.backgroundColor = color ?? "";
			return tile;
		})),
		h("div", { class: "theme-prompt" }, "$ ", h("b", {}, "passcloud"), " › vault ▉"));
	sample.style.backgroundColor = palette?.background ?? builtIn?.ground[1] ?? "#201f26";
	sample.style.color = palette?.foreground ?? builtIn?.ink[1] ?? "#ecebf0";
	return sample;
}

function menu(rows: PickRow[], pick: number, none: string) {
	let group = "";
	return h("div", { class: "menu", role: "listbox" }, ...(rows.length ? rows.flatMap((row, at) => {
		const el = h("div", { class: `opt ${row.tone}`, role: "option", id: `line-${at}`, "data-context-folder": row.folderContext ? String(at) : null, "aria-selected": String(at === pick) },
			h("span", {}, row.on !== null && h("i", { "aria-hidden": "true" }, row.on ? "● " : "○ "), dot(row.color), row.label),
			h("span", { class: "side" }, /[⌘⇧⌥⌃]/.test(row.side) ? keyCap(row.side) : row.side),
			// A finding of the dashboard can be dismissed without being opened.
			row.tool !== null && tool(row.tool, () => { send({ do: "point", at }); key("ctrl+d"); }, `${row.tool} ${row.label}`));
		if (row.on !== null) el.setAttribute("aria-checked", String(row.on));
		if (row.icon) el.firstElementChild!.prepend(h("img", { class: "icon-sample", src: iconArt(row.icon), alt: "" }));
		if (row.theme) {
			el.classList.add("theme-card");
			el.append(themeSample(row.theme));
			el.addEventListener("pointermove", (event) => {
				if (event.pointerType === "mouse" && el.getAttribute("aria-selected") !== "true") send({ do: "point", at });
			});
		}
		el.addEventListener("click", () => { send({ do: "point", at }); key("enter"); });
		const head = row.group !== group && row.group && h("div", { class: "group", role: "presentation" }, row.group);
		group = row.group;
		return [head, el];
	}) : [h("p", { class: "none" }, none)]));
}

/** A key hint of a sheet or list as a button, where the key it names is one. */
const KEY_NAMES: Record<string, string> = { "↑/↓": "down", "←/→": "right" };
const shortcut = ({ key, label }: KeyName): [string, string, string] => [KEY_NAMES[key] ?? key, key, label];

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
				rail("Earlier versions"),
				h("div", { class: "form" }, menu(open.rows, open.pick, "Nothing has changed.")),
				keysLine(["down", "↑/↓", "choose"], ["enter", "enter", "copy password"], ["d", "d", "compare"], ["r", "r", open.shown ? "hide" : "show"], ["s", "s", "restore"], ["esc", "esc", "close"]),
			];
		case "pick":
			if (open.context) return [h("h2", { class: "context-title" }, open.title), menu(open.rows, open.pick, "No actions.")];
			return [
				rail(open.title),
				open.note && h("p", { class: "note" }, open.note),
				h("div", { class: "line" }, h("span", { class: "gt", "aria-hidden": "true" }, ">"), text("filter", "filter", `Filter ${open.title}`,
					open.title === "Color theme" ? "Search themes or paste a Gogh URL" : "Type to filter", open.filter, false)),
				menu(open.rows, open.pick, "Nothing matches."),
				keysLine(...open.keys.map(shortcut)),
			];
		case "sheet":
			return [
				rail(open.title),
				open.note && h("p", { class: "dim" }, open.note),
				h("div", { class: "form sheet" }, ...open.controls.map(control)),
				open.problem && h("p", { class: "problem", role: "alert" }, open.problem),
				keysLine(...open.keys.map(shortcut)),
			];
		case "show":
			return [
				rail(open.title),
				h("p", { class: "dim" }, open.note),
				h("div", { class: "form shown" }, open.code ? drawCode(open.code) : largeType(open.characters)),
				keysLine(...open.keys.map(shortcut)),
			];
		case "settings":
			return [
				rail("Settings"),
				h("div", { class: "form menu", role: "group", "aria-label": "Settings" }, ...open.rows.map(({ label, on, value }, at) => {
					const link = value !== null;
					const el = h("div", { class: "opt switch", role: link ? "button" : "switch", id: `setting-${at}`, "aria-checked": link ? null : String(on), "data-live": at === open.pick },
						h("i", { "aria-hidden": "true" }, link ? "›" : on ? "●" : "○"), h("span", {}, label), h("span", { class: "side", "aria-hidden": link ? null : "true" }, link ? value : on ? "on" : "off"));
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
					h("div", { class: "line", id: `form-line-${at}`, "data-live": at === open.at }, h("label", {}, label), h("span", { class: "gt", "aria-hidden": "true" }, ">"),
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
	"ctrl+p": true, "ctrl+o": true, "ctrl+s": true, "ctrl+g": true, "ctrl+l": true, "ctrl+n": true, "ctrl+e": true,
	"shift+enter": true, "alt+p": true, "alt+u": true, "alt+t": true, "alt+o": true, "alt+f": true, "alt+a": true,
};
/** And in a field of a sheet, what removes its line or marks it done. */
const FROM_SHEET: Record<string, true> = { "ctrl+d": true, "ctrl+k": true };
/** What else the lock screen's field hands over: the choices listed under it. */
const FROM_MASTER: Record<string, true> = { "ctrl+e": true, "ctrl+t": true, "ctrl+y": true, "ctrl+d": true, "ctrl+b": true, "ctrl+k": true, "ctrl+o": true };

/** `alt+p` and the other shortcuts for a record. A Mac types symbols with alt, so the key's place is read there. */
function shortcutName(e: KeyboardEvent) {
	if (!e.altKey || e.ctrlKey) return null;
	const letter = (/^[a-z]$/i.test(e.key) ? e.key : e.code.replace(/^Key/, "")).toLowerCase();
	return FROM_FIELDS[`alt+${letter}`] || bound.has(`alt+${letter}`) || pending ? `alt+${letter}` : null;
}

function pressed(e: KeyboardEvent) {
	// Shortcuts with the command key belong to the menu bar or the browser.
	if (e.metaKey || e.isComposing) return;
	if ((e.key === "Enter" || e.key === " ") && e.target instanceof Element && e.target.matches("button, a[href]")) return;
	if (e.target instanceof HTMLInputElement && e.target.type === "range"
		&& /^(Arrow(Left|Right|Up|Down)|Home|End|Page(Up|Down))$/.test(e.key)) return;
	const typed = e.key.length === 1;
	const name = shortcutName(e) ?? (e.key === "Tab" ? (e.shiftKey ? "backtab" : "tab") : e.key === "Enter" && e.shiftKey ? "shift+enter"
		: typed && e.ctrlKey ? `ctrl+${e.key}` : typed ? e.key : NAMED[e.key]);
	// On a Mac, quitting is ⌘Q.
	if (!name || name === "ctrl+c") return;
	const field = isText(e.target) ? e.target : null;
	const master = !!field && field === inputs.get("master");
	// A field of several lines keeps its own line breaks and lines.
	if (field instanceof HTMLTextAreaElement && (name === "enter" || name === "shift+enter" || name === "up" || name === "down")) return;
	const inSheet = !!field?.closest(".sheet");
	// The dashboard dismisses the picked finding with ctrl+d.
	const inPick = name === "ctrl+d" && $("dialog").dataset.kind === "pick";
	// A changed shortcut, or the next key of one that is half typed.
	const shortcut = !master && (bound.has(name) || pending);
	const step = field?.hasAttribute("data-range-value") && !e.shiftKey && !e.altKey && !e.ctrlKey
		&& (name === "left" || name === "right");
	const browse = host.palette && name === "right" && field && field === inputs.get("prompt")
		&& !e.shiftKey && !e.altKey && !e.ctrlKey && field.selectionStart === field.value.length;
	const handed = browse || step || FROM_FIELDS[name] || (master && FROM_MASTER[name]) || (inSheet && FROM_SHEET[name]) || inPick || shortcut;
	if (field && !handed && !(name === "/" && field === inputs.get("prompt") && !field.value)) return;
	// A browser keeps its own shortcuts, such as reload, where the app has none.
	if (typed && e.ctrlKey && !handed && !FROM_MASTER[name]) return;
	e.preventDefault();
	if (master) {
		if (name === "enter" || name === "shift+enter") return unlock();
		if (name === "esc") field.value = "";
		else if (!name.startsWith("ctrl+")) return;
	}
	key(name);
}

// ── Block cursor ────────────────────────────────────────────────────────────────────────

const caret = h("span", { class: "caret", "aria-hidden": "true" });
function moveCaret() {
	const input = document.activeElement;
	// The system's own pickers and fields of several lines keep their own cursor.
	if (!(input instanceof HTMLInputElement) || !input.parentElement || !/^(text|password)$/.test(input.type)) return caret.remove();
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
	// Pinch zoom is not an on-screen keyboard; don't resize the document under a zoom gesture.
	if (visualViewport && visualViewport.scale !== 1) return;
	const height = visualViewport?.height ?? innerHeight;
	const keyboard = height < innerHeight - 100;
	document.documentElement.style.setProperty("--height", `${height}px`);
	document.body.toggleAttribute("data-keyboard", keyboard);
	document.body.toggleAttribute("data-short", height <= 360);
	positionContext();
	scrollTo(0, 0);
	// Resizing in place doesn't change which row is selected. Bring the focused input back into
	// the scrollable pane rather than letting iOS pan the whole app behind the keyboard.
	const input = document.activeElement;
	if (!keyboard || !isText(input)) return;
	const pane = input.closest(".dialog-body, #item");
	if (pane) {
		const { top, bottom } = input.getBoundingClientRect();
		const bounds = pane.getBoundingClientRect();
		if (top < bounds.top) pane.scrollTop += top - bounds.top;
		else if (bottom > bounds.bottom) pane.scrollTop += Math.min(top - bounds.top, bottom - bounds.bottom);
	}
}
/** Puts the app into the page and shows what the host says. */
export async function start(to: Host) {
	host = to;
	if (!host.palette) document.body.dataset.header = "logo";
	const kept = !host.palette && lastWorn();
	if (kept) wear(kept, host.wear);
	document.body.insertAdjacentHTML("afterbegin", shell);
	logo();
	for (const el of document.querySelectorAll(".hatch")) el.textContent = Array(el.closest(".big") ? 4 : 1).fill(HATCH).join("\n");

	document.addEventListener("keydown", pressed);
	// Buttons and rows act without taking the focus, which Rust decides.
	const native = (e: Event) => e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
	document.addEventListener("mousedown", (e) => {
		// What can be dragged needs the pointer's default to start a drag.
		const drags = e.target instanceof Element && e.target.closest('[draggable="true"]') && !e.target.closest("button");
		if (!native(e) && !drags) e.preventDefault();
	});
	document.addEventListener("contextmenu", (e) => {
		if (native(e) || !(e.target instanceof Element)) return;
		e.preventDefault();
		const folder = e.target.closest<HTMLElement>("[data-context-folder]");
		const row = e.target.closest<HTMLElement>("#list [data-row]");
		const field = e.target.closest<HTMLElement>("#item [data-field-id]");
		const target: ContextTarget | null = folder ? { kind: "folder", at: Number(folder.dataset.contextFolder) }
			: row ? { kind: "row", id: row.dataset.row! }
			: field ? { kind: "field", id: field.dataset.fieldId! }
			: e.target.closest("[data-context-password]") ? { kind: "password" }
			: e.target.closest("#scope")?.querySelector('[data-act="editFolder"]') ? { kind: "activeFolder" }
			: null;
		if (!target) return;
		contextPoint = { x: e.clientX, y: e.clientY };
		send({ do: "context", target });
	});
	$("cover").addEventListener("click", (e) => {
		if (e.target === $("cover") && $("dialog").dataset.kind === "context") key("esc");
	});
	document.querySelector(".prompt")!.addEventListener("click", () => inputs.get("prompt")?.focus());
	matchMedia("(max-width: 46rem)").addEventListener("change", () => send({ do: "look" }));
	for (const type of ["selectionchange", "focusin", "focusout", "input", "keyup", "scroll"]) {
		document.addEventListener(type, () => requestAnimationFrame(moveCaret), true);
	}
	window.addEventListener("resize", fit);
	reducedMotion.addEventListener("change", () => { if (reducedMotion.matches) dialogArrival?.cancel(); });
	visualViewport?.addEventListener("resize", fit);
	visualViewport?.addEventListener("scroll", fit);
	fit();

	await host.onChanged(() => send({ do: "look" }));
	send({ do: "look" });
}
