/** The browser extension's popup: the web app, at popup size, able to fill the page in front. */
import { start } from "../../ui/main";
import { browserHost } from "../host";
import { type Fill, fillForm } from "./fill";
import { dressToolbar } from "./icon";

const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
const tabId = tab?.id;
const pageUrl = tab?.url && /^https?:/.test(tab.url) ? tab.url : undefined;

const host = await browserHost(
	tabId === undefined || !pageUrl
		? undefined
		: {
				address: pageUrl,
				async fill(values) {
					const [injection] = await chrome.scripting.executeScript({ target: { tabId }, func: fillForm, args: [JSON.parse(values) as Fill] });
					if (injection?.result === -1) throw new Error("The page changed. Nothing was filled.");
					if (!injection?.result) throw new Error("No field to fill was found on this page.");
					window.close();
				},
			},
);
host.wear = (_, art) => {
	// The browser forgets a toolbar icon when it restarts; background.ts reads this to put it back.
	void chrome.storage.local.set({ icon: art });
	void dressToolbar(art);
};
await start(host);
