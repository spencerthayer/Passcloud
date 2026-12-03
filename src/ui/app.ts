import {
	DEFAULT_CONFIG,
	EMPTY_VAULT,
	GenerateError,
	LENGTHS,
	VaultError,
	deriveMasterKey,
	find,
	fingerprint,
	generate,
	merge,
	normalizeSite,
	parseSealed,
	remove,
	seal,
	unseal,
	upsert,
	type PassType,
	type SiteConfig,
	type Vault,
} from "../core";
import "./styles.css";

/** What the embedding surface (PWA page or extension popup) provides. */
export interface Host {
	/** Prefilled site, e.g. the active tab's URL. */
	site?: string;
	/** Puts the password into the current page. */
	fill?: (password: string) => Promise<void>;
}

const STORAGE_KEY = "passcloud.vault";
const DERIVE_DELAY_MS = 400;
const CLIPBOARD_CLEAR_MS = 30_000;

const TYPE_LABELS: Record<PassType, string> = {
	password: "Password",
	pin: "PIN",
	username: "Username",
	phrase: "Phrase",
	noun: "Pronounceable",
	diceware: "Diceware words",
};

const POOL_OPTIONS = [
	["unique", "No repeated characters"],
	["alpha", "Letters (a–z, A–Z)"],
	["numeric", "Digits (0–9)"],
	["special", "Symbols (! @ # $ % …)"],
	["extended", "Extended (¡ ¢ £ © ® …)"],
	["separateLookalikes", "Keep look-alikes apart (_ i I l L 1 | o O 0)"],
] as const;

const TEMPLATE = `
<div class="shell">
	<header class="bar">
		<h1 class="brand">
			<svg class="mark" viewBox="0 0 32 32" aria-hidden="true">
				<path class="mark__shackle" d="M11.5 15V10.5a4.5 4.5 0 0 1 9 0V15"/>
				<path class="mark__body" d="M9 27h14.5a5 5 0 0 0 .9-9.92A7 7 0 0 0 10.9 15.4 5.8 5.8 0 0 0 9 27z"/>
				<path class="mark__hole" d="M16 18.5a2 2 0 0 1 1 3.73V24.5h-2v-2.27a2 2 0 0 1 1-3.73z"/>
			</svg>
			Passcloud
		</h1>
	</header>

	<main class="app" id="main">
		<form id="form" class="controls" autocomplete="off" novalidate>
			<label class="field">
				<span class="label">Master password</span>
				<input id="master" class="input" type="password" autocomplete="off" spellcheck="false" required>
			</label>
			<p class="fingerprint" aria-live="polite">
				<button type="button" id="fingerprint" class="fingerprint__words" aria-describedby="fingerprint-tip" hidden></button>
				<span id="fingerprint-tip" class="tip" role="tooltip">Your fingerprint: two words made from your master password. They're the same every time you type it correctly, so if they look different, you mistyped it. Click to copy.</span>
			</p>

			<div class="pair">
				<div class="field">
					<label class="field">
						<span class="label">Site</span>
						<input id="site" class="input" type="text" inputmode="url" list="saved-sites" autocapitalize="off" spellcheck="false" placeholder="github.com">
					</label>
					<p id="site-hint" class="hint"></p>
				</div>
				<label class="field">
					<span class="label">Login <span class="label__note">(optional)</span></span>
					<input id="login" class="input" type="text" autocapitalize="off" spellcheck="false" placeholder="username or email">
				</label>
			</div>
			<datalist id="saved-sites"></datalist>

			<div class="trio">
				<label class="field">
					<span class="label">Type</span>
					<select id="type" class="select">${Object.entries(TYPE_LABELS).map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>
				</label>
				<label class="field" id="length-field">
					<span class="label">Length</span>
					<select id="length" class="select"></select>
				</label>
				<label class="field">
					<span class="label">Counter</span>
					<input id="counter" class="input input--measure" type="number" min="1" step="1" inputmode="numeric">
				</label>
			</div>

			<details class="options">
				<summary>Options</summary>
				<fieldset id="pool" class="pool">
					<legend class="visually-hidden">Characters</legend>
					${POOL_OPTIONS.map(([id, label]) => `<label class="check"><input type="checkbox" id="${id}"> ${label}</label>`).join("")}
				</fieldset>
				<div class="yearly">
					<label class="check"><input type="checkbox" id="yearly"> Change every year</label>
					<label class="field">
						<span class="label">Year</span>
						<input id="year" class="input input--measure" type="number" step="1" inputmode="numeric">
					</label>
				</div>
			</details>
		</form>

		<aside class="side" aria-label="Password and saved sites">
			<section class="readout ticks" aria-label="Generated password">
				<label class="label" for="password">Password</label>
				<input id="password" class="input readout__value" type="password" form="form" readonly placeholder="Generated password">
				<div class="readout__actions">
					<button type="button" form="form" id="reveal" class="btn">Show</button>
					<button type="button" form="form" id="copy" class="btn btn--primary">Copy</button>
					<button type="button" form="form" id="fill" class="btn btn--primary" hidden>Fill</button>
				</div>
				<p id="status" class="status" role="status"></p>
			</section>

			<section class="saved" aria-labelledby="saved-title">
				<h2 id="saved-title">Saved sites</h2>
				<p class="hint">Saves this site's settings, never the password, encrypted with your master password.</p>
				<ul id="sites" class="sites"></ul>
				<p id="sites-empty" class="empty"></p>
				<div class="actions">
					<button type="button" form="form" id="save" class="btn">Save settings</button>
					<button type="button" form="form" id="forget" class="btn">Remove</button>
				</div>
				<div class="actions">
					<button type="button" form="form" id="export" class="btn">Export backup</button>
					<label class="btn">Import backup<input type="file" form="form" id="import" class="visually-hidden" accept=".json,application/json"></label>
				</div>
				<button type="button" form="form" id="discard" class="btn btn--danger" hidden>Discard locked sites</button>
			</section>
		</aside>
	</main>
</div>`;

