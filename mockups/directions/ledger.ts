import { $, LENGTHS, TYPES, TYPE_LABEL, capital, copy, derive, esc, items, mask, normalizeSite, options, recipe, say, valueOf, withType, type Item, type PassType } from "./shared";

const picked = new Set<string>();
let open: Item = items[0]!;
let shown = false;

const byId = (id?: string) => items.find((it) => it.id === id);
const next = (it: Item) => ({ ...it.config, counter: it.config.counter + 1 });
const plural = (n: number) => `${n} account${n === 1 ? "" : "s"}`;
const dates = new Intl.DateTimeFormat("en", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });

function makes(it: Item) {
	if (it.stored !== undefined) return "Kept, not made";
	const { type, length } = it.config;
	if (type === "diceware") return `${length} words`;
	if (type === "pin") return `${length}-digit PIN`;
	return type === "password" ? `${length} characters` : capital(TYPE_LABEL[type]);
}

function visible() {
	const q = $<HTMLInputElement>("#find").value.trim().toLowerCase();
	const tag = $<HTMLSelectElement>("#tag").value;
	return items.filter((it) => (!tag || it.tag === tag) && `${it.title} ${it.config.site} ${it.config.login}`.toLowerCase().includes(q));
}

function renderRows() {
	const rows = visible();
	$("#rows").innerHTML = rows.map((it) => `<tr data-id="${it.id}"${it === open ? " data-open" : ""}${picked.has(it.id) ? " data-picked" : ""}>
		<td class="check">${it.stored === undefined ? `<input type="checkbox" aria-label="Select ${esc(it.title)}"${picked.has(it.id) ? " checked" : ""} />` : ""}</td>
		<td><button>${esc(it.title)}</button></td><td>${esc(it.config.login)}</td><td${it.stored === undefined ? "" : ' class="kept"'}>${makes(it)}</td>
		<td class="num">${it.stored === undefined ? it.config.counter : ""}</td><td class="num">${dates.format(new Date(it.changed))}</td></tr>`).join("");
	$("#empty").hidden = rows.length > 0;
	const able = rows.filter((it) => it.stored === undefined);
	const on = able.filter((it) => picked.has(it.id)).length;
	const all = $<HTMLInputElement>("#all");
	all.checked = on > 0 && on === able.length;
	all.indeterminate = on > 0 && on < able.length;
	$("#bulk").hidden = picked.size === 0;
	$("#picked").textContent = `${plural(picked.size)} selected`;
}

function renderDetail(focus?: string) {
	const r = valueOf(open);
	const { type, length, counter, login, site } = open.config;
	const lengths = LENGTHS[type]?.options;
	const settings = open.stored !== undefined
		? `<p class="note">Someone else chose this one, so it is kept, encrypted, in your vault. Your master password can't make it again.</p>`
		: `<dl><div><dt><label for="site">Site</label></dt><dd><input id="site" autocomplete="off" autocapitalize="none" spellcheck="false" value="${esc(site)}" /></dd></div>
			<div><dt><label for="login">Login</label></dt><dd><input id="login" autocomplete="off" autocapitalize="none" spellcheck="false" value="${esc(login)}" /></dd></div>
			<div><dt><label for="type">Type</label></dt><dd><select id="type">${options(TYPES, type, (t) => capital(TYPE_LABEL[t as PassType]))}</select></dd></div>
			${lengths ? `<div><dt><label for="length">Length</label></dt><dd><select id="length">${options(lengths, length)}</select></dd></div>` : ""}
			<div><dt><label for="version">Version</label></dt><dd><input id="version" type="number" min="1" value="${counter}" /></dd></div></dl>
			<p class="note">Changing any of these makes a different password.</p>`;
	$("#detail").innerHTML = `<div><button id="close">All accounts</button><h2>${esc(open.title || "New account")}</h2>
		<p class="value secret">${esc(r.ok ? (shown ? r.text : mask(r.text)) : r.error)}</p>
		<div class="act"><button id="show">${shown ? "Hide" : "Show"}</button><button id="copy" class="primary">Copy</button></div>${settings}</div>`;
	$<HTMLButtonElement>("#show").disabled = $<HTMLButtonElement>("#copy").disabled = !r.ok;
	if (focus) $(focus).focus();
}

