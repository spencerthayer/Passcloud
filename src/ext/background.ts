/** A browser forgets a toolbar icon when it restarts or updates the extension. This puts the chosen one back. */
import { dressToolbar } from "./icon";

async function restore() {
	const { icon } = await chrome.storage.local.get("icon");
	if (typeof icon === "string") await dressToolbar(icon);
}

chrome.runtime.onStartup.addListener(() => void restore());
chrome.runtime.onInstalled.addListener(() => void restore());
