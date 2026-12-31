import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { defineConfig, type Plugin } from "vite";

const pkg = JSON.parse(readFileSync("package.json", "utf8")) as { version: string; description: string };
const ICONS = ["icons/icon-128.png", "icons/icon-192.png"];

/** Emits manifest.json (version from package.json) and the icons it references. */
const extensionFiles: Plugin = {
	name: "passcloud-extension-files",
	generateBundle() {
		const manifest = {
			manifest_version: 3,
			name: "Passcloud",
			version: pkg.version,
			description: pkg.description,
			action: { default_popup: "popup.html", default_title: "Passcloud", default_icon: { 128: ICONS[0] } },
			icons: { 128: ICONS[0], 192: ICONS[1] },
			background: { service_worker: "background.js", type: "module" },
			permissions: ["activeTab", "scripting", "storage"],
			content_security_policy: { extension_pages: "script-src 'self' 'wasm-unsafe-eval'; object-src 'self'" },
		};
		this.emitFile({ type: "asset", fileName: "manifest.json", source: JSON.stringify(manifest, null, "\t") });
		for (const icon of ICONS) this.emitFile({ type: "asset", fileName: icon, source: readFileSync(resolve("public", icon)) });
	},
};

export default defineConfig({
	root: "src/ext",
	base: "./",
	publicDir: false,
	plugins: [extensionFiles],
	build: {
		target: "es2022",
		outDir: resolve("dist-ext"),
		emptyOutDir: true,
		rolldownOptions: {
			input: { popup: resolve("src/ext/popup.html"), background: resolve("src/ext/background.ts") },
			// The manifest names the service worker, so its file keeps its name.
			output: { entryFileNames: (chunk) => (chunk.name === "background" ? "background.js" : "assets/[name]-[hash].js") },
		},
	},
});
