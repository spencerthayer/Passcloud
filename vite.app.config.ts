import { resolve } from "node:path";
import { defineConfig } from "vite";

/** The desktop app's window. */
export default defineConfig({
	root: "ui",
	base: "./",
	publicDir: false,
	build: { target: "es2023", outDir: resolve("dist-app"), emptyOutDir: true, assetsInlineLimit: 0 },
});
