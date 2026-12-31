/** Puts an app icon on the extension's toolbar button. */
export async function dressToolbar(art: string) {
	const bitmap = await createImageBitmap(await (await fetch(art)).blob());
	const imageData: Record<number, ImageData> = {};
	for (const size of [16, 32, 64]) {
		const context = new OffscreenCanvas(size, size).getContext("2d")!;
		// The art is 64 across: smaller sizes average its cells rather than drop them.
		context.imageSmoothingEnabled = size < bitmap.width;
		context.drawImage(bitmap, 0, 0, size, size);
		imageData[size] = context.getImageData(0, 0, size, size);
	}
	await chrome.action.setIcon({ imageData });
}
