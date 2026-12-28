/**
 * Checks crates/passcloud-core/tests/vectors.json against a second implementation, written from docs/cryptography.md alone.
 * It shares no code with the Rust core; keep it that way.
 *   npx tsx scripts/verify-vectors.ts
 */
import { kmac256, kmac256xof } from "@noble/hashes/sha3-addons.js";
import { sha3_256 } from "@noble/hashes/sha3.js";
import { argon2id } from "hash-wasm";
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";

const DIR = "crates/passcloud-core";
const SUITE = "passcloud-kmac-1";

type Argon = { version: number; memoryKiB: number; iterations: number; parallelism: number; outputBytes: number; salt: string };
type Profile = { version: number; profileId: string; suite: string; securityMode: string; argon2: Argon };
type Config = {
	site: string; login: string; counter: number; type: string; length: number; yearly: boolean; year?: number;
	unique: boolean; alpha: boolean; numeric: boolean; separateLookalikes: boolean; special: boolean; extended: boolean; keepWww?: boolean; exactLogin?: boolean;
};
type Sealed = { iv: string; ct: string };
type Vectors = {
	format: string;
	version: number;
	kdf: { master: string; recoverySecret: string | null; setup: { format: string; profile: Profile; vaultKdf: Argon }; root: string; kek: string; fingerprint: string }[];
	normalize: { site: { in: string; out: string }[]; login: { in: string; out: string }[] };
	generate: { root: string; config: Config; year: number; out?: string; error?: string }[];
	vault: {
		root: string;
		kek: string;
		header: { format: string; version: number; vaultId: string; revision: number; profile: Profile; kdf: Argon; key: Sealed; checksum: string };
		files: Record<string, Sealed & { v: number; salt: string }>;
		items: Record<string, unknown>;
	};
};

const vectors: Vectors = JSON.parse(readFileSync(`${DIR}/tests/vectors.json`, "utf8"));
const WORDS = readFileSync(`${DIR}/src/wordlist.txt`, "utf8").trimEnd().split("\n");

// §3 encodings

const utf8 = (s: string) => new TextEncoder().encode(s);
const b64 = (s: string) => new Uint8Array(Buffer.from(s, "base64"));

const concat = (parts: Uint8Array[]) => new Uint8Array(Buffer.concat(parts));
const u32 = (n: number) => {
	const b = new Uint8Array(4);
	new DataView(b.buffer).setUint32(0, n);
	return b;
};
const u64 = (n: number) => {
	const b = new Uint8Array(8);
	new DataView(b.buffer).setBigUint64(0, BigInt(n));
	return b;
};
const field = (x: Uint8Array) => concat([u32(x.length), x]);
const fields = (name: string, ...values: Uint8Array[]) => concat([utf8(name), ...values].map(field));

const BASE32 = "abcdefghijklmnopqrstuvwxyz234567";
function base32(bytes: Uint8Array): string {
	let out = "", acc = 0, bits = 0;
	for (const byte of bytes) {
		acc = ((acc << 8) | byte) & 0xfff;
		for (bits += 8; bits >= 5; bits -= 5) out += BASE32[(acc >> (bits - 5)) & 31];
	}
	return bits ? out + BASE32[(acc << (5 - bits)) & 31] : out;
}
function unbase32(text: string): Uint8Array {
	const out: number[] = [];
	let acc = 0, bits = 0;
	for (const c of text) {
		const v = BASE32.indexOf(c);
		if (v < 0) throw new Error(`not base32: ${c}`);
		acc = ((acc << 5) | v) & 0xfff;
		bits += 5;
		if (bits >= 8) out.push((acc >> (bits -= 8)) & 0xff);
	}
	if (acc & ((1 << bits) - 1)) throw new Error("unused base32 bits are set");
	return new Uint8Array(out);
}

const kmac = (key: Uint8Array, data: Uint8Array, bytes: number, custom: string) =>
	kmac256(key, data, { dkLen: bytes, personalization: utf8(custom) });

// §5 keys

/** §4: anything else is refused before memory is set aside. */
function argon(password: Uint8Array, secret: Uint8Array, a: Argon) {
	if (a.version !== 19 || ![65536, 131072, 262144].includes(a.memoryKiB) || a.iterations !== 3 || a.parallelism !== 4 || a.outputBytes !== 64 || b64(a.salt).length !== 16)
		throw new Error("unaccepted Argon2id settings");
	return argon2id({
		password, salt: b64(a.salt), secret: secret.length ? secret : undefined,
		memorySize: a.memoryKiB, iterations: a.iterations, parallelism: a.parallelism, hashLength: a.outputBytes, outputType: "binary",
	});
}

