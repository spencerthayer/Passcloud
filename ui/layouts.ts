/**
 * The layouts of a saved view besides a list and a table: crates/passcloud-app/src/layout.rs says which
 * records, in which order and groups. This only draws them.
 */
import { type Child, dot, h, tool } from "./dom";

export interface Card {
	lines?: { text: string; id: string | null }[];
	image?: string;
	day?: string;
	tone: string;
	depth: number;
	color: string | null;
}
export interface Row extends Card { id: string; group: string; title: string; side: string; kind: string; login?: string; selected: boolean; cells: string[] }
export interface Layout {
	kind: "gallery" | "kanban" | "calendar" | "tree" | "timeline" | "graph" | "map";
	note: string;
	lanes: string[];
	folders: { path: string; name: string; depth: number }[];
	today: string;
}

export interface Actions {
	/** A record was picked. */
	choose(row: Row): void;
	/** Goes to a record another links to. */
	open(id: string): void;
	move(id: string, lane: string): void;
	picture(id: string, about: string): Node;
}

/** One record, as an option that a click or tap picks. `place` tells its lines apart where it has several. */
function entry(row: Row, place: number, kind: string, actions: Actions, ...children: Child[]) {
	const el = h("div", {
		class: `entry ${kind}`, role: "option", id: `row-${row.id}-${place}`, "aria-selected": String(row.selected),
		"data-row": row.id, "data-tone": row.tone || null,
	}, ...children);
	el.addEventListener("click", () => actions.choose(row));
	return el;
}

const title = (row: Row) => h("span", { class: "title" }, dot(row.color), row.title);
const side = (row: Row) => h("span", { class: "side" }, row.side);
const header = (text: string) => h("div", { class: "group", role: "presentation" }, text);

/** Rows that share a group, in order. */
function grouped(rows: Row[]) {
	const all: [group: string, rows: [Row, number][]][] = [];
	rows.forEach((row, at) => {
		if (all.at(-1)?.[0] !== row.group) all.push([row.group, []]);
		all.at(-1)![1].push([row, at]);
	});
	return all;
}

function gallery(rows: Row[], actions: Actions): Child[] {
	return grouped(rows).flatMap(([group, members]) => [
		group !== "All" && header(group),
		h("div", { class: "cards", role: "presentation" }, ...members.map(([row, at]) =>
			entry(row, at, "card", actions,
				h("span", { class: "shot", "aria-hidden": row.image ? null : "true" },
					row.image ? actions.picture(row.image, `Picture of ${row.title}`) : h("b", {}, [...row.title][0]?.toUpperCase() ?? "")),
				title(row), side(row),
				...(row.lines ?? []).map((line) => h("span", { class: "detail" }, line.text))))),
	]);
}

function kanban(rows: Row[], lanes: string[], actions: Actions): Child[] {
	const columns = lanes.map((lane, at) => {
		const members = rows.map((row, place) => [row, place] as const).filter(([row]) => row.group === lane);
		const column = h("div", { class: "lane", role: "group", "aria-label": `${lane}, ${members.length}`, "data-lane": lane },
			h("div", { class: "group", role: "presentation" }, `${lane} ${members.length}`),
			...members.map(([row, place]) => {
				const move = (to: number, sign: string) => lanes[to] !== undefined &&
					tool(sign, () => actions.move(row.id, lanes[to]!), `Move ${row.title} to ${lanes[to]}`);
				const card = entry(row, place, "card", actions, title(row), side(row),
					h("span", { class: "moves" }, move(at - 1, "‹"), move(at + 1, "›")));
				card.draggable = true;
				card.addEventListener("dragstart", (e) => e.dataTransfer!.setData("text/x-passcloud-record", row.id));
				return card;
			}));
		column.addEventListener("dragover", (e) => {
			if (!e.dataTransfer?.types.includes("text/x-passcloud-record")) return;
			e.preventDefault();
			column.toggleAttribute("data-over", true);
		});
		column.addEventListener("dragleave", (e) => { if (!column.contains(e.relatedTarget as Node | null)) column.removeAttribute("data-over"); });
		column.addEventListener("drop", (e) => {
			e.preventDefault();
			column.removeAttribute("data-over");
			const id = e.dataTransfer!.getData("text/x-passcloud-record");
			if (id) actions.move(id, lane);
		});
		return column;
	});
	return [h("div", { class: "board", role: "presentation" }, ...columns)];
}

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** A month as weeks from Monday, with a mark on each day that has something. */
function month(members: [Row, number][], today: string, actions: Actions) {
	const first = members[0]![0].day!.slice(0, 8);
	const [year, number] = first.split("-").map(Number) as [number, number];
	const starts = (new Date(Date.UTC(year, number - 1, 1)).getUTCDay() + 6) % 7;
	const days = new Date(Date.UTC(year, number, 0)).getUTCDate();
	const cells = Array.from({ length: starts }, () => h("span", { class: "day blank" }));
	for (let day = 1; day <= days; day++) {
		const date = `${first}${String(day).padStart(2, "0")}`;
		const due = members.filter(([row]) => row.day === date).map(([row]) => row);
		const tone = due.find((row) => row.tone === "bad")?.tone ?? due.find((row) => row.tone === "warn")?.tone;
		const cell = h("span", { class: "day", "data-today": date === today, "data-due": due.length > 0, "data-tone": tone ?? null }, h("b", {}, String(day)),
			...due.slice(0, 2).map((row) => h("span", { class: "what" }, row.title)), due.length > 2 && h("span", { class: "more" }, `+${due.length - 2}`));
		if (due.length) cell.addEventListener("click", () => actions.choose(due[0]!));
		cells.push(cell);
	}
	// The days repeat what is listed under them, so only the list is read out.
	return h("div", { class: "month", "aria-hidden": "true" }, ...WEEKDAYS.map((name) => h("span", { class: "weekday" }, name)), ...cells);
}

