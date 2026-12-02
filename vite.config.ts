import { defineConfig } from "vite";
import { VitePWA } from "vite-plugin-pwa";

export default defineConfig({
	build: { target: "es2022" },
	plugins: [
		VitePWA({
			registerType: "autoUpdate",
			injectRegister: false,
			includeAssets: ["favicon.ico", "apple-touch-icon.png", "icons/*.png"],
			manifest: {
				name: "Passcloud",
				short_name: "Passcloud",
				description: "Stateless password generator. Passwords are derived on your device and never stored.",
				theme_color: "#37474f",
				background_color: "#12171c",
				display: "standalone",
				start_url: "/",
				icons: [
					{ src: "/icons/icon-192.png", sizes: "192x192", type: "image/png" },
					{ src: "/icons/icon-512.png", sizes: "512x512", type: "image/png" },
				],
			},
			// Set explicitly: vite-plugin-pwa only enables these for autoUpdate when it injects the registration itself.
			workbox: { globPatterns: ["**/*.{js,css,html,png,ico,svg}"], skipWaiting: true, clientsClaim: true },
		}),
	],
});
