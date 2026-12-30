import jsQR from "jsqr";
import { h } from "./dom";
import { code, type Code } from "./draw";

export type Pair = (phone: boolean) => void;
type Invoke = <T>(command: string, args?: object) => Promise<T>;

export function pairing(invoke: Invoke): Pair {
	return (phone) => {
		if (document.querySelector(".pairing[open]")) return;
		const close = h("button", { class: "action", type: "button" }, "Close");
		const title = phone ? "Pair with a Mac" : "Pair an iPhone or iPad";
		const status = h("p", { class: "note", role: "status" }, "Keep both devices on the same Wi-Fi network.");
		const body = h("div", { class: "pairing-body" });
		const dialog = h("dialog", { class: "pairing", "aria-label": title }, h("h2", {}, title), status, body, close);
		const previous = document.activeElement;
		let active = true;
		let camera: MediaStream | undefined;
		let timer: number | undefined;
		const stopCamera = () => { camera?.getTracks().forEach(track => track.stop()); camera = undefined; };
		const cleanup = () => {
			if (!active) return;
			active = false;
			stopCamera();
			window.clearTimeout(timer);
			document.removeEventListener("visibilitychange", visibility);
			void invoke(phone ? "cancel_receive_pairing" : "cancel_pairing").catch(() => {});
			dialog.remove();
			if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
		};
		const visibility = () => { if (document.hidden) dialog.close(); };
		close.addEventListener("click", () => dialog.close());
		dialog.addEventListener("close", cleanup);
		document.addEventListener("visibilitychange", visibility);
		document.body.append(dialog);
		dialog.showModal();
		const fail = (err: unknown) => { if (active) status.textContent = String(err); };

		if (phone) {
			void (async () => {
				try {
					status.textContent = "On your Mac, unlock Passcloud and choose Pair iPhone. Point the camera at the QR code.";
					if (!navigator.mediaDevices?.getUserMedia) throw new Error("Camera unavailable. You can still restore a backup file from the welcome screen.");
					const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: { ideal: "environment" } }, audio: false });
					if (!active) { stream.getTracks().forEach(track => track.stop()); return; }
					camera = stream;
					const video = h("video", { "aria-label": "Pairing camera", autoplay: true, playsinline: true, muted: true });
					video.muted = true;
					video.srcObject = stream;
					body.replaceChildren(video);
					await video.play();
					const canvas = document.createElement("canvas");
					const ctx = canvas.getContext("2d", { willReadFrequently: true });
					if (!ctx) throw new Error("Could not start the QR scanner.");
					const scan = async () => {
						if (!active) return;
						if (video.videoWidth && video.readyState >= 2) {
							const scale = Math.min(1, 960 / Math.max(video.videoWidth, video.videoHeight));
							const width = Math.round(video.videoWidth * scale), height = Math.round(video.videoHeight * scale);
							if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
							ctx.drawImage(video, 0, 0, width, height);
							const qr = jsQR(ctx.getImageData(0, 0, width, height).data, width, height, { inversionAttempts: "dontInvert" });
							if (qr?.data.startsWith("passcloud-pair:1:")) {
								stopCamera();
								body.replaceChildren();
								status.textContent = "Connecting. Approve the transfer on your Mac, then enter the vault’s master password here.";
								try { await invoke("receive_pairing", { qr: qr.data }); if (active) dialog.close(); } catch (err) { fail(err); }
								return;
							}
						}
						timer = window.setTimeout(() => void scan().catch(fail), 170);
					};
					await scan();
				} catch (err) { stopCamera(); fail(err); }
			})();
			return;
		}

		void (async () => {
			try {
				const [image, high] = await invoke<[Code, boolean]>("start_pairing");
				if (!active) { await invoke("cancel_pairing"); return; }
				status.textContent = "On your iPhone, open Passcloud and select Pair with a Mac. This QR expires in two minutes. Keep it private.";
				body.replaceChildren(code(image));
				let last = "waiting";
				const poll = async () => {
					const state = await invoke<string>("pairing_status");
					if (!active) return;
					if (state === "approve" && last === "waiting") {
						status.textContent = "A device scanned the QR. Approve only if your iPhone is waiting for the transfer.";
						const secret = h("input", { type: "password", autocomplete: "off", placeholder: "Recovery secret, if not saved on this Mac", "aria-label": "Recovery secret" });
						const approve = h("button", { class: "action", type: "button" }, "Approve transfer");
						approve.addEventListener("click", () => {
							approve.disabled = true;
							const value = secret.value;
							secret.value = "";
							void invoke("approve_pairing", { secret: value }).catch(err => { fail(err); approve.disabled = false; });
						});
						body.replaceChildren(...(high ? [secret, approve] : [approve]));
						approve.focus();
					} else if (state === "sent" || state === "closed") {
						body.replaceChildren();
						status.textContent = state === "sent" ? "Vault sent. Finish setup on your iPhone." : "Pairing ended. Close this window to start again.";
						return;
					}
					last = state;
					timer = window.setTimeout(() => void poll().catch(fail), 400);
				};
				await poll();
			} catch (err) { fail(err); }
		})();
	};
}
