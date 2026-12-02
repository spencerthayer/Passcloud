import {
	DEFAULT_CONFIG,
	EMPTY_VAULT,
	GenerateError,
	LENGTHS,
	PWDGEN_SET_SIZE,
	VaultError,
	deriveMasterKey,
	find,
	fingerprint,
	generate,
	merge,
	normalizeSite,
	parseSealed,
	pwdgenCandidates,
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
	noun: "Pronounceable word",
	diceware: "Diceware words",
	pwdgen: "RFC 972 word (PWDGEN)",
};

const POOL_OPTIONS = [
	["unique", "No repeated characters"],
	["alpha", "Letters (a–z, A–Z)"],
	["numeric", "Digits (0–9)"],
	["special", "Symbols (! @ # $ % …)"],
	["extended", "Extended (¡ ¢ £ © ® …)"],
	["avoidAmbiguous", "Avoid look-alikes (_ i I l L 1 | o O 0)"],
] as const;

const TEMPLATE = `
<main class="pc">
	<header class="pc-header">
		<img src="/icons/icon-192.png" alt="" width="40" height="40">
		<h1>Passcloud</h1>
	</header>
	<form id="form" autocomplete="off" novalidate>
		<label class="field">Master password
			<input id="master" type="password" autocomplete="off" spellcheck="false" required>
		</label>
		<p id="fingerprint" class="fingerprint" aria-live="polite"></p>

		<label class="field">Site
			<input id="site" type="text" inputmode="url" list="saved-sites" autocapitalize="off" spellcheck="false" placeholder="github.com">
		</label>
		<datalist id="saved-sites"></datalist>
		<p id="site-hint" class="hint"></p>

		<label class="field"><span>Login <span class="muted">(optional)</span></span>
			<input id="login" type="text" autocapitalize="off" spellcheck="false" placeholder="username or email">
		</label>

		<div class="row">
			<label class="field grow">Type
				<select id="type">${Object.entries(TYPE_LABELS).map(([v, l]) => `<option value="${v}">${l}</option>`).join("")}</select>
			</label>
			<label class="field" id="length-field">Length <select id="length"></select></label>
			<label class="field narrow">Counter <input id="counter" type="number" min="1" step="1" inputmode="numeric"></label>
		</div>

		<fieldset id="choices" class="choices" hidden>
			<legend>RFC 972 offers six words (about 24 bits each: weak). Pick one you can remember:</legend>
			${Array.from({ length: PWDGEN_SET_SIZE }, (_, i) => `<label class="check"><input type="radio" name="choice" value="${i + 1}"> <span class="candidate"></span></label>`).join("")}
		</fieldset>

		<details class="options">
			<summary>Options</summary>
			<fieldset id="pool">
				${POOL_OPTIONS.map(([id, label]) => `<label class="check"><input type="checkbox" id="${id}"> ${label}</label>`).join("")}
			</fieldset>
			<div class="row">
				<label class="check grow"><input type="checkbox" id="yearly"> Change every year</label>
				<label class="field narrow">Year <input id="year" type="number" step="1" inputmode="numeric"></label>
			</div>
		</details>

		<div class="output">
			<input id="password" type="password" readonly aria-label="Generated password" placeholder="Generated password">
			<button type="button" id="reveal">Show</button>
			<button type="button" id="copy" class="primary">Copy</button>
			<button type="button" id="fill" class="primary" hidden>Fill</button>
		</div>
		<p id="status" class="status" role="status"></p>

		<section class="saved" aria-labelledby="saved-title">
			<h2 id="saved-title">Saved sites</h2>
			<p class="hint">Saves this site's settings, never the password, encrypted with your master password.</p>
			<div class="row">
				<button type="button" id="save">Save settings</button>
				<button type="button" id="forget">Remove</button>
			</div>
			<ul id="sites" class="sites"></ul>
			<div class="row">
				<button type="button" id="export">Export backup</button>
				<label class="button">Import backup<input type="file" id="import" accept=".json,application/json" hidden></label>
			</div>
			<button type="button" id="discard" class="danger" hidden>Discard saved sites from another master password</button>
		</section>
	</form>
</main>`;

