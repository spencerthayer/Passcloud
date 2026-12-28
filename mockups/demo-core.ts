/**
 * Stand-in values for the design mockups. NOT cryptography and not Passcloud's derivation: a small hash
 * that makes text of the right shape, so a layout can be judged. The real thing is crates/passcloud-core.
 */
export const TYPES = ["password", "pin", "username", "phrase", "noun", "diceware"] as const;
export type PassType = (typeof TYPES)[number];

export const LENGTHS: Partial<Record<PassType, { options: readonly number[]; default: number }>> = {
	password: { options: [8, 12, 16, 24, 32, 64], default: 16 },
	pin: { options: [4, 6, 8], default: 4 },
	diceware: { options: [4, 5, 6, 7, 8], default: 6 },
};

export interface SiteConfig {
	site: string;
	login: string;
	counter: number;
	type: PassType;
	length: number;
	yearly: boolean;
	unique: boolean;
	alpha: boolean;
	numeric: boolean;
	separateLookalikes: boolean;
	special: boolean;
	extended: boolean;
}

export const DEFAULT_CONFIG: Omit<SiteConfig, "site" | "login"> = {
	counter: 1, type: "password", length: 16, yearly: false, unique: true, alpha: true,
	numeric: true, separateLookalikes: true, special: true, extended: false,
};

export class GenerateError extends Error {}

export const normalizeSite = (input: string) =>
	input.trim().toLowerCase().replace(/^[a-z]+:\/\//, "").replace(/^www\./, "").replace(/\/.*$/, "");
export const normalizeLogin = (input: string) => input.trim().toLowerCase();

/** mulberry32 over an FNV-1a hash of the inputs. */
function picker(seed: string) {
	let state = 0x811c9dc5;
	for (const c of seed) state = Math.imul(state ^ c.codePointAt(0)!, 0x01000193);
	return (from: string | readonly string[]) => {
		state = (state + 0x6d2b79f5) | 0;
		let t = Math.imul(state ^ (state >>> 15), 1 | state);
		t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
		return from[((t ^ (t >>> 14)) >>> 0) % from.length]!;
	};
}

const WORDS = ["amber", "basin", "cedar", "delta", "ember", "fable", "grove", "harbor", "iris", "juniper", "kettle", "lantern"];

export function generate(_key: Uint8Array, config: SiteConfig, year: number): string {
	if (!config.site.trim()) throw new GenerateError("Enter a site.");
	const pick = picker(JSON.stringify([config, config.yearly ? year : null]));
	const many = (from: string | readonly string[], count: number) => Array.from({ length: count }, () => pick(from));
	const pool =
		(config.alpha ? "abcdefghjkmnpqrstuvwxyzABCDEFGHJKMNPQRSTUVWXYZ" : "") +
		(config.numeric ? "23456789" : "") +
		(config.special ? "!@#$%^&*-=+?" : "") +
		(config.extended ? "¡¢£¥§©®±µ¿" : "");
	switch (config.type) {
		case "password":
			if (!pool) throw new GenerateError("Enable at least one character set.");
			return many(pool, config.length).join("");
		case "pin":
			return many("0123456789", config.length).join("");
		case "username":
			return many("abcdefghijklmnopqrstuvwxyz", 14).join("");
		case "noun":
			return many(WORDS, 2).map((w) => w[0]!.toUpperCase() + w.slice(1)).join(" ");
		case "phrase":
			return `${many(WORDS, 5).join(" ")}.`;
		case "diceware":
			return many(WORDS, config.length).join(" ");
	}
}

export const fingerprint = (_key: Uint8Array) => "amber lantern";
