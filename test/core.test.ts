import { beforeAll, describe, expect, test } from "vitest";
import {
	CHARSETS,
	DEFAULT_CONFIG,
	EMPTY_VAULT,
	GenerateError,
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
	type SiteConfig,
} from "../src/core";

const base: SiteConfig = { ...DEFAULT_CONFIG, site: "github.com", login: "spencer" };
/** Fixed key for behavior tests, so they skip Argon2. */
const KEY = new Uint8Array(32).fill(7);
const OTHER_KEY = new Uint8Array(32).fill(8);

describe("v3 spec vectors", () => {
	// These pin the algorithm. Any change here changes every user's passwords: it is a new spec version, not a fix.
	let key: Uint8Array;
	beforeAll(async () => {
		key = await deriveMasterKey("correct horse battery staple");
	});

	test("master key matches the reference argon2 CLI (-id -t 3 -m 16 -p 1 -l 32, salt passcloud.v3.master)", () => {
		expect(Buffer.from(key).toString("hex")).toBe("fd82a0c35e11cf0870ea3d99251ddbcefbec8a609445ac8bbf03df21fc5eaa40");
	});

	test("fingerprint and every password type", () => {
		expect(fingerprint(key)).toBe("maroon outsmart");
		expect(generate(key, { ...base, type: "password", length: 16 })).toBe("|7[0!n>V6&/MD9u8");
		expect(generate(key, { ...base, type: "pin", length: 6 })).toBe("889855");
		expect(generate(key, { ...base, type: "username" })).toBe("o25dp5862hrk6q");
		expect(generate(key, { ...base, type: "phrase" })).toBe("Cros eepu pledrar iora.");
		expect(generate(key, { ...base, type: "noun" })).toBe("Stoustee Roozose");
		expect(generate(key, { ...base, type: "diceware", length: 6 })).toBe("verdict humble egging drench tiptoeing pleading");
		expect(generate(key, { ...base, login: "", yearly: true }, 2026)).toBe("$6CBpnY;Uk_TFzsG");
	});
});

describe("pronounceable type", () => {
	test("16 characters: two capitalized words of 5–10 letters, one space", () => {
		for (let counter = 1; counter <= 300; counter++) {
			const value = generate(KEY, { ...base, type: "noun", counter });
			expect(value).toHaveLength(16);
			expect(value).toMatch(/^[A-Z][a-z]{4,9} [A-Z][a-z]{4,9}$/);
		}
	});
});

describe("password type", () => {
	const all: SiteConfig = { ...base, length: 8, extended: true };
	const classes = [CHARSETS.lower, CHARSETS.upper, CHARSETS.digits, CHARSETS.special, CHARSETS.extended];

	const touching = (value: string) => [...value].some((c, i, a) => i > 0 && CHARSETS.lookalikes.includes(c) && CHARSETS.lookalikes.includes(a[i - 1]!));

	test("always contains every enabled class, no repeats, no two look-alikes side by side", () => {
		let lookalikesSeen = 0;
		for (let counter = 1; counter <= 300; counter++) {
			const value = generate(KEY, { ...all, counter });
			const chars = [...value];
			expect(chars).toHaveLength(8);
			for (const set of classes) expect(chars.some((c) => set.includes(c))).toBe(true);
			expect(new Set(chars).size).toBe(8);
			expect(touching(value)).toBe(false);
			lookalikesSeen += chars.filter((c) => CHARSETS.lookalikes.includes(c)).length;
		}
		// Look-alikes are kept apart, not removed.
		expect(lookalikesSeen).toBeGreaterThan(0);
	});

	test("look-alikes stay apart in long passwords with repeats, and may touch when the option is off", () => {
		const long: SiteConfig = { ...all, length: 64, unique: false };
		let touchedWhenOff = false;
		for (let counter = 1; counter <= 100; counter++) {
			expect(touching(generate(KEY, { ...long, counter }))).toBe(false);
			touchedWhenOff ||= touching(generate(KEY, { ...long, counter, separateLookalikes: false }));
		}
		expect(touchedWhenOff).toBe(true);
	});

	test("repeats allowed when unique is off; impossible unique request is an error", () => {
		const digits = { ...base, alpha: false, special: false, length: 16 };
		const value = generate(KEY, { ...digits, unique: false });
		expect(value).toMatch(/^[0-9]{16}$/);
		expect(touching(value)).toBe(false);
		expect(() => generate(KEY, digits)).toThrow(GenerateError);
	});

	test("no character set or bad counter is an error", () => {
		expect(() => generate(KEY, { ...base, alpha: false, numeric: false, special: false })).toThrow(GenerateError);
		expect(() => generate(KEY, { ...base, counter: 0 })).toThrow(GenerateError);
		expect(() => generate(KEY, { ...base, site: "  " })).toThrow(GenerateError);
	});
});

