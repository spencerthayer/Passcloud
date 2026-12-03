import { normalizeLogin, normalizeSite } from "./site";
import { Stream, subkey } from "./stream";
import { WORDS } from "./wordlist";

export const TYPES = ["password", "pin", "username", "phrase", "noun", "diceware"] as const;
export type PassType = (typeof TYPES)[number];

/** Selectable lengths per type (characters, or words for diceware). Types absent here have no length. */
export const LENGTHS: Partial<Record<PassType, { options: readonly number[]; default: number }>> = {
	password: { options: [8, 12, 16, 24, 32, 64], default: 16 },
	pin: { options: [4, 6, 8], default: 4 },
	diceware: { options: [4, 5, 6, 7, 8], default: 6 },
};

/** Everything that determines a site's password except the master key. This is what the vault stores. */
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
	avoidAmbiguous: boolean;
	special: boolean;
	extended: boolean;
}

export const DEFAULT_CONFIG: Omit<SiteConfig, "site" | "login"> = {
	counter: 1,
	type: "password",
	length: 16,
	yearly: false,
	unique: true,
	alpha: true,
	numeric: true,
	avoidAmbiguous: true,
	special: true,
	extended: false,
};

export const CHARSETS = {
	lower: "abcdefghijklmnopqrstuvwxyz",
	upper: "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
	digits: "0123456789",
	special: "!@#$%^&*_-=+`~()[]{};:'\",.<>?/\\|",
	extended: "¡¢£¤¥¦§¨™©®ª°±µ¿×÷",
	ambiguous: "_iIlL1|oO0",
} as const;

/** Pronounceable-word units. Words alternate consonant and vowel units. */
const VOWEL_UNITS = [..."aeiou", "ai", "ea", "ee", "oo", "ou", "io"];
const CONSONANT_UNITS = [..."bcdfghjklmnprstvwz", "ch", "sh", "th", "ph", "st"];
/** Clusters that only sound right before a vowel, so never end a word. */
const ONSET_CLUSTERS = ["br", "cr", "dr", "fr", "gr", "pr", "tr", "bl", "cl", "fl", "pl", "sl"];
/** The "noun" type: two capitalized words joined by one space, this many characters in total. */
const PRONOUNCEABLE_LENGTH = 16;

/** User-correctable input problem (shown in the UI instead of a password). */
export class GenerateError extends Error {}

/**
 * v3 password for one site. `year` only matters when `config.yearly` is set.
 *
 * siteKey = HMAC-SHA256(masterKey, JSON context), context = ["passcloud-v3", type, site, login, counter, year|null, …type params]
 * Output characters are drawn from Stream(siteKey). Only parameters that affect a type are in its context,
 * so e.g. toggling "special" never changes a PIN.
 */
export function generate(masterKey: Uint8Array, config: SiteConfig, year: number = new Date().getFullYear()): string {
	const site = normalizeSite(config.site);
	if (site === "") throw new GenerateError("Enter a site.");
	if (!Number.isInteger(config.counter) || config.counter < 1) throw new GenerateError("Counter must be a whole number ≥ 1.");
	if (config.yearly && !Number.isInteger(year)) throw new GenerateError("Enter a year.");

	const context: unknown[] = ["passcloud-v3", config.type, site, normalizeLogin(config.login), config.counter, config.yearly ? year : null];
	const len = config.length;
	if (LENGTHS[config.type]) {
		if (!Number.isInteger(len) || len < 1) throw new GenerateError("Pick a length.");
		context.push(len);
	}
	if (config.type === "password") {
		context.push(config.unique, config.alpha, config.numeric, config.avoidAmbiguous, config.special, config.extended);
	}

	const s = new Stream(subkey(masterKey, JSON.stringify(context)));
	switch (config.type) {
		case "password":
			return password(s, len, config);
		case "pin":
			return Array.from({ length: len }, () => CHARSETS.digits[s.int(10)]).join("");
		case "username": {
			const head = s.pick([...CHARSETS.lower]);
			const tail = [...CHARSETS.lower, ...CHARSETS.digits];
			return head + Array.from({ length: 11 + s.int(5) }, () => s.pick(tail)).join("");
		}
		case "noun": {
			// One space splits the letters into two words of 5–10 letters; a single 15-letter word is unpronounceable.
			const first = 5 + s.int(6);
			return [first, PRONOUNCEABLE_LENGTH - 1 - first]
				.map((n) => word(s, n))
				.map((w) => w.charAt(0).toUpperCase() + w.slice(1))
				.join(" ");
		}
		case "phrase": {
			const text = Array.from({ length: 4 + s.int(5) }, () => word(s, 3 + s.int(6))).join(" ");
			return `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
		}
		case "diceware":
			return Array.from({ length: len }, () => s.pick(WORDS)).join(" ");
	}
}

/** One character from every enabled class, the rest from the union, then shuffled. */
function password(s: Stream, len: number, o: SiteConfig): string {
	const strip = (set: string) => [...set].filter((c) => !(o.avoidAmbiguous && CHARSETS.ambiguous.includes(c)));
	const classes: string[][] = [];
	if (o.alpha) classes.push(strip(CHARSETS.lower), strip(CHARSETS.upper));
	if (o.numeric) classes.push(strip(CHARSETS.digits));
	if (o.special) classes.push(strip(CHARSETS.special));
	if (o.extended) classes.push(strip(CHARSETS.extended));
	if (classes.length === 0) throw new GenerateError("Enable at least one character set.");
	if (len < classes.length) throw new GenerateError(`Length must be at least ${classes.length} for the enabled character sets.`);
	const pool = classes.flat();
	if (o.unique && len > pool.length) {
		throw new GenerateError(`Only ${pool.length} distinct characters are enabled; turn off "No repeats" or enable more sets.`);
	}

	const used = new Set<string>();
	const out: string[] = [];
	const take = (set: string[]) => {
		const c = s.pick(o.unique ? set.filter((x) => !used.has(x)) : set);
		used.add(c);
		out.push(c);
	};
	for (const set of classes) take(set);
	while (out.length < len) take(pool);
	return s.shuffle(out).join("");
}

/**
 * Pronounceable lowercase pseudo-word of exactly `length` letters: alternating consonant and vowel units
 * (single letters, digraphs like "ch"/"ea", and onset clusters like "tr" that are always followed by a vowel).
 */
function word(s: Stream, length: number): string {
	let w = "";
	let vowel = s.int(2) === 0;
	while (w.length < length) {
		const room = length - w.length;
		const units = vowel ? VOWEL_UNITS : room > 2 ? [...CONSONANT_UNITS, ...ONSET_CLUSTERS] : CONSONANT_UNITS;
		w += s.pick(units.filter((u) => u.length <= room));
		vowel = !vowel;
	}
	return w;
}
