import { defineConfig } from "vite";
import { VitePWA } from "vite-plugin-pwa";

export default defineConfig({
	build: { target: "es2022" },
	plugins: [
		VitePWA({
			registerType: "autoUpdate",
			injectRegister: false,
			includeAssets: ["apple-touch-icon.png", "icons/*.png", "icons/*.svg"],
			manifest: {
				name: "Passcloud",
				short_name: "Passcloud",
				description: "Stateless password generator. Passwords are derived on your device and never stored.",
				// `--ground` in ui/style.css, dark.
				theme_color: "#201f26",
				background_color: "#201f26",
				display: "standalone",
				start_url: "/",
				icons: [
					{ src: "/icons/icon-192.png", sizes: "192x192", type: "image/png" },
					{ src: "/icons/icon-512.png", sizes: "512x512", type: "image/png" },
				],
			},
			// Set explicitly: vite-plugin-pwa only enables these for autoUpdate when it injects the registration itself.
			workbox: {
				globPatterns: ["**/*.{js,css,html,png,ico,svg,woff2,wasm}"],
				// The app's wasm, with every import and export format in it, is over the 2 MiB default, and
				// offline use needs it.
				maximumFileSizeToCacheInBytes: 6 * 1024 * 1024,
				skipWaiting: true,
				clientsClaim: true,
			},
		}),
	],
});