const recoveryCheck = (secret: Uint8Array) => base32(sha3_256(fields("passcloud.recovery-secret", secret)).subarray(0, 5)).slice(0, 4);

const writeRecovery = (secret: Uint8Array) => `PC1-${(base32(secret) + recoveryCheck(secret)).toUpperCase().match(/.{4}/g)!.join("-")}`;

function readRecovery(text: string): Uint8Array {
	const s = text.replace(/[\s-]/g, "").toLowerCase();
	if (!s.startsWith("pc1") || s.length !== 3 + 56) throw new Error("not a recovery secret");
	const secret = unbase32(s.slice(3, 55));
	if (recoveryCheck(secret) !== s.slice(55)) throw new Error("recovery secret check does not match");
	return secret;
}

// §6.1 random numbers

type Random = { below: (n: number) => number; pick: <T>(list: ArrayLike<T>) => T };

function random(key: Uint8Array, custom: string): Random {
	const xof = kmac256xof.create(key, { personalization: utf8(custom) });
	const below = (n: number) => {
		const limit = 2 ** 32 - (2 ** 32 % n);
		let x: number;
		do x = new DataView(xof.xof(4).buffer).getUint32(0);
		while (x >= limit);
		return x % n;
	};
	const pick = <T>(list: ArrayLike<T>): T => list[below(list.length)]!;
	return { below, pick };
}

function fingerprint(root: Uint8Array): string {
	const fk = kmac(root, new Uint8Array(), 64, "passcloud.kmac.v1.fingerprint");
	const { pick } = random(fk, "passcloud.kmac.v1.stream.fingerprint");
	return `${pick(WORDS)} ${pick(WORDS)}`;
}

// §6.2 normalization. `trim` and `\s` are the spec's space(c).

const fold = (s: string) => s.normalize("NFC").trim().toLowerCase().normalize("NFC");

/** A rule applied to its own result until nothing changes. */
function settle(input: string, rule: (s: string) => string): string {
	for (let out = rule(input); ; ) {
		const next = rule(out);
		if (next === out) return out;
		out = next;
	}
}
const tidy = (s: string) => s.normalize("NFC").trim();
const login = (input: string, exact = false) => settle(input, exact ? tidy : fold);
const site = (input: string, keepWww = false) => settle(input, (s) => siteOnce(s, keepWww));

function siteOnce(input: string, keepWww: boolean): string {
	const raw = fold(input);
	const schemed = raw.includes("://");
	if (!schemed && (/\s/.test(raw) || !raw.includes("."))) return raw;
	let host: string;
	try {
		host = new URL(schemed ? raw : `https://${raw}`).hostname;
	} catch {
		return raw;
	}
	if (!host) return raw;
	const bare = host.replace(/\.$/, "");
	return keepWww ? bare : bare.replace(/^www\./, "");
}

// §6.4, §6.5 passwords

const LOWER = "abcdefghijklmnopqrstuvwxyz";
const UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS = "0123456789";
const SPECIAL = "!@#$%^&*_-=+`~()[]{};:'\",.<>?/\\|";
const EXTENDED = "¡¢£¤¥¦§¨™©®ª°±µ¿×÷";
const LOOKALIKES = "_iIlL1|oO0";
const VOWELS = "a e i o u ai ea ee oo ou io".split(" ");
const CONSONANTS = "b c d f g h j k l m n p r s t v w z ch sh th ph st".split(" ");
const ONSETS = "br cr dr fr gr pr tr bl cl fl pl sl".split(" ");

const LENGTHS: Record<string, number[]> = { password: [8, 12, 16, 24, 32, 64], pin: [4, 6, 8], diceware: [4, 5, 6, 7, 8] };

const times = <T>(n: number, make: () => T) => Array.from({ length: n }, make);
const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

function pronounceable({ below, pick }: Random, n: number): string {
	let word = "", vowel = below(2) === 0;
	while (word.length < n) {
		const room = n - word.length;
		const units = vowel ? VOWELS : room > 2 ? [...CONSONANTS, ...ONSETS] : CONSONANTS;
		word += pick(units.filter((u) => u.length <= room));
		vowel = !vowel;
	}
	return word;
}

