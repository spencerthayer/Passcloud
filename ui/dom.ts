/** Building elements. Text only ever goes in as text, never as HTML. */
export type Child = Node | string | false | null | undefined;

export function h<K extends keyof HTMLElementTagNameMap>(tag: K, attributes: Record<string, string | boolean | null>, ...children: Child[]) {
	const el = document.createElement(tag);
	for (const [name, value] of Object.entries(attributes)) {
		if (value !== null && value !== false) el.setAttribute(name, value === true ? "" : value);
	}
	el.append(...children.filter((child) => child !== false && child != null));
	return el;
}

/** A button of a line. It does not take the line's own click. */
export function tool(label: string, run: () => void, name?: string) {
	const button = h("button", { class: "tool", tabindex: "-1", "aria-label": name ?? null }, label);
	button.addEventListener("click", (e) => {
		e.stopPropagation();
		run();
	});
	return button;
}

/** The color of a tag, as a mark beside what carries it. Its name says it to those who can't see it. */
export const dot = (color: string | null) => color && h("i", { class: "dot", "data-color": color, role: "img", "aria-label": `${color} tag` });
