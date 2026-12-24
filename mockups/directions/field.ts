import { $, LENGTHS, TYPES, TYPE_LABEL, capital, copy, esc, items, mask, normalizeSite, options, recipe, say, valueOf, withType, type Item, type PassType } from "./shared";

const q = $<HTMLInputElement>("#q");
let rows: Item[] = [];
let index = 0;
let shown = false;
let tuning = false;
/** A password for a site that is not saved. Same object while the query stands, so tuning it survives a re-render. */
let made: Item | undefined;

function find() {
	const text = q.value.trim().toLowerCase();
	rows = items.filter((it) => `${it.title} ${it.config.site} ${it.config.login}`.toLowerCase().includes(text));
	const site = normalizeSite(q.value);
	const known = items.some((it) => it.config.site === site);
	if (site.includes(".") && !known) {
		if (made?.config.site !== site) made = { id: "made", title: site, tag: "", changed: "", config: recipe(site) };
		rows.unshift(made);
	} else made = undefined;
	index = 0;
	shown = tuning = false;
	render();
}

function body(it: Item) {
	const r = valueOf(it);
	const { type, length, counter, login } = it.config;
	const lengths = LENGTHS[type]?.options;
	const off = r.ok ? "" : " disabled";
	const tune = it.stored !== undefined
		? `<p class="note">Kept, encrypted, because someone else chose it. Your master password can't make it again.</p>`
		: tuning
			? `<div class="tune"><label class="wide">Login<input name="login" autocomplete="off" autocapitalize="none" spellcheck="false" value="${esc(login)}" /></label>
				<label>Type<select name="type">${options(TYPES, type, (t) => capital(TYPE_LABEL[t as PassType]))}</select></label>
				${lengths ? `<label>Length<select name="length">${options(lengths, length)}</select></label>` : ""}
				<label>Version<input name="counter" type="number" min="1" inputmode="numeric" value="${counter}" /></label></div>
				<p class="note">Any change here makes a different password.</p>`
			: "";
	return `<div class="body"><p class="value secret"${r.ok ? "" : " data-error"}>${esc(r.ok ? (shown ? r.text : mask(r.text)) : r.error)}</p>
		<div class="actions"><button class="primary" data-do="copy"${off}>Copy</button><button data-do="show"${off}>${shown ? "Hide" : "Show"}</button>
		${it === made ? `<button data-do="save">Save</button>` : ""}${it.stored === undefined ? `<button data-do="tune" aria-expanded="${tuning}">Change</button>` : ""}</div>${tune}</div>`;
}

function render(focus?: string) {
	$("#list").innerHTML = rows.length
		? rows.map((it, i) => {
			const open = i === index;
			const title = it === made ? `Make a password for ${it.title}` : it.title;
			return `<li${open ? " data-open" : ""}><button class="row" data-i="${i}" aria-expanded="${open}"><b>${esc(title)}</b>${it.stored === undefined ? `<span>${esc(it.config.login)}</span>` : `<span class="kept">Kept, not made</span>`}</button>${open ? body(it) : ""}</li>`;
		}).join("")
		: `<li><p class="body" style="padding-top:1.375rem">Nothing saved under that name. Type a full site, like example.com, to make a password for it.</p></li>`;
	$("#clear").hidden = !q.value;
	$("#count").textContent = `${items.length} saved accounts`;
	if (focus) document.querySelector<HTMLElement>(focus)?.focus();
}

function copyOpen() {
	const it = rows[index];
	const r = it && valueOf(it);
	if (it && r?.ok) void copy(r.text, `${TYPE_LABEL[it.config.type]} for ${it.title}`);
}

q.addEventListener("input", find);
q.addEventListener("keydown", (e) => {
	if (e.key === "Enter") return copyOpen();
	if (e.key === "Escape") { q.value = ""; return find(); }
	const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
	if (!step || !rows.length) return;
	e.preventDefault();
	index = (index + step + rows.length) % rows.length;
	shown = tuning = false;
	render();
	$("#list li[data-open]").scrollIntoView({ block: "nearest" });
});
$("#clear").addEventListener("click", () => { q.value = ""; find(); q.focus(); });
$("#list").addEventListener("click", (e) => {
	const el = e.target as HTMLElement;
	const row = el.closest<HTMLElement>("[data-i]");
	if (row) {
		index = Number(row.dataset.i);
		shown = tuning = false;
		return render(`[data-i="${index}"]`);
	}
	const action = el.closest<HTMLElement>("[data-do]")?.dataset.do;
	if (action === "copy") copyOpen();
	if (action === "show") { shown = !shown; render('[data-do="show"]'); }
	if (action === "tune") { tuning = !tuning; render('[data-do="tune"]'); }
	if (action === "save" && made) {
		const saved = { ...made, id: made.title };
		items.unshift(saved);
		q.value = "";
		find();
		say(`Saved ${saved.title}.`);
	}
});
$("#list").addEventListener("change", (e) => {
	const t = e.target as HTMLInputElement;
	const it = rows[index];
	if (!it) return;
	if (t.name === "type") it.config = withType(it.config, t.value as PassType);
	if (t.name === "length") it.config.length = Number(t.value);
	if (t.name === "counter") it.config.counter = Math.max(1, Math.trunc(Number(t.value)) || 1);
	if (t.name === "login") it.config.login = t.value;
	render(`[name="${t.name}"]`);
});

find();
