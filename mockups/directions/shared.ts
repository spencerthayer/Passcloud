// Shared by the three design previews. Values come from the real v3 generator with a public demo key.
import { DEFAULT_CONFIG, GenerateError, LENGTHS, TYPES, generate, type PassType, type SiteConfig } from "../../src/core/generate";
import { fingerprint } from "../../src/core/fingerprint";
import { normalizeLogin, normalizeSite } from "../../src/core/site";

export { LENGTHS, TYPES, normalizeSite, type PassType, type SiteConfig };

const DEMO_KEY = new Uint8Array(32).fill(7);
const YEAR = 2026;
export const demoFingerprint = fingerprint(DEMO_KEY);

export interface Item {
	id: string;
	title: string;
	tag: string;
	changed: string;
	config: SiteConfig;
	/** Set only for secrets that cannot be derived. */
	stored?: string;
}

export const recipe = (site: string, login = "", extra: Partial<SiteConfig> = {}): SiteConfig => ({
	...DEFAULT_CONFIG,
	site,
	login,
	...extra,
});

const item = (title: string, tag: string, changed: string, config: SiteConfig, stored?: string): Item => ({
	id: title.toLowerCase().replace(/\W+/g, "-"),
	title,
	tag,
	changed,
	config,
	stored,
});

export const items: Item[] = [
	item("GitHub", "Work", "2026-11-30", recipe("github.com", "spencer")),
	item("Cloudflare", "Work", "2026-10-02", recipe("cloudflare.com", "ops@example.com", { length: 24 })),
	item("Fastmail", "Personal", "2026-08-14", recipe("fastmail.com", "me@example.com", { type: "diceware", length: 6 })),
	item("Chase", "Money", "2026-06-21", recipe("chase.com", "spencer.t", { counter: 3 })),
	item("Debit card", "Money", "2025-12-09", recipe("debit card", "", { type: "pin", length: 4 })),
	item("Figma", "Work", "2026-09-18", recipe("figma.com", "design@example.com")),
	item("Home Wi-Fi", "Home", "2025-03-04", recipe("home wi-fi"), "router-label-example"),
	item("Library card", "Home", "2025-05-27", recipe("library.example", "20418", { type: "pin", length: 6 })),
	item("Netflix", "Home", "2026-02-11", recipe("netflix.com", "family@example.com", { type: "noun" })),
	item("npm", "Work", "2026-07-07", recipe("npmjs.com", "spencer", { length: 32 })),
	item("Phone support", "Money", "2025-10-16", recipe("phone support", "", { type: "phrase" })),
	item("Stripe", "Work", "2026-04-29", recipe("stripe.com", "billing@example.com", { length: 24, counter: 2 })),
];

export type Result = { ok: true; text: string } | { ok: false; error: string };

export function valueOf(it: Item): Result {
	return it.stored === undefined ? derive(it.config) : { ok: true, text: it.stored };
}

export function derive(config: SiteConfig): Result {
	const site = normalizeSite(config.site);
	if (!site) return { ok: false, error: "Enter a site to make a password." };
	try {
		return { ok: true, text: generate(DEMO_KEY, { ...config, site, login: normalizeLogin(config.login) }, YEAR) };
	} catch (e) {
		if (e instanceof GenerateError) return { ok: false, error: e.message };
		throw e;
	}
}

export const TYPE_LABEL: Record<PassType, string> = {
	password: "password",
	pin: "PIN",
	username: "username",
	phrase: "phrase",
	noun: "pronounceable password",
	diceware: "word password",
};

export const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
export const mask = (s: string) => "•".repeat(Math.min(s.length, 16));

const ENTITIES: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
export const esc = (s: string) => s.replace(/[&<>"']/g, (c) => ENTITIES[c]!);

export function $<T extends HTMLElement = HTMLElement>(selector: string, root: ParentNode = document): T {
	const el = root.querySelector<T>(selector);
	if (!el) throw new Error(`Missing ${selector}`);
	return el;
}

let timer = 0;
export function say(message: string) {
	const el = $("#status");
	el.textContent = message;
	el.dataset.on = "";
	clearTimeout(timer);
	timer = window.setTimeout(() => delete el.dataset.on, 2600);
}

export async function copy(text: string, what: string) {
	try {
		await navigator.clipboard.writeText(text);
		say(`Copied the ${what}.`);
	} catch {
		say("This browser blocked copying. Use Show, then copy by hand.");
	}
}

/** Type change resets the length to that type's default, as v3 does. */
export function withType(config: SiteConfig, type: PassType): SiteConfig {
	return { ...config, type, length: LENGTHS[type]?.default ?? config.length };
}

export const options = (values: readonly (string | number)[], selected: string | number, label: (v: string) => string = String) =>
	values.map((v) => `<option value="${v}"${v === selected ? " selected" : ""}>${esc(label(String(v)))}</option>`).join("");
