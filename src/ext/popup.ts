/** The browser extension's popup: the web app, at popup size, able to fill the page in front. */
import { start } from "../../ui/main";
import { browserHost } from "../host";

const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
const tabId = tab?.id;
const pageUrl = tab?.url && /^https?:/.test(tab.url) ? tab.url : undefined;

await start(
	await browserHost(
		tabId === undefined || !pageUrl
			? undefined
			: {
					address: pageUrl,
					async fill(password) {
						const [injection] = await chrome.scripting.executeScript({ target: { tabId }, func: fillPassword, args: [password] });
						if (!injection?.result) throw new Error("No password field found on this page.");
						window.close();
					},
				},
	),
);

/** Runs in the page: fills the focused password field, else the first visible editable one. */
function fillPassword(password: string): boolean {
	const focused = document.activeElement;
	const field =
		focused instanceof HTMLInputElement && focused.type === "password"
			? focused
			: [...document.querySelectorAll<HTMLInputElement>('input[type="password"]')].find(
					(input) => !input.disabled && !input.readOnly && input.getClientRects().length > 0,
				);
	if (!field) return false;
	// Native setter so frameworks that track the value property (React, Vue) see the change.
	Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(field, password);
	field.dispatchEvent(new Event("input", { bubbles: true }));
	field.dispatchEvent(new Event("change", { bubbles: true }));
	field.focus();
	return true;
}