function calendar(rows: Row[], today: string, actions: Actions): Child[] {
	return grouped(rows).flatMap(([group, members]) => [
		header(group),
		month(members, today, actions),
		...members.map(([row, at]) => entry(row, at, "row", actions, side(row), title(row))),
	]);
}

function tree(rows: Row[], folders: Layout["folders"], actions: Actions): Child[] {
	const lines = (path: string, depth: number) => {
		const inside = rows.map((row, at) => [row, at] as const).filter(([row]) => row.group === path);
		return inside.map(([row, at], i) => {
			const el = entry(row, at, "row leaf", actions, h("span", { class: "branch", "aria-hidden": "true" }, i + 1 < inside.length ? "├─" : "└─"), title(row), side(row));
			el.style.setProperty("--depth", String(depth));
			return el;
		});
	};
	const folder = (name: string, depth: number) => {
		const el = h("div", { class: "folder", role: "presentation" }, h("span", { "aria-hidden": "true" }, "▾ "), name);
		el.style.setProperty("--depth", String(depth));
		return el;
	};
	const unfiled = lines("No folder", 1);
	return [
		...folders.flatMap(({ path, name, depth }) => [folder(name, depth), ...lines(path, depth + 1)]),
		unfiled.length > 0 && folder("No folder", 0),
		...unfiled,
	];
}

function timeline(rows: Row[], actions: Actions): Child[] {
	return grouped(rows).flatMap(([day, members]) => [
		header(day),
		...members.map(([row, at]) => entry(row, at, "row event", actions, h("span", { class: "branch", "aria-hidden": "true" }, "●"), side(row), title(row))),
	]);
}

/** Box-drawn lines under each record, each leading to the record at its other end. */
function linked(row: Row, actions: Actions) {
	return (row.lines ?? []).map(({ text, id }) => {
		const el = h("button", { class: "edge", tabindex: "-1" }, text);
		el.addEventListener("click", (e) => {
			e.stopPropagation();
			if (id) actions.open(id);
		});
		return el;
	});
}

function graph(rows: Row[], actions: Actions): Child[] {
	return grouped(rows).flatMap(([group, members]) => [
		header(group),
		...members.map(([row, at]) => entry(row, at, "node", actions, h("span", { class: "head" }, title(row), side(row)), ...linked(row, actions))),
	]);
}

function map(rows: Row[], actions: Actions): Child[] {
	return rows.map((row, at) => entry(row, at, "node", actions, h("span", { class: "head" }, title(row)),
		...(row.lines ?? []).map((line) => h("span", { class: "detail" }, line.text))));
}

export function layout(rows: Row[], { kind, note, lanes, folders, today }: Layout, empty: string, actions: Actions): Child[] {
	const draw = () => {
		switch (kind) {
			case "gallery": return gallery(rows, actions);
			case "kanban": return lanes.length ? kanban(rows, lanes, actions) : [];
			case "calendar": return calendar(rows, today, actions);
			case "tree": return tree(rows, folders, actions);
			case "timeline": return timeline(rows, actions);
			case "graph": return graph(rows, actions);
			case "map": return map(rows, actions);
		}
	};
	// A board and a tree show their empty columns and folders.
	const bare = !rows.length && (kind === "kanban" ? !lanes.length : kind === "tree" ? !folders.length : true);
	return [note && h("p", { class: "note layout-note" }, note), bare && !note && h("p", { class: "none" }, empty), ...draw()];
}
