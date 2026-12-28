/** What is drawn rather than written: QR codes, barcodes, charts, meters and large type. Made on the device. */
import { type Child, h } from "./dom";

/** crates/passcloud-app/src/codes.rs. */
export interface Code { kind: "qr" | "barcode"; rows: string[] }
export interface Chart { kind: "sparkline" | "chart"; points: [label: string, value: number][] }
export interface Meter { percent: number; word: string; bits: number; tone: string }
export interface Character { text: string; kind: string }

function svg(tag: string, attributes: Record<string, string | number>, ...children: Node[]) {
	const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
	for (const [name, value] of Object.entries(attributes)) el.setAttribute(name, String(value));
	el.append(...children);
	return el;
}

/** Each run of dark modules in a row, as one rectangle. */
function modules(rows: string[]) {
	return rows.map((row, y) => [...row.matchAll(/1+/g)].map((run) => `M${run.index} ${y}h${run[0].length}v1h${-run[0].length}z`).join("")).join("");
}

/** Black on white whatever the theme, which is what scanners read. */
export function code({ kind, rows }: Code) {
	const width = rows[0]?.length ?? 0;
	const height = kind === "qr" ? rows.length : 1;
	return svg("svg", {
		class: `code-mark ${kind}`, viewBox: `0 0 ${width} ${height}`, role: "img", "aria-label": kind === "qr" ? "QR code" : "Barcode",
		"shape-rendering": "crispEdges", preserveAspectRatio: kind === "qr" ? "xMidYMid meet" : "none",
	}, svg("rect", { width, height, fill: "#fff" }), svg("path", { d: modules(rows), fill: "#000" }));
}

export function chart({ kind, points }: Chart): Node {
	const values = points.map(([, value]) => value);
	const low = Math.min(...values);
	const high = Math.max(...values);
	if (kind === "chart") {
		const most = Math.max(Math.abs(low), Math.abs(high)) || 1;
		return h("div", { class: "bars" }, ...points.flatMap(([label, value]) => {
			const bar = h("i", { "aria-hidden": "true" });
			bar.style.width = `${(Math.abs(value) / most) * 100}%`;
			return [h("span", { class: "dim" }, label), h("span", { class: "track" }, bar), h("span", {}, String(value))];
		}));
	}
	const across = Math.max(points.length - 1, 1);
	const y = (value: number) => (high > low ? 18 - ((value - low) / (high - low)) * 16 : 10);
	const line = values.length > 1 ? values.map((value, x) => `${(x / across) * 100},${y(value)}`).join(" ") : `0,10 100,10`;
	const last = values.at(-1) ?? 0;
	return h("span", { class: "spark" },
		svg("svg", { viewBox: "0 0 100 20", preserveAspectRatio: "none", role: "img", "aria-label": `From ${values[0]} to ${last}, between ${low} and ${high}` },
			svg("polyline", { points: line, fill: "none", stroke: "currentColor", "stroke-width": 1.5, "vector-effect": "non-scaling-stroke" })),
		h("span", {}, `${values[0]} → ${last}`));
}

export function meter({ percent, word, bits, tone }: Meter): Child {
	const fill = h("i", {});
	fill.style.width = `${percent}%`;
	return h("div", { class: `meter ${tone}`, role: "meter", "aria-label": "Strength", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": String(percent), "aria-valuetext": `${word}, about ${bits} bits` },
		h("span", { class: "track", "aria-hidden": "true" }, fill), h("span", {}, `${word}, about ${bits} bits`));
}

/** Each character big, over its place in the value. */
export function characters(all: Character[]) {
	return h("ol", { class: "large" }, ...all.map(({ text, kind }, at) =>
		h("li", { class: kind.replace(" ", "-"), "aria-label": `${at + 1}: ${kind} ${text}` },
			h("b", { "aria-hidden": "true" }, text === " " ? "␠" : text), h("span", { "aria-hidden": "true" }, String(at + 1)))));
}