describe("generation inputs", () => {
	test("site and login are normalized", () => {
		const canonical = generate(KEY, base);
		expect(generate(KEY, { ...base, site: "https://www.GitHub.com:443/login?next=/" })).toBe(canonical);
		expect(generate(KEY, { ...base, login: "  Spencer " })).toBe(canonical);
	});

	test("site, login, counter, and key each change the password", () => {
		const canonical = generate(KEY, base);
		expect(generate(KEY, { ...base, site: "gitlab.com" })).not.toBe(canonical);
		expect(generate(KEY, { ...base, login: "other" })).not.toBe(canonical);
		expect(generate(KEY, { ...base, counter: 2 })).not.toBe(canonical);
		expect(generate(OTHER_KEY, base)).not.toBe(canonical);
	});

	test("options that do not apply to a type leave it unchanged", () => {
		const pin: SiteConfig = { ...base, type: "pin", length: 4 };
		expect(generate(KEY, { ...pin, special: false, unique: false, extended: true })).toBe(generate(KEY, pin));
		expect(generate(KEY, base, 2020)).toBe(generate(KEY, base, 2030));
		expect(generate(KEY, { ...base, yearly: true }, 2020)).not.toBe(generate(KEY, { ...base, yearly: true }, 2030));
	});
});

describe("normalizeSite", () => {
	test.each([
		["https://www.GitHub.com:443/login?x=1", "github.com"],
		["github.com/settings", "github.com"],
		["accounts.google.com", "accounts.google.com"],
		["example.com.", "example.com"],
		["bücher.de", "xn--bcher-kva.de"],
		["  My Bank ", "my bank"],
		["", ""],
	])("%j → %j", (input, expected) => {
		expect(normalizeSite(input)).toBe(expected);
	});
});

describe("vault", () => {
	const github = { ...base, site: "https://github.com/", login: "Spencer" };
	const gitlab = { ...base, site: "gitlab.com", login: "" };

	test("round-trips under the same key only", async () => {
		const vault = upsert(upsert(EMPTY_VAULT, github), gitlab);
		const sealed = parseSealed(JSON.stringify(await seal(KEY, vault)));
		expect(await unseal(KEY, sealed)).toEqual(vault);
		await expect(unseal(OTHER_KEY, sealed)).rejects.toThrow(VaultError);
		const tampered = { ...sealed, data: sealed.data.replace(/^./, (c) => (c === "A" ? "B" : "A")) };
		await expect(unseal(KEY, tampered)).rejects.toThrow(VaultError);
	});

	test("rejects files that are not v3 vaults", () => {
		expect(() => parseSealed("not json")).toThrow(VaultError);
		expect(() => parseSealed('{"format":"passcloud-vault","version":2,"iv":"","data":""}')).toThrow(VaultError);
	});

	test("upsert, find, merge, and remove key on normalized site + login", () => {
		let vault = upsert(EMPTY_VAULT, github);
		vault = upsert(vault, { ...github, site: "github.com", login: "spencer", counter: 5 });
		expect(vault.sites).toEqual([{ ...github, site: "github.com", login: "spencer", counter: 5 }]);
		expect(find(vault, "www.github.com", "SPENCER")?.counter).toBe(5);

		const merged = merge(vault, { version: 3, sites: [{ ...github, counter: 9 }, gitlab] });
		expect(merged.sites.map((s) => [s.site, s.counter])).toEqual([
			["github.com", 9],
			["gitlab.com", 1],
		]);
		expect(remove(merged, gitlab).sites.map((s) => s.site)).toEqual(["github.com"]);
	});
});
