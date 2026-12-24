/**
 * Records what the TypeScript v3 core does, one JSON object per line, so the Rust core can be held to it.
 *   npm run golden                                       the committed corpus
 *   npx tsx scripts/golden.ts --count N --seed S --out F  a larger throwaway one
 *   npx tsx scripts/golden.ts --backup F                  a v3 backup file (its IV is random, so it is recorded once)
 * Same arguments, same bytes, except for --backup.
 */
import { closeSync, openSync, writeFileSync, writeSync } from "node:fs";
import { DEFAULT_CONFIG, GenerateError, LENGTHS, TYPES, deriveMasterKey, fingerprint, generate, normalizeLogin, normalizeSite, seal, upsert, EMPTY_VAULT, type SiteConfig } from "../src/core";

const DIR = "crates/passcloud-core/tests";
const arg = (name: string, fallback: string) => {
	const i = process.argv.indexOf(`--${name}`);
	return i < 0 ? fallback : process.argv[i + 1]!;
};
const count = Number(arg("count", "5000"));
const out = arg("out", `${DIR}/golden.jsonl`);

/** mulberry32: small, seedable, and only used to choose test inputs. */
let state = Number(arg("seed", "3"));
const random = () => {
	state = (state + 0x6d2b79f5) | 0;
	let t = Math.imul(state ^ (state >>> 15), 1 | state);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
};
const pick = <T>(items: readonly T[]) => items[Math.floor(random() * items.length)]!;

const SPACES = [..."\t\n\v\f\r \u00a0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000\ufeff"];
const NOT_SPACES = ["\u0085", "\u200b", "\u200d", "\u180e", "\u001f", "\u0000"];

const SITES = [
	"github.com", "https://www.GitHub.com:443/login?x", "My Bank", "münchen.de", "MÜNCHEN.DE", "mu\u0308nchen.de", "faß.de", "ΟΔΟΣ", "ΟΔΟΣ.gr", "İstanbul.com", "İstanbul",
	"a_b.example.com", "1.1", "0x7f.1", "192.168.001.1", "256.1.1.1", "[::1].com", "http://[::1]/", "http://[2001:DB8::1]:8080/x", "file:///x", "mailto://a.b", "ex ample.com",
	"foo..bar", "www.com", "www.", "www.www.x.com", "WWW.Example.COM", "x.com.", "x.com..", "xn--mnchen-3ya.de", "xn--a.com", "日本。jp", "日本.jp", "日本", "a%20b.com", "ex%61mple.com",
	"user:pw@x.com", "me@example.com", "localhost", "localhost:3000", "http://localhost:3000", "-a.com", "a\"b\\c", "a\"b\\c.com", "tab\there", "\u2028x", "q\u007fz", "☃.net", "👍.ws", "👍",
	"a.b\u200d", "a\u00ad.com", "ＧitＨub.com", "foo://Bar.Baz/x", "custom:bar.com", "\u001fx.com", "\u0008x", ".", "..", "https://", "https:// x.com", "x.com/päth?q=1#h", "c:\\a.b",
	"https:\\\\x.com\\y", "https:x.com", "https:///x.com", "x.com:99999", "x.com:0080", "ﬁ.com", "K.com", "ß", "ẞ", "Ǆ", "sub.domain.example.co.uk", "*.example.com", "", " ", "null", "0",
	...SPACES.flatMap((s) => [`${s}x.com`, `x.com${s}`, `my${s}bank`, `a${s}b.com`]),
	// Not U+180E in a host: Node and browsers disagree on it. Chrome's answer is pinned in tests/golden.rs.
	...NOT_SPACES.flatMap((s) => [...(s === "\u180e" ? [] : [`${s}x.com`, `x.com${s}`]), `${s}bank`, `my${s}bank`]),
];
const LOGINS = [
	"", "spencer", "  Spencer ", "Spencer@Example.com ", "ΟΔΟΣ", "ΑΣ.", "İ", "José", "Jose\u0301", "日本", "a b", "\"q\"", "back\\slash", "/slash/", "<b>", "\u007f", "\u0001", "👍🏽",
	...SPACES.map((s) => `${s}me${s}`), ...NOT_SPACES.map((s) => `${s}me${s}`),
];
const MASTERS = [
	"correct horse battery staple", "a", " a", "a ", "José", "Jose\u0301", "\u212b", "ﬁ", "👍🏽 emoji", "日本語のパスワード", "tab\tnew\nline", "x".repeat(300),
];

const backup = arg("backup", "");
if (backup) {
	const site = (patch: Partial<SiteConfig>): SiteConfig => ({ ...DEFAULT_CONFIG, site: "github.com", login: "spencer", ...patch });
	const vault = [
		site({}), site({ login: "work", counter: 7, length: 64, extended: true, unique: false }), site({ site: "My Bank", login: "", type: "pin", length: 6 }),
		site({ site: "forum.example.com", type: "username" }), site({ site: "phone.example.com", type: "phrase", separateLookalikes: false }),
		site({ site: "münchen.de", login: "José", type: "noun" }), site({ site: "mail.example.com", type: "diceware", length: 8, yearly: true }),
	].reduce(upsert, EMPTY_VAULT);
	writeFileSync(backup, `${JSON.stringify(await seal(await deriveMasterKey(MASTERS[0]!), vault))}\n`);
	process.exit();
}

const fd = openSync(out, "w");
const write = (record: unknown) => writeSync(fd, `${JSON.stringify(record)}\n`);

const keys: Uint8Array[] = [7, 8, 0, 255].map((b) => new Uint8Array(32).fill(b));
for (const [i, master] of MASTERS.entries()) {
	const key = await deriveMasterKey(master);
	if (i === 0) keys.push(key);
	write({ kind: "kdf", in: master, key: Buffer.from(key).toString("hex"), fingerprint: fingerprint(key) });
}
for (const s of SITES) write({ kind: "site", in: s, out: normalizeSite(s) });
for (const s of LOGINS) write({ kind: "login", in: s, out: normalizeLogin(s) });

for (let i = 0; i < count; i++) {
	// Every type in turn; for passwords, every combination of the six options and every length.
	const type = i % 2 ? "password" : TYPES[(i / 2) % TYPES.length]!;
	const bit = (n: number) => ((i >> 1) & (1 << n)) !== 0;
	const lengths = LENGTHS[type]?.options;
	const config: SiteConfig = {
		...DEFAULT_CONFIG,
		site: pick(SITES), login: pick(LOGINS), type,
		counter: pick([1, 1, 2, 1 + Math.floor(random() * 1000), 2 ** 32, 2 ** 53 - 1, i % 97 === 0 ? 0 : 3]),
		length: lengths ? lengths[(i >> 7) % lengths.length]! : pick([0, 16]),
		yearly: random() < 0.3,
		unique: bit(0), alpha: bit(1), numeric: bit(2), separateLookalikes: bit(3), special: bit(4), extended: bit(5),
	};
	const year = 1999 + Math.floor(random() * 102);
	const key = pick(keys);
	const record = { kind: "generate", key: Buffer.from(key).toString("hex"), config, year };
	try {
		write({ ...record, out: generate(key, config, year) });
	} catch (e) {
		if (!(e instanceof GenerateError)) throw e;
		write({ ...record, error: e.message });
	}
}
closeSync(fd);

// The same words the TypeScript core uses, for include_str! in the Rust core.
if (out.startsWith(DIR)) {
	const { WORDS } = await import("../src/core/wordlist");
	writeFileSync("crates/passcloud-core/src/wordlist.txt", `${WORDS.join("\n")}\n`);
}
