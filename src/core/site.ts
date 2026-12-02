/**
 * Canonical site name: "https://www.GitHub.com:443/login?x" → "github.com".
 * Host-like input (URL, or no spaces and a dot) keeps only the hostname, lowercased, punycoded,
 * without a leading "www." or trailing dot. Anything else ("My Bank") is trimmed and lowercased.
 */
export function normalizeSite(input: string): string {
	const raw = input.trim().toLowerCase();
	if (raw === "") return "";
	const hostLike = raw.includes("://") || (!/\s/.test(raw) && raw.includes("."));
	if (!hostLike) return raw;
	let host: string;
	try {
		host = new URL(raw.includes("://") ? raw : `https://${raw}`).hostname;
	} catch {
		return raw;
	}
	if (host === "") return raw;
	return host.replace(/\.$/, "").replace(/^www\./, "");
}

/** Logins are case-insensitive in v3: "Spencer@Example.com " → "spencer@example.com". */
export function normalizeLogin(input: string): string {
	return input.trim().toLowerCase();
}
