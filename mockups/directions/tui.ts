import { $, LENGTHS, TYPES, TYPE_LABEL, demoFingerprint, derive, esc, items, mask, normalizeSite, recipe, withType, type Item, type SiteConfig } from "./shared";

// ── Wordmark: 4×5 pixel letters, one pixel per cell across and half a cell down ─────────
const GLYPHS: Record<string, string> = {
	P: "1111 1001 1111 1000 1000", A: "1111 1001 1111 1001 1001", S: "1111 1000 1111 0001 1111", C: "1111 1000 1000 1000 1111",
	L: "1000 1000 1000 1000 1111", O: "1111 1001 1001 1001 1111", U: "1001 1001 1001 1001 1111", D: "1110 1001 1001 1001 1110",
};
const logo = $("#logo") as unknown as SVGSVGElement;
logo.setAttribute("viewBox", "0 0 44 5");
logo.setAttribute("preserveAspectRatio", "none");
logo.setAttribute("shape-rendering", "crispEdges");
logo.innerHTML = [..."PASSCLOUD"].flatMap((letter, n) => GLYPHS[letter]!.split(" ").flatMap((line, y) => [...line].flatMap((on, i) => {
	const x = n * 5 + i;
	return on === "1" ? `<rect x="${x}" y="${y}" width="1" height="1" style="fill:color-mix(in oklab, var(--select) ${Math.round((x / 43) * 100)}%, var(--pink))"/>` : [];
}))).join("");
for (const el of document.querySelectorAll(".hatch")) el.textContent = Array(el.closest(".big") ? 4 : 1).fill("╱".repeat(260)).join("\n");

// ── State ───────────────────────────────────────────────────────────────────────────────
type Field = "login" | "type" | "length" | "counter" | "alpha" | "numeric" | "special" | "extended";
const LABEL: Record<Field, string> = { login: "login", type: "type", length: "length", counter: "version", alpha: "letters", numeric: "digits", special: "symbols", extended: "extended" };

const q = $<HTMLInputElement>("#q");
/** Unsaved recipe edits, by item. Leaving an account keeps its edit. */
const drafts = new Map<string, SiteConfig>();
let rows: Item[] = [];
let made: Item | undefined;
let open: Item | undefined = items[0];
let field: Field = "login";
let shown = false;
let allHints = false;

const configOf = (it: Item) => drafts.get(it.id) ?? it.config;
const resultOf = (it: Item, config = configOf(it)) => (it.stored === undefined ? derive(config) : { ok: true as const, text: it.stored });
const wide = matchMedia("(min-width: 46.01rem)");

function fieldsOf(config: SiteConfig): Field[] {
	return ["login", "type", ...(LENGTHS[config.type] ? ["length" as const] : []), "counter", ...(config.type === "password" ? (["alpha", "numeric", "special", "extended"] as const) : [])];
}

function show(config: SiteConfig, f: Field): string {
	const v = config[f];
	if (typeof v === "boolean") return v ? "on" : "off";
	return f === "type" ? TYPE_LABEL[config.type] : String(v) || "none";
}

function edit(patch: SiteConfig) {
	if (!open) return;
	if (open === made) open.config = patch;
	else if (JSON.stringify(patch) === JSON.stringify(open.config)) drafts.delete(open.id);
	else drafts.set(open.id, patch);
}

function step(f: Field, by: number) {
	if (!open) return;
	const config = { ...configOf(open) };
	if (f === "login") return;
	if (f === "type") {
		edit(withType(config, TYPES[(TYPES.indexOf(config.type) + by + TYPES.length) % TYPES.length]!));
	} else if (f === "length") {
		const all = LENGTHS[config.type]!.options;
		config.length = all[(all.indexOf(config.length) + by + all.length) % all.length]!;
		edit(config);
	} else if (f === "counter") {
		config.counter = Math.max(1, config.counter + by);
		edit(config);
	} else {
		config[f] = !config[f];
		edit(config);
	}
	renderItem();
	renderList();
	focusField(f);
}

