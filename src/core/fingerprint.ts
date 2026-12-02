import { Stream, subkey } from "./stream";
import { WORDS } from "./wordlist";

/** Two words identifying a master key (~26 bits): a typo in the master password shows as different words. */
export function fingerprint(masterKey: Uint8Array): string {
	const s = new Stream(subkey(masterKey, "passcloud-v3/fingerprint"));
	return `${s.pick(WORDS)} ${s.pick(WORDS)}`;
}
