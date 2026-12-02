import { argon2id } from "hash-wasm";

/** Argon2id cost for the master key. Part of the v3 spec: changing any value changes every password. */
export const ARGON2 = { iterations: 3, memorySize: 64 * 1024, parallelism: 1, hashLength: 32 } as const;

/**
 * Fixed salt by design: the master password alone determines the key, so nothing else must be remembered.
 * Consequence: identical master passwords produce identical keys for every user.
 */
export const SALT = "passcloud.v3.master";

export async function deriveMasterKey(master: string): Promise<Uint8Array> {
	if (master === "") throw new Error("Master password is empty.");
	return argon2id({ password: master.normalize("NFC"), salt: SALT, ...ARGON2, outputType: "binary" });
}