function password({ below, pick }: Random, c: Config): string {
	const sets = [c.alpha && LOWER, c.alpha && UPPER, c.numeric && DIGITS, c.special && SPECIAL, c.extended && EXTENDED]
		.filter((s) => s !== false)
		.map((s) => [...s]);
	const pool = sets.flat();
	if (!sets.length) throw new Error("Enable at least one character set.");
	// No vector reaches this message: the shortest length exceeds the number of sets.
	if (c.length < sets.length) throw new Error("length is less than the number of sets");
	if (c.unique && c.length > pool.length)
		throw new Error(`Only ${pool.length} distinct characters are enabled; turn off "No repeats" or enable more sets.`);
	for (;;) {
		let draw: string[];
		if (c.unique) {
			const copy = [...pool];
			for (let i = 0; i < c.length; i++) {
				const j = i + below(pool.length - i);
				[copy[i], copy[j]] = [copy[j]!, copy[i]!];
			}
			draw = copy.slice(0, c.length);
		} else draw = times(c.length, () => pick(pool));
		if (
			sets.every((set) => set.some((ch) => draw.includes(ch))) &&
			(!c.separateLookalikes || !draw.some((ch, i) => i > 0 && LOOKALIKES.includes(ch) && LOOKALIKES.includes(draw[i - 1]!)))
		)
			return draw.join("");
	}
}

function output(r: Random, c: Config): string {
	const { below, pick } = r;
	switch (c.type) {
		case "password":
			return password(r, c);
		case "pin":
			return times(c.length, () => pick(DIGITS)).join("");
		case "username": {
			const first = pick(LOWER);
			return first + times(11 + below(5), () => pick(LOWER + DIGITS)).join("");
		}
		case "phrase": {
			const words = times(4 + below(5), () => pronounceable(r, 3 + below(6)));
			return `${capitalize(words.join(" "))}.`;
		}
		case "pronounceable": {
			const first = 5 + below(6);
			return [first, 15 - first].map((n) => capitalize(pronounceable(r, n))).join(" ");
		}
		case "diceware":
			return times(c.length, () => pick(WORDS)).join(" ");
		default:
			throw new Error(`unknown type ${c.type}`);
	}
}

// §6.3 recipe

function generate(root: Uint8Array, c: Config, currentYear: number): string {
	const host = site(c.site, c.keepWww);
	const lengths = LENGTHS[c.type];
	const year = c.year ?? currentYear;
	if (!host) throw new Error("Enter a site.");
	if (!Number.isSafeInteger(c.counter) || c.counter < 1) throw new Error("Counter must be a whole number ≥ 1.");
	// No vector reaches the next two messages.
	if (lengths && !lengths.includes(c.length)) throw new Error("length is not offered for the type");
	if (c.yearly && !(Number.isInteger(year) && year >= 1 && year <= 9999)) throw new Error("year is out of range");

	const options = [c.unique, c.alpha, c.numeric, c.separateLookalikes, c.special, c.extended].reduce((bits, on, i) => bits | (Number(on) << i), 0);
	const recipe = fields(
		"passcloud.recipe.1",
		utf8(SUITE),
		utf8(c.type),
		utf8(host),
		utf8(login(c.login, c.exactLogin)),
		u64(c.counter),
		c.yearly ? u32(year) : new Uint8Array(),
		lengths ? u32(c.length) : new Uint8Array(),
		c.type === "password" ? Uint8Array.of(options) : new Uint8Array(),
	);
	const sk = kmac(root, recipe, 64, "passcloud.kmac.v1.site");
	return output(random(sk, `passcloud.kmac.v1.stream.${c.type}`), c);
}

// §7 vault

async function decrypt(key: Uint8Array<ArrayBuffer>, iv: Uint8Array<ArrayBuffer>, ct: Uint8Array<ArrayBuffer>, aad: Uint8Array<ArrayBuffer>) {
	const aes = await crypto.subtle.importKey("raw", key, "AES-GCM", false, ["decrypt"]);
	return new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv, additionalData: aad }, aes, ct));
}

const argonFields = (a: Argon) => [u32(19), u32(a.memoryKiB), u32(3), u32(4), u32(64), b64(a.salt)];

// Checking

let failed = false;

