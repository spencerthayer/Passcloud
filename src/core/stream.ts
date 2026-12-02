import { hmac } from "@noble/hashes/hmac.js";
import { sha256 } from "@noble/hashes/sha2.js";

const utf8 = new TextEncoder();
const TWO_32 = 2 ** 32;

/** HMAC-SHA256(key, label): domain-separated 32-byte subkey. */
export function subkey(key: Uint8Array, label: string): Uint8Array {
	return hmac(sha256, key, utf8.encode(label));
}

/**
 * Deterministic byte stream: block i = HMAC-SHA256(key, uint32be(i)), i = 0, 1, 2, …
 * All randomness in v3 output is drawn from this stream.
 */
export class Stream {
	readonly #key: Uint8Array;
	readonly #counter = new Uint8Array(4);
	#block = 0;
	#buf = new Uint8Array(0);
	#pos = 0;

	constructor(key: Uint8Array) {
		this.#key = key;
	}

	#byte(): number {
		if (this.#pos === this.#buf.length) {
			new DataView(this.#counter.buffer).setUint32(0, this.#block++);
			this.#buf = hmac(sha256, this.#key, this.#counter);
			this.#pos = 0;
		}
		return this.#buf[this.#pos++]!;
	}

	/** Unbiased integer in [0, n): rejection sampling over big-endian uint32 draws. */
	int(n: number): number {
		if (!Number.isInteger(n) || n < 1 || n > TWO_32) throw new RangeError(`Stream.int: bad range ${n}`);
		const limit = TWO_32 - (TWO_32 % n);
		for (;;) {
			const x = this.#byte() * 0x1000000 + ((this.#byte() << 16) | (this.#byte() << 8) | this.#byte());
			if (x < limit) return x % n;
		}
	}

	pick<T>(items: readonly T[]): T {
		return items[this.int(items.length)]!;
	}

	/** In-place Fisher–Yates. */
	shuffle<T>(items: T[]): T[] {
		for (let i = items.length - 1; i > 0; i--) {
			const j = this.int(i + 1);
			[items[i], items[j]] = [items[j]!, items[i]!];
		}
		return items;
	}
}
