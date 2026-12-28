/**
 * Puts a record into the page: each field of a form is read for its semantic role, and gets the value the
 * app sent for that role (crates/passcloud-app/src/autofill.rs).
 */

export interface Fill {
	/** The page that was looked at. Nothing is filled into another. */
	origin: string;
	/** By autofill role, such as `username` or `cc-number`; `custom:name` for a field bound by its name. */
	values: Record<string, string>;
}

/**
 * Runs in the page. `chrome.scripting` copies this function there, so it uses nothing from outside itself.
 * Says how many fields were filled, or -1 where the page is no longer the one that was looked at.
 */
export function fillForm({ origin, values }: Fill): number {
	if (location.origin !== origin) return -1;
	type Field = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
	const SKIPPED = /^(hidden|submit|button|reset|image|checkbox|radio|file|range|color|search)$/;
	const ROLES: Record<string, true> = {
		username: true, email: true, "current-password": true, "new-password": true, "one-time-code": true, name: true,
		"given-name": true, "family-name": true, organization: true, "street-address": true, "address-line1": true,
		"address-level1": true, "address-level2": true, "postal-code": true, country: true, "country-name": true,
		tel: true, "tel-national": true, bday: true, "cc-name": true, "cc-number": true, "cc-exp": true,
		"cc-exp-month": true, "cc-exp-year": true, "cc-csc": true,
	};
	const SAME: Record<string, string> = { "address-line1": "street-address", "country-name": "country", "tel-national": "tel" };
	/** What a field's names and labels say it is, the first that fits. */
	const HINTS: [string, RegExp][] = [
		["one-time-code", /otp|totp|one.?time|2fa|two.?factor|verification.?code|auth(entication)?.?code|mfa/],
		["cc-number", /card.?(number|num\b|no\b)|cc.?num|cardnum/],
		["cc-csc", /cvv|cvc|csc|card.?(security.?)?code|security.?code/],
		["cc-exp-month", /(exp|cc).*month/],
		["cc-exp-year", /(exp|cc).*year/],
		["cc-exp", /expir|exp.?date|cc.?exp|\bmm ?\/ ?yy/],
		["cc-name", /name.?on.?card|card.?holder|cc.?name/],
		["email", /e-?mail/],
		["username", /user.?(name|id)|log.?in|account.?name|\buser\b/],
		["given-name", /first.?name|given.?name|\bfname\b/],
		["family-name", /last.?name|family.?name|surname|\blname\b/],
		["organization", /organi[sz]ation|company/],
		["postal-code", /\bzip|postal|post.?code/],
		["address-level2", /\bcity\b|\btown\b|locality/],
		["address-level1", /\bstate\b|province|\bregion\b|county/],
		["country", /country/],
		["street-address", /street|address/],
		["tel", /phone|mobile|\btel\b/],
		["bday", /birth|\bdob\b/],
		["name", /full.?name|your.?name|^name\b/],
	];

	const all = [...document.querySelectorAll<Field>("input, textarea, select")].filter((el) =>
		!el.disabled && !(el as HTMLInputElement).readOnly && !SKIPPED.test((el as HTMLInputElement).type) && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== "hidden");

	const custom = Object.keys(values).filter((role) => role.startsWith("custom:"));
	const roleOf = (el: Field): string => {
		const bound = custom.find((role) => [el.name, el.id].some((own) => own.toLowerCase() === role.slice(7).toLowerCase()));
		if (bound) return bound;
		const tokens = (el.getAttribute("autocomplete") ?? "").toLowerCase().split(/\s+/).filter((t) => t && t !== "webauthn");
		const declared = tokens.at(-1) ?? "";
		if (Object.hasOwn(ROLES, declared)) return SAME[declared] ?? declared;
		const words = [el.name, el.id, el.getAttribute("placeholder"), el.getAttribute("aria-label"), ...[...(el.labels ?? [])].map((label) => label.textContent)]
			.join(" ").replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[_-]+/g, " ").trim().toLowerCase();
		if (el.type === "password") {
			if (/\b(cvv|cvc|security code)\b/.test(words)) return "cc-csc";
			return /new|confirm|repeat|again|retype|verify/.test(words) ? "new-password" : "current-password";
		}
		if (el.type === "email") return "email";
		const hinted = HINTS.find(([, pattern]) => pattern.test(words))?.[0];
		return hinted ?? (el.type === "tel" ? "tel" : "");
	};

	const fields = all.map((el) => ({ el, role: roleOf(el) }));
	// The username is the text field before the password, whatever it is called.
	const first = fields.findIndex((f) => f.el.type === "password");
	if (first > 0 && !fields.some((f) => f.role === "username" || f.role === "email")) {
		const before = fields.slice(0, first).findLast((f) => f.el.form === fields[first]!.el.form && /^(text|tel|)$/.test(f.el.type));
		if (before && !before.role) before.role = "username";
	}

	// Only fields there is something for. A page can hold both a sign-in and a sign-up form: the one the user
	// is in, else the one that signs in.
	const fits = (role: string) => !!(values[role] || (role === "username" && values.email) || (role === "email" && values.username) || (role === "new-password" && values["current-password"]));
	const known = fields.filter((f) => fits(f.role));
	const inside = (form: HTMLFormElement | null | undefined) => (form ? known.filter((f) => f.el.form === form) : []);
	const focused = inside((document.activeElement as Field | null)?.form);
	const signIn = values["current-password"] ? inside(known.find((f) => f.role === "current-password")?.el.form) : [];
	const targets = focused.length ? focused : signIn.length ? signIn : known;

	const changing = targets.some((f) => f.role === "current-password");
	const valueFor = (role: string): string | undefined => {
		if (role === "username") return values.username ?? values.email;
		if (role === "email") return values.email ?? (values.username?.includes("@") ? values.username : undefined);
		// A form to sign up asks for a new password; one that changes it gets the new one only where there is one.
		if (role === "new-password") return values["new-password"] ?? (changing ? undefined : values["current-password"]);
		return values[role];
	};

	const write = (el: Field, value: string) => {
		const type = (el as HTMLInputElement).type;
		if (el instanceof HTMLSelectElement) {
			const wanted = value.toLowerCase();
			const same = (text: string) => {
				const t = text.trim().toLowerCase();
				return t === wanted || (/^\d+$/.test(t) && /^\d+$/.test(wanted) && (Number(t) === Number(wanted) || (wanted.length === 4 && Number(t) === Number(wanted) % 100)));
			};
			const option = [...el.options].find((o) => same(o.value) || same(o.text));
			if (!option) return false;
			value = option.value;
		}
		const proto = el instanceof HTMLSelectElement ? HTMLSelectElement : el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement;
		if (type === "date" && !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
		// Native setter so frameworks that track the value property (React, Vue) see the change.
		Object.getOwnPropertyDescriptor(proto.prototype, "value")!.set!.call(el, value);
		el.dispatchEvent(new Event("input", { bubbles: true }));
		el.dispatchEvent(new Event("change", { bubbles: true }));
		return true;
	};

	const done = new Set<string>();
	let filled = 0;
	let focus: Field | undefined;
	for (const [at, { el, role }] of targets.entries()) {
		// Once each, except that a new password is typed twice.
		if (done.has(role) && role !== "new-password") continue;
		let value = valueFor(role);
		if (!value) continue;
		if (role === "cc-exp") {
			const [month, year] = [values["cc-exp-month"], values["cc-exp-year"]];
			if (month && year) value = el.type === "month" ? `${year}-${month}` : /yyyy/i.test(el.getAttribute("placeholder") ?? "") ? `${month}/${year}` : value;
		}
		// A code of one box for each digit.
		if (role === "one-time-code" && (el as HTMLInputElement).maxLength === 1) {
			const boxes = targets.slice(at).map((f) => f.el);
			const rest = all.slice(all.indexOf(el)).filter((o) => (o as HTMLInputElement).maxLength === 1);
			const into = rest.length >= value.length ? rest : boxes;
			if (into.length >= value.length) {
				[...value].forEach((digit, i) => write(into[i]!, digit));
				done.add(role);
				filled++;
				continue;
			}
		}
		if (!write(el, value)) continue;
		done.add(role);
		filled++;
		if (!focus || el.type === "password") focus = el;
	}
	focus?.focus();
	return filled;
}