export function mountApp(root: HTMLElement, host: Host = {}): void {
	root.innerHTML = TEMPLATE;
	const el = <T extends HTMLElement = HTMLInputElement>(id: string) => root.querySelector<T>(`#${id}`)!;
	const master = el("master");
	const site = el("site");
	const login = el("login");
	const type = el<HTMLSelectElement>("type");
	const length = el<HTMLSelectElement>("length");
	const lengthField = el<HTMLLabelElement>("length-field");
	const counter = el("counter");
	const pool = el<HTMLFieldSetElement>("pool");
	const yearly = el("yearly");
	const year = el("year");
	const output = el("password");
	const reveal = el<HTMLButtonElement>("reveal");
	const fillButton = el<HTMLButtonElement>("fill");
	const copyButton = el<HTMLButtonElement>("copy");
	const status = el<HTMLParagraphElement>("status");
	const fp = el<HTMLButtonElement>("fingerprint");
	const siteHint = el<HTMLParagraphElement>("site-hint");
	const sitesList = el<HTMLUListElement>("sites");
	const datalist = el<HTMLDataListElement>("saved-sites");
	const discard = el<HTMLButtonElement>("discard");
	const sitesEmpty = el<HTMLParagraphElement>("sites-empty");
	const flags = Object.fromEntries(POOL_OPTIONS.map(([id]) => [id, el(id)])) as Record<(typeof POOL_OPTIONS)[number][0], HTMLInputElement>;

	let key: Uint8Array | null = null;
	let vault: Vault = EMPTY_VAULT;
	/** A stored vault exists that this master key cannot open; never overwrite it implicitly. */
	let locked = false;
	let deriveRun = 0;
	let deriveTimer: number | undefined;
	let clipboardTimer: number | undefined;
	let clipboardPending = false;

	const say = (message: string) => {
		status.textContent = message;
	};

	function readConfig(): SiteConfig {
		return {
			site: site.value,
			login: login.value,
			counter: Number(counter.value),
			type: type.value as PassType,
			length: Number(length.value),
			yearly: yearly.checked,
			unique: flags.unique.checked,
			alpha: flags.alpha.checked,
			numeric: flags.numeric.checked,
			separateLookalikes: flags.separateLookalikes.checked,
			special: flags.special.checked,
			extended: flags.extended.checked,
		};
	}

	function writeConfig(config: SiteConfig): void {
		site.value = config.site;
		login.value = config.login;
		counter.value = String(config.counter);
		type.value = config.type;
		syncTypeFields(config.length);
		yearly.checked = config.yearly;
		for (const [id, input] of Object.entries(flags)) input.checked = config[id as keyof typeof flags];
	}

	/** Rebuilds the length choices for the selected type, keeping `preferred` when it is valid. */
	function syncTypeFields(preferred = Number(length.value)): void {
		const spec = LENGTHS[type.value as PassType];
		lengthField.hidden = !spec;
		pool.disabled = type.value !== "password";
		if (!spec) return;
		const value = spec.options.includes(preferred) ? preferred : spec.default;
		length.replaceChildren(...spec.options.map((n) => new Option(String(n), String(n), false, n === value)));
	}

	function render(): void {
		year.disabled = !yearly.checked;
		const normalized = normalizeSite(site.value);
		siteHint.textContent = normalized && normalized !== site.value.trim() ? `Generating for ${normalized}` : "";
		output.value = "";
		if (key) {
			try {
				output.value = generate(key, readConfig(), Number(year.value));
				if (status.dataset.kind === "error") say("");
				delete status.dataset.kind;
			} catch (error) {
				if (!(error instanceof GenerateError)) throw error;
				say(error.message);
				status.dataset.kind = "error";
			}
		}
		for (const button of [reveal, copyButton, fillButton]) button.disabled = output.value === "";
	}

	function renderSites(): void {
		discard.hidden = !locked;
		datalist.replaceChildren(...[...new Set(vault.sites.map((s) => s.site))].map((s) => new Option(s)));
		sitesEmpty.textContent = !key
			? "Enter your master password to open saved sites."
			: locked
				? "These saved sites belong to another master password."
				: vault.sites.length === 0
					? "No saved sites yet. Fill in a site, then save its settings."
					: "";
		sitesList.replaceChildren(
			...vault.sites.map((entry) => {
				const button = document.createElement("button");
				button.type = "button";
				button.className = "site-row";
				const name = document.createElement("span");
				name.textContent = entry.site;
				button.append(name);
				if (entry.login) {
					const who = document.createElement("span");
					who.className = "site-row__login";
					who.textContent = entry.login;
					button.append(who);
				}
				button.addEventListener("click", () => {
					writeConfig(entry);
					render();
				});
				const item = document.createElement("li");
				item.append(button);
				return item;
			}),
		);
	}

	/** Applies saved settings when the typed site + login match a saved entry. */
	function applySaved(): void {
		const hit = find(vault, site.value, login.value);
		if (hit) writeConfig(hit);
	}

	async function loadVault(masterKey: Uint8Array): Promise<void> {
		const stored = localStorage.getItem(STORAGE_KEY);
		vault = EMPTY_VAULT;
		locked = false;
		if (stored) {
			try {
				vault = await unseal(masterKey, parseSealed(stored));
			} catch (error) {
				if (!(error instanceof VaultError)) throw error;
				locked = true;
				say("Saved sites on this device use a different master password. Check the fingerprint words.");
			}
		}
		renderSites();
	}

	async function persist(next: Vault): Promise<void> {
		localStorage.setItem(STORAGE_KEY, JSON.stringify(await seal(key!, next)));
		vault = next;
		renderSites();
	}

	/** Returns the master key when saved sites can be changed, otherwise explains why not. */
	function writableKey(): Uint8Array | null {
		if (!key) say("Enter your master password first.");
		else if (locked) say("Saved sites on this device use a different master password; discard them first.");
		return key && !locked ? key : null;
	}

	function scheduleDerive(): void {
		key = null;
		vault = EMPTY_VAULT;
		locked = false;
		renderSites();
		render();
		clearTimeout(deriveTimer);
		const run = ++deriveRun;
		const value = master.value;
		fp.textContent = value ? "Deriving key…" : "";
		fp.hidden = !value;
		fp.disabled = true;
		if (!value) return;
		deriveTimer = window.setTimeout(async () => {
			const derived = await deriveMasterKey(value);
			if (run !== deriveRun) return;
			key = derived;
			fp.textContent = fingerprint(derived);
			fp.disabled = false;
			await loadVault(derived);
			if (run !== deriveRun) return;
			applySaved();
			render();
		}, DERIVE_DELAY_MS);
	}

	async function clearClipboard(): Promise<void> {
		try {
			await navigator.clipboard.writeText("");
			clipboardPending = false;
			if (status.dataset.kind === "copied") say("Clipboard cleared.");
		} catch {
			// Browsers refuse clipboard writes while the page is unfocused; retried on the next focus.
		}
	}

	writeConfig({ ...DEFAULT_CONFIG, site: host.site ? normalizeSite(host.site) : "", login: "" });
	year.value = String(new Date().getFullYear());
	fillButton.hidden = !host.fill;
	// One filled primary: in the extension, filling the page is the main action.
	if (host.fill) copyButton.classList.remove("btn--primary");
	renderSites();
	render();
	master.focus();

	master.addEventListener("input", scheduleDerive);
	type.addEventListener("change", () => {
		syncTypeFields();
		render();
	});
	for (const input of [site, login]) {
		input.addEventListener("input", render);
		input.addEventListener("change", () => {
			applySaved();
			render();
		});
	}
	for (const input of [length, counter, yearly, year, ...Object.values(flags)]) input.addEventListener("input", render);
	el<HTMLFormElement>("form").addEventListener("submit", (event) => event.preventDefault());

	fp.addEventListener("click", async () => {
		await navigator.clipboard.writeText(fp.textContent ?? "");
		say("Copied the fingerprint words.");
	});

	reveal.addEventListener("click", () => {
		const hidden = output.type === "password";
		output.type = hidden ? "text" : "password";
		reveal.textContent = hidden ? "Hide" : "Show";
	});

	copyButton.addEventListener("click", async () => {
		if (!output.value) return;
		await navigator.clipboard.writeText(output.value);
		say("Copied. The clipboard clears in 30 seconds while Passcloud stays open.");
		status.dataset.kind = "copied";
		clipboardPending = false;
		clearTimeout(clipboardTimer);
		clipboardTimer = window.setTimeout(() => {
			clipboardPending = true;
			void clearClipboard();
		}, CLIPBOARD_CLEAR_MS);
	});
	window.addEventListener("focus", () => {
		if (clipboardPending) void clearClipboard();
	});

	fillButton.addEventListener("click", async () => {
		if (!output.value || !host.fill) return;
		try {
			await host.fill(output.value);
		} catch (error) {
			say(error instanceof Error ? error.message : String(error));
		}
	});

	el<HTMLButtonElement>("save").addEventListener("click", async () => {
		const k = writableKey();
		if (!k || !output.value) return;
		const config = readConfig();
		await persist(upsert(vault, config));
		say(`Saved settings for ${normalizeSite(config.site)}.`);
	});

	el<HTMLButtonElement>("forget").addEventListener("click", async () => {
		const k = writableKey();
		if (!k) return;
		const config = readConfig();
		if (!find(vault, config.site, config.login)) return say("This site and login are not saved.");
		await persist(remove(vault, config));
		say(`Removed ${normalizeSite(config.site)}.`);
	});

	el<HTMLButtonElement>("export").addEventListener("click", async () => {
		const k = writableKey();
		if (!k) return;
		const blob = new Blob([JSON.stringify(await seal(k, vault), null, 2)], { type: "application/json" });
		const link = document.createElement("a");
		link.href = URL.createObjectURL(blob);
		link.download = `passcloud-backup-${new Date().toISOString().slice(0, 10)}.json`;
		link.click();
		URL.revokeObjectURL(link.href);
		say(`Exported ${vault.sites.length} saved site${vault.sites.length === 1 ? "" : "s"}.`);
	});

	el("import").addEventListener("change", async (event) => {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = "";
		const k = writableKey();
		if (!file || !k) return;
		try {
			const incoming = await unseal(k, parseSealed(await file.text()));
			await persist(merge(vault, incoming));
			say(`Imported ${incoming.sites.length} saved site${incoming.sites.length === 1 ? "" : "s"}.`);
		} catch (error) {
			if (!(error instanceof VaultError)) throw error;
			say(error.message);
		}
	});

	discard.addEventListener("click", () => {
		if (!confirm("Delete the saved sites stored with another master password? This cannot be undone.")) return;
		localStorage.removeItem(STORAGE_KEY);
		locked = false;
		vault = EMPTY_VAULT;
		renderSites();
		say("Discarded. You can save sites with the current master password.");
	});
}