export function mountApp(root: HTMLElement, host: Host = {}): void {
	root.innerHTML = TEMPLATE;
	const el = <T extends HTMLElement = HTMLInputElement>(id: string) => root.querySelector<T>(`#${id}`)!;
	const master = el("master");
	const site = el("site");
	const login = el("login");
	const type = el<HTMLSelectElement>("type");
	const length = el<HTMLSelectElement>("length");
	const lengthField = el<HTMLLabelElement>("length-field");
	const choices = el<HTMLFieldSetElement>("choices");
	const choiceInputs = [...choices.querySelectorAll<HTMLInputElement>("input")];
	const candidates = [...choices.querySelectorAll<HTMLSpanElement>(".candidate")];
	const counter = el("counter");
	const pool = el<HTMLFieldSetElement>("pool");
	const yearly = el("yearly");
	const year = el("year");
	const output = el("password");
	const reveal = el<HTMLButtonElement>("reveal");
	const fillButton = el<HTMLButtonElement>("fill");
	const status = el<HTMLParagraphElement>("status");
	const fp = el<HTMLParagraphElement>("fingerprint");
	const siteHint = el<HTMLParagraphElement>("site-hint");
	const sitesList = el<HTMLUListElement>("sites");
	const datalist = el<HTMLDataListElement>("saved-sites");
	const discard = el<HTMLButtonElement>("discard");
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
			choice: Number(choiceInputs.find((input) => input.checked)?.value),
			yearly: yearly.checked,
			unique: flags.unique.checked,
			alpha: flags.alpha.checked,
			numeric: flags.numeric.checked,
			avoidAmbiguous: flags.avoidAmbiguous.checked,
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
		for (const input of choiceInputs) input.checked = input.value === String(config.choice);
	}

	/** Rebuilds the length choices for the selected type, keeping `preferred` when it is valid. */
	function syncTypeFields(preferred = Number(length.value)): void {
		const spec = LENGTHS[type.value as PassType];
		lengthField.hidden = !spec;
		pool.disabled = type.value !== "password";
		choices.hidden = type.value !== "pwdgen";
		if (!spec) return;
		const value = spec.options.includes(preferred) ? preferred : spec.default;
		length.replaceChildren(...spec.options.map((n) => new Option(String(n), String(n), false, n === value)));
	}

	function render(): void {
		year.disabled = !yearly.checked;
		const normalized = normalizeSite(site.value);
		siteHint.textContent = normalized && normalized !== site.value.trim() ? `Generating for ${normalized}` : "";
		output.value = "";
		for (const span of candidates) span.textContent = "";
		if (!key) return;
		try {
			const config = readConfig();
			const yearValue = Number(year.value);
			output.value = generate(key, config, yearValue);
			if (config.type === "pwdgen") {
				const words = pwdgenCandidates(key, config, yearValue);
				const shown = output.type === "text";
				candidates.forEach((span, i) => {
					span.textContent = shown ? words[i]! : "••••••••";
				});
			}
			if (status.dataset.kind === "error") say("");
			delete status.dataset.kind;
		} catch (error) {
			if (!(error instanceof GenerateError)) throw error;
			say(error.message);
			status.dataset.kind = "error";
		}
	}

	function renderSites(): void {
		discard.hidden = !locked;
		datalist.replaceChildren(...[...new Set(vault.sites.map((s) => s.site))].map((s) => new Option(s)));
		sitesList.replaceChildren(
			...vault.sites.map((entry) => {
				const button = document.createElement("button");
				button.type = "button";
				button.textContent = entry.login ? `${entry.site} · ${entry.login}` : entry.site;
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
		if (!value) return;
		deriveTimer = window.setTimeout(async () => {
			const derived = await deriveMasterKey(value);
			if (run !== deriveRun) return;
			key = derived;
			fp.textContent = `Fingerprint: ${fingerprint(derived)}`;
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
	for (const input of choiceInputs) input.addEventListener("change", render);
	el<HTMLFormElement>("form").addEventListener("submit", (event) => event.preventDefault());

	reveal.addEventListener("click", () => {
		const hidden = output.type === "password";
		output.type = hidden ? "text" : "password";
		reveal.textContent = hidden ? "Hide" : "Show";
		render();
	});

	el<HTMLButtonElement>("copy").addEventListener("click", async () => {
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
