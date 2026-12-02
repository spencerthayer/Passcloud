import { normalizeLogin, normalizeSite } from "./site";
import { subkey } from "./stream";
import type { SiteConfig } from "./generate";

/** Saved site settings. Contains no passwords; still encrypted because it lists where you have accounts. */
export interface Vault {
	version: 3;
	sites: SiteConfig[];
}

/** On-disk / exported form: AES-256-GCM under HMAC(masterKey, "passcloud-v3/vault"). */
export interface SealedVault {
	format: "passcloud-vault";
	version: 3;
	iv: string;
	data: string;
}

export const EMPTY_VAULT: Vault = { version: 3, sites: [] };

const AAD = new TextEncoder().encode("passcloud-vault-v3");

export class VaultError extends Error {}

function toBase64(bytes: Uint8Array): string {
	let bin = "";
	for (const b of bytes) bin += String.fromCharCode(b);
	return btoa(bin);
}

function fromBase64(text: string): Uint8Array<ArrayBuffer> {
	return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

function vaultKey(masterKey: Uint8Array, usage: KeyUsage): Promise<CryptoKey> {
	return crypto.subtle.importKey("raw", new Uint8Array(subkey(masterKey, "passcloud-v3/vault")), "AES-GCM", false, [usage]);
}

export async function seal(masterKey: Uint8Array, vault: Vault): Promise<SealedVault> {
	const iv = crypto.getRandomValues(new Uint8Array(12));
	const plain = new TextEncoder().encode(JSON.stringify(vault));
	const data = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: AAD }, await vaultKey(masterKey, "encrypt"), plain);
	return { format: "passcloud-vault", version: 3, iv: toBase64(iv), data: toBase64(new Uint8Array(data)) };
}

export async function unseal(masterKey: Uint8Array, sealed: SealedVault): Promise<Vault> {
	let plain: ArrayBuffer;
	try {
		plain = await crypto.subtle.decrypt(
			{ name: "AES-GCM", iv: fromBase64(sealed.iv), additionalData: AAD },
			await vaultKey(masterKey, "decrypt"),
			fromBase64(sealed.data),
		);
	} catch {
		throw new VaultError("This vault was saved with a different master password, or the file is damaged.");
	}
	const vault = JSON.parse(new TextDecoder().decode(plain)) as Vault;
	if (vault.version !== 3 || !Array.isArray(vault.sites)) throw new VaultError("Unsupported vault version.");
	return vault;
}

/** Parses an exported file; throws VaultError when it is not a v3 Passcloud vault. */
export function parseSealed(text: string): SealedVault {
	let value: Partial<SealedVault>;
	try {
		value = JSON.parse(text);
	} catch {
		throw new VaultError("Not a Passcloud vault file.");
	}
	if (value?.format !== "passcloud-vault" || value.version !== 3 || typeof value.iv !== "string" || typeof value.data !== "string") {
		throw new VaultError("Not a Passcloud v3 vault file.");
	}
	return value as SealedVault;
}

const sameAccount = (a: SiteConfig, b: SiteConfig) =>
	normalizeSite(a.site) === normalizeSite(b.site) && normalizeLogin(a.login) === normalizeLogin(b.login);

/** Inserts or replaces the entry for the same site + login; result is sorted by site, then login. */
export function upsert(vault: Vault, config: SiteConfig): Vault {
	const entry = { ...config, site: normalizeSite(config.site), login: normalizeLogin(config.login) };
	const sites = vault.sites.filter((s) => !sameAccount(s, entry)).concat(entry);
	sites.sort((a, b) => a.site.localeCompare(b.site) || a.login.localeCompare(b.login));
	return { version: 3, sites };
}

export function remove(vault: Vault, config: SiteConfig): Vault {
	return { version: 3, sites: vault.sites.filter((s) => !sameAccount(s, config)) };
}

/** Entries from `incoming` replace same-account entries in `base`. */
export function merge(base: Vault, incoming: Vault): Vault {
	return incoming.sites.reduce(upsert, base);
}

export function find(vault: Vault, site: string, login: string): SiteConfig | undefined {
	const probe = { site, login } as SiteConfig;
	return vault.sites.find((s) => sameAccount(s, probe));
}