$("#tag").innerHTML = `<option value="">All groups</option>${options([...new Set(items.map((it) => it.tag))].sort(), "")}`;
$("#find").addEventListener("input", renderRows);
$("#tag").addEventListener("change", renderRows);
$("#rows").addEventListener("click", (e) => {
	const el = e.target as HTMLElement;
	const it = byId(el.closest<HTMLElement>("tr")?.dataset.id);
	if (!it) return;
	if (el.closest(".check")) {
		if (it.stored !== undefined) return;
		if (!picked.delete(it.id)) picked.add(it.id);
		renderRows();
		return $(`[data-id="${it.id}"] input`).focus();
	}
	open = it;
	shown = false;
	document.body.dataset.detail = "";
	renderRows();
	renderDetail();
	$(`[data-id="${it.id}"] button`).focus({ preventScroll: true });
});
$("#all").addEventListener("change", (e) => {
	for (const it of visible()) {
		if (it.stored !== undefined) continue;
		if ((e.target as HTMLInputElement).checked) picked.add(it.id);
		else picked.delete(it.id);
	}
	renderRows();
});
$("#detail").addEventListener("click", (e) => {
	const id = (e.target as HTMLElement).closest("button")?.id;
	if (id === "close") delete document.body.dataset.detail;
	if (id === "show") { shown = !shown; renderDetail("#show"); }
	if (id === "copy") {
		const r = valueOf(open);
		if (r.ok) void copy(r.text, `${TYPE_LABEL[open.config.type]} for ${open.title}`);
	}
});
$("#detail").addEventListener("change", (e) => {
	const t = e.target as HTMLInputElement;
	if (t.id === "type") open.config = withType(open.config, t.value as PassType);
	if (t.id === "login") open.config.login = t.value;
	if (t.id === "site") {
		open.config.site = normalizeSite(t.value);
		if (!items.includes(open) && open.config.site) {
			open.title = open.config.site;
			items.unshift(open);
		}
	}
	if (t.id === "length") open.config.length = Number(t.value);
	if (t.id === "version") open.config.counter = Math.max(1, Math.trunc(Number(t.value)) || 1);
	renderRows();
	renderDetail(`#${t.id}`);
});

$("#new").addEventListener("click", () => {
	open = { id: `new-${items.length}`, title: "", tag: "", changed: new Date().toISOString().slice(0, 10), config: recipe("") };
	shown = false;
	document.body.dataset.detail = "";
	renderRows();
	renderDetail("#site");
});
$("#clear").addEventListener("click", () => { picked.clear(); renderRows(); });
$("#raise").addEventListener("click", () => {
	const list = items.filter((it) => picked.has(it.id));
	$("#review-title").textContent = `Change ${plural(list.length)}`;
	$("#changes").innerHTML = list.map((it) => `<li><b>${esc(it.title)}</b><span>Version ${it.config.counter} becomes ${it.config.counter + 1}</span><button type="button" data-id="${it.id}">Copy new</button></li>`).join("");
	$<HTMLDialogElement>("#review").returnValue = "";
	$<HTMLDialogElement>("#review").showModal();
});
$("#changes").addEventListener("click", (e) => {
	const button = (e.target as HTMLElement).closest<HTMLElement>("[data-id]");
	const it = byId(button?.dataset.id);
	const r = it && derive(next(it));
	if (!button || !r?.ok) return;
	void navigator.clipboard.writeText(r.text).then(() => (button.textContent = "Copied"), () => (button.textContent = "Blocked"));
});
$("#review").addEventListener("close", () => {
	if ($<HTMLDialogElement>("#review").returnValue !== "ok") return;
	const list = items.filter((it) => picked.has(it.id));
	for (const it of list) {
		it.config = next(it);
		it.changed = new Date().toISOString().slice(0, 10);
	}
	picked.clear();
	renderRows();
	renderDetail();
	say(`Changed ${plural(list.length)}.`);
});

renderRows();
renderDetail();
