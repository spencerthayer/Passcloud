/** The web app. */
import { registerSW } from "virtual:pwa-register";
import { start } from "../ui/main";
import { browserHost } from "./host";

registerSW({ immediate: true });
try {
	await start(await browserHost());
} catch (e) {
	document.body.textContent = "Passcloud could not start. Reload the page.";
	throw e;
}