// ── Render ──────────────────────────────────────────────────────────────────────────────
function find() {
	const text = q.value.trim().toLowerCase();
	const site = normalizeSite(q.value);
	const hits = items.filter((it) => `${it.title} ${it.config.site} ${it.config.login}`.toLowerCase().includes(text));
	rows = [...new Set(items.map((it) => it.tag))].flatMap((tag) => hits.filter((it) => it.tag === tag));
	if (site.includes(".") && !items.some((it) => it.config.site === site)) {
		if (made?.config.site !== site) made = { id: "made", title: site, tag: "Not saved", changed: "", config: recipe(site) };
		rows.unshift(made);
	} else made = undefined;
	if (!open || !rows.includes(open) || text) select(rows[0]);
	else render();
}

function select(it: Item | undefined) {
	open = it;
	shown = false;
	field = "login";
	render();
	document.querySelector('#list [aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
}

function renderList() {
	let tag: string | undefined;
	$("#list").innerHTML = rows.map((it) => {
		const head = it.tag === tag ? "" : `<div class="group" role="presentation">${esc((tag = it.tag))}</div>`;
		const side = drafts.has(it.id) ? `<span class="edited">edited</span>` : it.stored !== undefined ? `<span class="kept">kept</span>` : `<span>${esc(it.config.login)}</span>`;
		return `${head}<div class="opt" role="option" id="opt-${it.id}" data-id="${it.id}" aria-selected="${it === open}">${esc(it.title)}${side}</div>`;
	}).join("") || `<p class="none">No account matches. Type a full site, like example.com, to make a password for it.</p>`;
	if (open) $("#list").setAttribute("aria-activedescendant", `opt-${open.id}`);
	else $("#list").removeAttribute("aria-activedescendant");
}

const paint = (text: string) => [...text].map((c) => `<span class="${/\d/.test(c) ? "d" : /[\p{L}\s]/u.test(c) ? "" : "s"}">${esc(c)}</span>`).join("");

function renderValue() {
	if (!open) return;
	const r = resultOf(open);
	$("#value").innerHTML = !r.ok ? `<span class="err">${esc(r.error)}</span>` : shown ? paint(r.text) : `<span aria-label="Password, hidden">${mask(r.text)}</span>`;
	const draft = drafts.get(open.id);
	$("#diff").hidden = !draft;
	if (!draft) return;
	const saved = open.config;
	const changed = [...new Set([...fieldsOf(saved), ...fieldsOf(draft)])].filter((f) => show(saved, f) !== show(draft, f) || fieldsOf(saved).includes(f) !== fieldsOf(draft).includes(f));
	const lines = (config: SiteConfig, sign: string, cls: string) => {
		const has = fieldsOf(config);
		const secret = resultOf(open!, config);
		return changed.filter((f) => has.includes(f)).map((f) => `<p class="${cls}">${sign} ${LABEL[f].padEnd(9)}${esc(show(config, f))}</p>`).join("")
			+ (shown && secret.ok ? `<p class="${cls}">${sign} ${"password".padEnd(9)}${esc(secret.text)}</p>` : "");
	};
	$("#diff").innerHTML = `${lines(saved, "-", "del")}${lines(draft, "+", "add")}<p class="note">This makes a different password. Change it on the site, then save.</p>`;
}

function renderItem() {
	$("#item").hidden = !open;
	if (!open) return;
	const config = configOf(open);
	$("#title").textContent = open.title;
	$("#origin").textContent = open.stored !== undefined ? "Kept in the vault, encrypted. Back it up." : open === made ? "Made just now, not saved." : `Made for ${config.site}, never stored.`;
	$("#fields").innerHTML = open.stored !== undefined ? "" : fieldsOf(config).map((f) => {
		const tab = f === field ? 0 : -1;
		if (f === "login") return `<label class="f"><span class="k">login</span><span class="in"><input data-f="login" tabindex="${tab}" value="${esc(config.login)}" placeholder="none" autocomplete="off" autocapitalize="none" spellcheck="false" /></span></label>`;
		const v = config[f];
		if (typeof v === "boolean") return `<div class="f" role="switch" tabindex="${tab}" data-f="${f}" aria-checked="${v}"><span class="k">${LABEL[f]}</span><i aria-hidden="true">${v ? "●" : "○"}</i>${show(config, f)}</div>`;
		const now = f === "type" ? TYPES.indexOf(config.type) : v;
		return `<div class="f" role="spinbutton" tabindex="${tab}" data-f="${f}" aria-label="${LABEL[f]}" aria-valuenow="${now}" aria-valuetext="${show(config, f)}"><span class="k">${LABEL[f]}</span><span data-step="-1">‹</span>${show(config, f)}<span data-step="1">›</span></div>`;
	}).join("");
	renderValue();
	renderHints();
}

type Hint = [key: string, label: string, action: keyof typeof actions];
function renderHints() {
	const inPrompt = document.activeElement === q;
	const phone = !wide.matches;
	const touch = matchMedia("(pointer: coarse)").matches;
	const hints: Hint[] = [];
	if (phone && document.body.dataset.view === "item") hints.push(["esc", "back", "back"]);
	if (open && !(phone && touch && document.body.dataset.view === "list")) {
		hints.push([inPrompt ? "enter" : "c", "copy", "copy"], [inPrompt ? "ctrl+o" : "r", shown ? "hide" : "show", "reveal"]);
		if (open === made) hints.push(["ctrl+s", "save", "save"]);
		if (drafts.has(open.id)) hints.push(["ctrl+s", "save", "save"], ["o", "copy old", "old"], ["u", "undo", "undo"]);
	}
	if (!phone && !touch) hints.push(["tab", "change focus", "focus"]);
	hints.push(["ctrl+p", "commands", "commands"]);
	if (allHints) hints.push(["↑/↓", "choose", "focus"], ["←/→", "change a setting", "focus"], ["v", "new version", "version"], ["esc", "clear", "back"]);
	if (!phone && !touch) hints.push(["ctrl+g", allHints ? "less" : "more", "help"]);
	$("#hints").innerHTML = hints.map(([key, label, action]) => `<button data-do="${action}"><kbd>${key}</kbd> ${label}</button>`).join("");
}

function render() {
	renderList();
	renderItem();
	renderHints();
}

// ── Actions ─────────────────────────────────────────────────────────────────────────────
let timer = 0;
function status(message: string, bad = false) {
	const el = $("#status");
	el.innerHTML = `<b>${bad ? "ERROR" : "OKAY!"}</b><span>${esc(message)}</span>`;
	el.toggleAttribute("data-bad", bad);
	el.dataset.on = "";
	clearTimeout(timer);
	timer = window.setTimeout(() => delete el.dataset.on, 2600);
}

async function copy(config?: SiteConfig) {
	if (!open) return;
	const { title } = open;
	const r = resultOf(open, config);
	if (!r.ok) return status(r.error, true);
	try {
		await navigator.clipboard.writeText(r.text);
		status(`Copied ${config ? "the old password" : "the password"} for ${title}`);
	} catch {
		status("This browser blocked copying. Show it, then copy by hand.", true);
	}
}

function focusField(f: Field = field) {
	field = f;
	for (const el of document.querySelectorAll<HTMLElement>("#fields [data-f]")) el.tabIndex = el.dataset.f === f ? 0 : -1;
	document.querySelector<HTMLElement>(`#fields [data-f="${f}"]`)?.focus();
}

const actions = {
	copy: () => void copy(),
	old: () => open && drafts.has(open.id) && void copy(open.config),
	reveal() { shown = !shown; renderValue(); renderHints(); },
	version: () => open?.stored === undefined && step("counter", 1),
	undo() {
		if (!open || !drafts.delete(open.id)) return;
		render();
		status(`Put back the saved recipe for ${open.title}`);
	},
	save() {
		if (!open) return;
		const draft = drafts.get(open.id);
		if (open === made) {
			open = { ...made, id: made.title, tag: "Personal" };
			items.push(open);
			q.value = "";
			find();
		} else if (draft) {
			open.config = draft;
			drafts.delete(open.id);
			render();
		} else return;
		renderMeta();
		status(`Saved the recipe for ${open.title}`);
	},
	focus() {
		if (document.activeElement === q) $("#list").focus();
		else if (document.activeElement === $("#list") && open?.stored === undefined) focusField();
		else q.focus();
	},
	back() {
		if (!wide.matches && document.body.dataset.view === "item") {
			document.body.dataset.view = "list";
			return renderHints();
		}
		q.value = "";
		find();
		q.focus();
	},
	help() { allHints = !allHints; renderHints(); },
	commands() { filter.value = ""; pick = 0; renderMenu(); $<HTMLDialogElement>("#commands").showModal(); filter.focus(); },
	lock() {
		drafts.clear();
		q.value = "";
		document.body.dataset.locked = "";
		$<HTMLInputElement>("#master").value = "";
		select(items[0]);
		$<HTMLDialogElement>("#lock").showModal();
	},
};

// ── Commands dialog ─────────────────────────────────────────────────────────────────────
const COMMANDS: [label: string, key: string, action: keyof typeof actions][] = [
	["Copy password", "c", "copy"], ["Show or hide password", "ctrl+o", "reveal"], ["New version", "v", "version"], ["Save recipe", "ctrl+s", "save"],
	["Undo recipe change", "u", "undo"], ["Clear search", "esc", "back"], ["Toggle help", "ctrl+g", "help"], ["Lock", "ctrl+l", "lock"],
];
const filter = $<HTMLInputElement>("#filter");
let pick = 0;
let menu = COMMANDS;

function renderMenu() {
	menu = COMMANDS.filter(([label]) => label.toLowerCase().includes(filter.value.trim().toLowerCase()));
	pick = Math.min(pick, Math.max(0, menu.length - 1));
	$("#menu").innerHTML = menu.map(([label, key], i) => `<div class="opt" role="option" data-i="${i}" aria-selected="${i === pick}">${label}<span>${key}</span></div>`).join("") || `<p class="none">No command matches.</p>`;
	document.querySelector('#menu [aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
}
function run(i: number) {
	const action = menu[i]?.[2];
	if (!action) return;
	$<HTMLDialogElement>("#commands").close();
	actions[action]();
}
filter.addEventListener("input", () => { pick = 0; renderMenu(); });
filter.addEventListener("keydown", (e) => {
	if (e.key === "Enter") { e.preventDefault(); return run(pick); }
	const by = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
	if (!by || !menu.length) return;
	e.preventDefault();
	pick = (pick + by + menu.length) % menu.length;
	renderMenu();
});
$("#commands").addEventListener("click", (e) => {
	const el = e.target as HTMLElement;
	const row = el.closest<HTMLElement>("[data-i]");
	if (row) run(Number(row.dataset.i));
	if (el.closest("[data-close]") || el.id === "commands") $<HTMLDialogElement>("#commands").close();
});

// ── Lock ────────────────────────────────────────────────────────────────────────────────
$("#lock").addEventListener("cancel", (e) => e.preventDefault());
$("#lock form").addEventListener("submit", (e) => {
	if (!$<HTMLInputElement>("#master").value) e.preventDefault();
});
$("#lock").addEventListener("close", () => {
	$<HTMLInputElement>("#master").value = "";
	delete document.body.dataset.locked;
	document.body.dataset.view = "list";
	find();
	q.focus();
	status(`Unlocked. Your fingerprint is ${demoFingerprint}`);
});

// ── Keys and pointer ────────────────────────────────────────────────────────────────────
const CTRL: Record<string, keyof typeof actions> = { p: "commands", o: "reveal", s: "save", g: "help", l: "lock" };
const PLAIN: Record<string, keyof typeof actions> = { c: "copy", r: "reveal", v: "version", o: "old", u: "undo", "/": "commands" };

document.addEventListener("keydown", (e) => {
	if (document.querySelector("dialog[open]")) return;
	const inText = e.target instanceof HTMLInputElement;
	const action = e.ctrlKey && !e.metaKey && !e.altKey ? CTRL[e.key] : e.key === "Escape" ? "back" : inText || e.metaKey || e.ctrlKey || e.altKey ? undefined : PLAIN[e.key];
	if (action) { e.preventDefault(); return actions[action](); }
	if (e.key === "/" && e.target === q && !q.value) { e.preventDefault(); return actions.commands(); }
	if (e.key === "Tab" && !e.shiftKey && e.target === q && wide.matches) { e.preventDefault(); return $("#list").focus(); }

	const by = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
	const f = (e.target as HTMLElement).dataset.f as Field | undefined;
	if (f && open) {
		const all = fieldsOf(configOf(open));
		if (by) { e.preventDefault(); return focusField(all[(all.indexOf(f) + by + all.length) % all.length]); }
		if (f === "login") return;
		const change = e.key === "ArrowLeft" ? -1 : ["ArrowRight", "Enter", " "].includes(e.key) ? 1 : 0;
		if (change) { e.preventDefault(); step(f, change); }
		return;
	}
	if (e.target !== q && e.target !== $("#list")) return;
	if (by && rows.length) {
		e.preventDefault();
		select(rows[(rows.indexOf(open!) + by + rows.length) % rows.length]);
	}
	if (e.key === "Enter") { e.preventDefault(); void copy(); }
});

q.addEventListener("input", find);
$("#list").addEventListener("click", (e) => {
	const id = (e.target as HTMLElement).closest<HTMLElement>("[data-id]")?.dataset.id;
	const it = rows.find((row) => row.id === id);
	if (!it) return;
	document.body.dataset.view = "item";
	select(it);
});
$("#fields").addEventListener("input", (e) => {
	if (!open) return;
	edit({ ...configOf(open), login: (e.target as HTMLInputElement).value });
	renderValue();
	renderList();
	renderHints();
});
$("#fields").addEventListener("click", (e) => {
	const el = e.target as HTMLElement;
	const f = el.closest<HTMLElement>("[data-f]")?.dataset.f as Field | undefined;
	if (!f || f === "login") return;
	step(f, Number(el.closest<HTMLElement>("[data-step]")?.dataset.step ?? 1));
});
$("#hints").addEventListener("click", (e) => {
	const action = (e.target as HTMLElement).closest<HTMLElement>("[data-do]")?.dataset.do as keyof typeof actions | undefined;
	if (action) actions[action]();
});
// Keep focus where it was, so a click on "tab" or "copy" acts on the pane in use.
$("#hints").addEventListener("mousedown", (e) => e.preventDefault());
document.addEventListener("focusin", renderHints);
function fitPrompt() {
	q.placeholder = wide.matches ? "Find an account, or type any site" : "Find or type any site";
	renderHints();
}
wide.addEventListener("change", fitPrompt);

// ── Block cursor ────────────────────────────────────────────────────────────────────────
const caret = document.createElement("span");
caret.className = "caret";
caret.ariaHidden = "true";
function moveCaret() {
	const input = document.activeElement;
	if (!(input instanceof HTMLInputElement) || !input.parentElement?.matches(".in")) return caret.remove();
	const at = input.selectionEnd ?? 0;
	const text = input.type === "password" ? "" : input.value || input.placeholder;
	caret.textContent = (input.value ? text[at] : text[0]) ?? "";
	caret.style.left = `calc(${input.value ? at : 0}ch - ${input.scrollLeft}px)`;
	if (caret.parentElement !== input.parentElement) input.parentElement.append(caret);
}
for (const type of ["selectionchange", "focusin", "focusout", "input", "keyup", "scroll"]) document.addEventListener(type, () => requestAnimationFrame(moveCaret), true);

function renderMeta() {
	const kept = items.filter((it) => it.stored !== undefined).length;
	$("#meta").innerHTML = `<span>~/personal</span><span><i>◆</i> <b>${demoFingerprint}</b></span><span>${items.length - kept} made, ${kept} kept</span>`;
}
renderMeta();
find();
fitPrompt();
if (matchMedia("(pointer: fine)").matches) q.focus();
