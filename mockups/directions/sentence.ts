import { $, LENGTHS, TYPES, TYPE_LABEL, copy, derive, esc, items, mask, options, recipe, say, valueOf, withType, type Item, type PassType, type SiteConfig } from "./shared";

const SETS = [["alpha", "letters"], ["numeric", "digits"], ["special", "symbols"], ["extended", "extended symbols"]] as const;

let current: Item = items[0]!;
let draft: SiteConfig = { ...current.config };
let shown = false;

const isNew = () => !items.includes(current);

function setsText() {
	const on = SETS.filter(([k]) => draft[k]).map(([, label]) => label);
	if (on.length < 2) return on[0] ?? "nothing yet";
	return `${on.slice(0, -1).join(", ")} and ${on.at(-1)}`;
}

function renderList() {
	const q = $<HTMLInputElement>("#find").value.trim().toLowerCase();
	const found = items.filter((it) => `${it.title} ${it.config.site} ${it.config.login}`.toLowerCase().includes(q));
	$("#list").innerHTML = found.length
		? found.map((it) => `<li><button data-id="${it.id}" aria-current="${it === current}">${esc(it.title)}<span>${esc(it.config.login || (it.stored ? "Kept, not made" : `${TYPE_LABEL[it.config.type]} only`))}</span></button></li>`).join("")
		: `<li><p>No account matches. Choose New to make one.</p></li>`;
}

function renderSentence(focus?: string) {
	const form = $("#sentence");
	if (current.stored !== undefined) {
		form.innerHTML = `The password for ${esc(current.title)} is kept, encrypted, because someone else chose it. Your master password can't make it again, so back it up.`;
		return renderValue();
	}
	const { type, length, counter } = draft;
	const lengths = LENGTHS[type]?.options;
	const unit = type === "diceware" ? "words" : type === "pin" ? "digits" : "characters";
	const size = lengths ? ` It has <select name="length" aria-label="Length">${options(lengths, length)}</select> ${unit}` : "";
	const chars = type === "password"
		? `, drawn from <span class="hold"><button type="button" id="sets" aria-expanded="false" aria-controls="menu">${setsText()}</button>.<span class="sets" id="menu" hidden>${SETS.map(([k, label]) => `<label><input type="checkbox" name="${k}"${draft[k] ? " checked" : ""} />${label}</label>`).join("")}</span></span>`
		: "";
	form.innerHTML = `The <select name="type" aria-label="Type">${options(TYPES, type, (t) => TYPE_LABEL[t as PassType])}</select>
		for <span class="hold"><input name="site" aria-label="Site" placeholder="a site" spellcheck="false" autocapitalize="none" value="${esc(draft.site)}" />,</span>
		signed in as <span class="hold"><input name="login" aria-label="Login" placeholder="no one" spellcheck="false" autocapitalize="none" value="${esc(draft.login)}" />.</span>${size}${chars}${size && !chars ? "." : ""}
		This is version <span class="hold"><span class="version"><button type="button" data-step="-1" aria-label="Previous version"${counter === 1 ? " disabled" : ""}>−</button><output>${counter}</output><button type="button" data-step="1" aria-label="Next version">+</button></span>.</span>`;
	if (focus) form.querySelector<HTMLElement>(focus)?.focus();
	renderValue();
}

function renderValue() {
	const r = current.stored !== undefined ? valueOf(current) : derive(draft);
	const el = $("#value");
	el.toggleAttribute("data-error", !r.ok);
	el.textContent = r.ok ? (shown ? r.text : mask(r.text)) : r.error;
	el.toggleAttribute("aria-hidden", r.ok && !shown);
	$<HTMLButtonElement>("#copy").disabled = $<HTMLButtonElement>("#show").disabled = !r.ok;
	$("#show").textContent = shown ? "Hide" : "Show";
	const edited = isNew() ? r.ok : JSON.stringify(draft) !== JSON.stringify(current.config);
	$("#changed").hidden = current.stored !== undefined || !edited;
	$("#changed p").textContent = isNew()
		? "This password already works. Save the recipe if you want to find it again."
		: "You changed the recipe, so this is a different password. Update the site before you save.";
	$("#undo").textContent = isNew() ? "Discard" : "Undo";
}

function toggleSets(on: boolean) {
	const button = document.querySelector("#sets");
	if (!button) return;
	button.setAttribute("aria-expanded", String(on));
	$("#menu").hidden = !on;
}

function open(it: Item) {
	current = it;
	draft = { ...it.config };
	shown = false;
	document.body.dataset.view = "item";
	renderList();
	renderSentence();
}

$("#sentence").addEventListener("submit", (e) => e.preventDefault());
$("#sentence").addEventListener("input", (e) => {
	const t = e.target as HTMLInputElement | HTMLSelectElement;
	if (t.name === "type") {
		draft = withType(draft, t.value as PassType);
		return renderSentence('[name="type"]');
	}
	if (t.name === "length") draft.length = Number(t.value);
	else if (t.name === "site" || t.name === "login") draft[t.name] = t.value;
	else {
		draft[t.name as (typeof SETS)[number][0]] = (t as HTMLInputElement).checked;
		$("#sets").textContent = setsText();
	}
	renderValue();
});
$("#sentence").addEventListener("click", (e) => {
	const button = (e.target as HTMLElement).closest("button");
	if (button?.id === "sets") return toggleSets(button.getAttribute("aria-expanded") === "false");
	const step = button?.dataset.step;
	if (!step) return;
	draft.counter = Math.max(1, draft.counter + Number(step));
	renderSentence(`[data-step="${draft.counter === 1 ? 1 : step}"]`);
});
document.addEventListener("click", (e) => {
	if (!(e.target as HTMLElement).closest("#sets, #menu")) toggleSets(false);
});
document.addEventListener("keydown", (e) => {
	if (e.key === "Escape") toggleSets(false);
});
$("#list").addEventListener("click", (e) => {
	const id = (e.target as HTMLElement).closest<HTMLElement>("[data-id]")?.dataset.id;
	const it = items.find((i) => i.id === id);
	if (it) open(it);
});
$("#find").addEventListener("input", renderList);
$("#back").addEventListener("click", () => (document.body.dataset.view = "list"));
$("#new").addEventListener("click", () => {
	open({ id: `new-${items.length}`, title: "", tag: "", changed: "", config: recipe("") });
	$<HTMLInputElement>('[name="site"]').focus();
});
$("#show").addEventListener("click", () => { shown = !shown; renderValue(); });
$("#copy").addEventListener("click", () => {
	const r = current.stored !== undefined ? valueOf(current) : derive(draft);
	if (r.ok) void copy(r.text, TYPE_LABEL[draft.type]);
});
$("#undo").addEventListener("click", () => open(isNew() ? items[0]! : current));
$("#save").addEventListener("click", () => {
	if (isNew()) {
		current.title = draft.site;
		items.unshift(current);
	}
	current.config = { ...draft };
	renderList();
	renderValue();
	say(`Saved the recipe for ${current.title}.`);
});

renderList();
renderSentence();
