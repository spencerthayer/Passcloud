/** The app icon the user chose, and the places it can be shown. */
import { ICONS } from "./icons";

const KEY = "passcloud.icon";

/** A 64 x 64 icon as a `data:` address. */
export const picture = (icon: string) => ICONS[icon] ?? ICONS.cloudLock!;

/** The icon last worn on this device, for before the vault that holds the choice is unlocked. */
export const lastWorn = () => localStorage.getItem(KEY);

/** Draws the art large with its cells sharp, inside the margin and round corners a Dock icon has. */
export async function tile(art: string, size: number, margin = 0, radius = 0) {
	const image = new Image();
	image.src = art;
	await image.decode();
	const canvas = document.createElement("canvas");
	canvas.width = canvas.height = size;
	const context = canvas.getContext("2d")!;
	context.imageSmoothingEnabled = false;
	if (radius) {
		context.beginPath();
		context.roundRect(margin, margin, size - 2 * margin, size - 2 * margin, radius);
		context.clip();
	}
	context.drawImage(image, margin, margin, size - 2 * margin, size - 2 * margin);
	return canvas.toDataURL("image/png");
}

let worn: string | undefined;

/** Puts the icon on the page's tab, then lets the host dress whatever else is its own. */
export function wear(icon: string, host?: (icon: string, art: string) => void) {
	if (icon === worn) return;
	worn = icon;
	localStorage.setItem(KEY, icon);
	const art = picture(icon);
	for (const link of document.querySelectorAll<HTMLLinkElement>('link[rel="icon"]')) link.href = art;
	// A home screen wants it larger than a tab does.
	const touch = document.querySelector<HTMLLinkElement>('link[rel="apple-touch-icon"]');
	if (touch) void tile(art, 512).then((large) => (touch.href = large));
	host?.(icon, art);
}