async function section<T>(name: string, entries: T[], check: (entry: T, expect: (what: string, got: unknown, want: unknown) => void) => unknown) {
	const mismatches: string[] = [];
	let bad = 0;
	for (const [i, entry] of entries.entries()) {
		const found: string[] = [];
		const expect = (what: string, got: unknown, want: unknown) => {
			if (!isDeepStrictEqual(got, want)) found.push(`[${i}] ${what}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
		};
		try {
			await check(entry, expect);
		} catch (e) {
			found.push(`[${i}] threw: ${e instanceof Error ? e.message : e}`);
		}
		if (found.length) bad++;
		mismatches.push(...found);
	}
	// An empty section checked nothing.
	const ok = entries.length > 0 && !bad;
	failed ||= !ok;
	console.log(`${ok ? "ok  " : "FAIL"} ${name}: ${entries.length - bad}/${entries.length}`);
	for (const m of mismatches.slice(0, 5)) console.log(`  ${m}`);
}

await section("format", [vectors], (v, expect) => {
	expect("sections", Object.keys(v), ["format", "version", "kdf", "normalize", "generate", "vault"]);
	expect("format", [v.format, v.version], ["passcloud-vectors", 1]);
	expect("wordlist length", WORDS.length, 7776);
});

await section("kdf", vectors.kdf, async (v, expect) => {
	const { format, profile, vaultKdf } = v.setup;
	expect("setup", [format, profile.version, profile.suite], ["passcloud-profile", 1, SUITE]);
	expect("recovery secret for mode", v.recoverySecret !== null, profile.securityMode === "highSecurity");
	const secret = v.recoverySecret === null ? new Uint8Array() : readRecovery(v.recoverySecret);
	if (v.recoverySecret !== null) expect("recovery written form", writeRecovery(secret), v.recoverySecret);
	const p = utf8(v.master.normalize("NFC"));
	const root = await argon(p, secret, profile.argon2);
	expect("root", Buffer.from(root).toString("hex"), v.root);
	const kv = await argon(p, secret, vaultKdf);
	expect("kek", Buffer.from(kmac(kv, new Uint8Array(), 32, "passcloud.kmac.v1.vault-kek")).toString("hex"), v.kek);
	expect("fingerprint", fingerprint(root), v.fingerprint);
});

await section("normalize.site", vectors.normalize.site, (v, expect) => expect(JSON.stringify(v.in), site(v.in), v.out));
await section("normalize.login", vectors.normalize.login, (v, expect) => expect(JSON.stringify(v.in), login(v.in), v.out));

await section("generate", vectors.generate, (v, expect) => {
	let got: { out: string } | { error: string };
	try {
		got = { out: generate(Buffer.from(v.root, "hex"), v.config, v.year) };
	} catch (e) {
		got = { error: (e as Error).message };
	}
	expect(JSON.stringify(v.config), got, v.error === undefined ? { out: v.out } : { error: v.error });
});

const { header, files, items, kek } = vectors.vault;
const { profile, vaultId, key } = header;
const aad = fields(
	"passcloud.vault-header",
	u32(4), utf8(vaultId), u32(header.revision),
	u32(profile.version), utf8(profile.profileId), utf8(profile.suite), utf8(profile.securityMode), ...argonFields(profile.argon2),
	...argonFields(header.kdf),
);
let dataKey: Uint8Array<ArrayBuffer>;

await section("vault.header", [header], async (h, expect) => {
	expect("header", [h.format, h.version], ["passcloud-vault", 4]);
	expect("checksum", Buffer.from(sha3_256(fields("passcloud.vault-header.checksum", aad, utf8(key.iv), utf8(key.ct)))).toString("base64"), h.checksum);
	dataKey = await decrypt(new Uint8Array(Buffer.from(kek, "hex")), b64(key.iv), b64(key.ct), aad);
	expect("data key length", dataKey.length, 32);
});

await section("vault.items", Object.keys({ ...files, ...items }), async (id, expect) => {
	const file = files[id]!;
	expect("item file version", file.v, 4);
	const rk = kmac(dataKey, fields("passcloud.record", utf8(vaultId), utf8(id), b64(file.salt)), 32, "passcloud.kmac.v1.record");
	const plain = await decrypt(rk, b64(file.iv), b64(file.ct), fields("passcloud.item", u32(4), utf8(vaultId), utf8(id)));
	const length = new DataView(plain.buffer).getUint32(0);
	expect("padded length", plain.length, Math.ceil((4 + length) / 512) * 512);
	expect("padding", plain.subarray(4 + length).every((b) => b === 0), true);
	const item = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(plain.subarray(4, 4 + length)));
	expect("id", item.id, id);
	expect("item", item, items[id]);
});

process.exit(failed ? 1 : 0);
