# Design System: Passcloud, terminal workspace

## 1. Visual Theme & Atmosphere

A browser-based password-manager prototype with the visual grammar of Charm: rectangular panes, command prompts, a monospace character grid, reverse-video selections, explicit focus, and compact status lines. Not a native terminal and not a Go application. Touch, pointer, keyboard, and normal browser controls remain first-class.

Desktop density 8/10; mobile density 6/10. The interface is the work, not a marketing page. No giant headlines, rounded dashboard cards, security gauges, fake boot sequence, or decorative metrics.

Source: [charm-tui skill by nq-rdl](https://github.com/nq-rdl/agent-skills/tree/main/skills/charm-tui), CC-BY-4.0. Its Lip Gloss normal-border panes, highlighted lists, adaptive layouts, and focus conventions inform this TypeScript/CSS adaptation. No Go runtime or Charm Go packages are installed.

Earlier references remain secondary: [Happai](https://www.behance.net/gallery/257941969/Happai) for contrast, [Employee Database](https://www.behance.net/gallery/220554227/Employee-Database) for aligned dense rows, and [Password Manager Mobile](https://www.behance.net/gallery/168887201/Password-Manager-Mobile-App-UXUI-Design) for single-task phone flows. Their rounded card language is superseded by this terminal direction.

Visual research: [Google Images, Charm terminal UI](https://www.google.com/search?udm=2&q=charm+terminal+ui+bubbletea+lipgloss) and [Google Images, Crush dithering](https://www.google.com/search?udm=2&q=charm+crush+terminal+dither), checked against the primary [Lip Gloss example](https://github.com/charmbracelet/lipgloss) and [Crush screen](https://github.com/charmbracelet/crush/blob/main/docs/img/main-page.png). Translate their candy-colored terminal accents, purple-black grounds, syntax colors, and quantized color ramps. Do not copy mascots, logos, or screenshots into the app.

Prototype boundary: sample records in memory only. Examples use the unchanged v3 generator with a fixed public preview key. No real authentication, encryption, sync, or autofill. Never enter real secrets.

## 2. Color Palette & Roles

Use an eccentric terminal palette, not a monochrome rose theme. This supersedes the earlier single-accent restriction. Color has a role; never substitute glow or a smooth neon gradient for it.

- **Violet charcoal** `#211F2A`, **pane plum** `#2B2738`, **input ink** `#1B1923`: canvas, title bars, and editable surfaces.
- **Warm paper** `#F7EEDD`, **dusty lilac** `#BCB4CC`, **plum rule** `#51465E`: primary text, secondary text, and square borders.
- **Lavender** `#B5A0F2`, with text/focus `#C4AFFF` and inverse ink `#231A32`: selections, primary controls, focus.
- **Candy pink** `#F091C8` and **mint** `#8EDFC2`: credential title strips, syntax/console labels, metadata and schema accents.
- **Butter amber** `#EBCB78` and **ice blue** `#8BBFEE`: design-only/review notices and schema types.

Light mode is warm paper, not sterile white: canvas `#F5EFDF`, surface `#EEE4D2`, field `#FFFAF0`, ink `#30253E`, secondary `#66566E`, rule `#B6A5BA`. Accessible dark accent text variants: lavender `#644391`, pink `#98436F`, mint `#286953`, amber `#876313`, blue `#355E9B`.

`dither.svg` is an original four-color, ordered-dither ramp with 25/50/75% transitions and hard pixel edges. It renders as a thin static band at the top of each view. No blur, translucent noise, smooth gradient, or texture beneath text, inputs, or secret output. Keep the actual mobile controls quiet and readable.

## 3. Typography Rules

Use the existing self-hosted **Atkinson Hyperlegible Mono 400** throughout. Its distinguishable characters matter for account identities and values, and its fixed-width rhythm gives the whole interface a terminal character. Fontpool is unavailable in this environment; reuse the bundled font rather than introducing an unverified family. No new font dependency.

Main headings: 23px/1.25. Secondary headings: 19px/1.3. Desktop UI: 14px/1.5; mobile body: 16px/1.5. Metadata: 11–13px. All numbers use tabular figures. Long titles and secret output wrap without horizontal page scrolling.

Use command-like paths for context and a `>` heading marker. Keep descriptions human-readable. No Inter, generic serif, gradient lettering, or giant display type.

## 4. Component Stylings

- **Geometry:** default radius 0. Buttons, fields, search, dialogs, navigation, panes, credential output, avatars, keycaps, and feedback have straight edges and 90-degree corners. Only compact `.tag` pills and numbered `.step` circles are curved. Icon glyphs may contain curves; they are not container geometry.
- **Records:** square framed list, integrated search and filters, explicit column headings. The first cell is a character cursor, not a rounded brand tile. Selection reverses lavender and ink; row focus has an inset visible outline. Arrow keys move focus, Home/End reach the boundaries, Enter opens the focused record. Pointer and touch remain equivalent.
- **Credential pane:** dark rectangular output well with a pink title strip, separate value and context, square copy/reveal controls. Never scramble, roll, or animate the secret characters.
- **Navigation:** reverse-video desktop selection and four labeled rectangular mobile touch regions. The desktop command dock is a real application-command input, never a shell. Query Lab is available from the desktop rail/dock and from `sql` / `graphql` entries in the mobile Commands dialog.
- **Forms:** visible labels, native inputs/selects/checkboxes, inline errors. At least 44px touch targets. No floating labels or ornamental field cards.
- **Feedback:** clear status text only after the action has happened. Connection and lock screens explicitly label their prototype limits.

## 5. Layout Principles

CSS Grid with dynamic viewport sizing. Desktop has a 164px rail, flexible record pane, and a 342px inspector. The top context bar and bottom command dock bracket an independently scrolling workspace. At 1150px the rail becomes compact. At 900px and below it is replaced by touch navigation and separate list/detail routes. Below 768px all content columns stack.

Use real DOM borders and title strips, not ASCII art pretending to be interactive controls. Preserve scroll and focus during in-place updates. New screens start at the top. Native dialogs manage focus. Phone navigation occupies its own grid row, never covers content. No horizontal document or pane overflow at 320px.

### SQL / GraphQL design workspace

Desktop shows an editable draft and parameters beside proposed schema guidance, followed by an illustrative results or change-review layout. Mobile uses Editor / Schema / Preview panels to avoid squeezing three columns onto a phone. SQL and GraphQL each have independent search and recipe-change drafts; switching modes preserves edits until reload.

The editor is real, but the query engine is not built. Run and Apply are disabled. State this at the top of the page and beside the results: illustrative rows are not computed from the draft. Schema names and GraphQL operations are proposed design contracts, not existing APIs.

Search is designed around record metadata only, excluding master passwords, keys, and generated values. Recipe programming is illustrated with a counter increment. Its intended future flow is Draft → Review → Apply, with explicit per-record review because changing a counter changes the resulting password. No execution, parsing, mutations, network requests, real authorization, or automatic password rotation is implemented here.

## 6. Motion & Interaction

Charm-inspired feedback is tied to real state changes, not decorative activity:

- New-screen entry: one 180ms, 6px rise/fade with `cubic-bezier(.16,1,.3,1)`. Never replay it on search, reveal, filter, or form updates.
- Selection cursor: a 180ms, 4px horizontal settle with a small spring-like overshoot. No list cascade or staggered delay before rows become usable.
- Commands dialog and actual status messages: short 180ms arrival. No false typing, fake loading, infinite spinner, or perpetual background motion.
- Buttons: restrained hover/press displacement and quick color feedback. Selected rows and navigation stay still.
- [NumberFlow](https://github.com/barvian/number-flow): retain instances for live counts, recipe counters, and changing type/unit labels. 320ms digit/layout transitions, 160ms text fades. Initial values appear immediately. Never animate editable values, secrets, or clipboard payloads.

Honor `prefers-reduced-motion`: spatial entry, cursor, dialog, and feedback effects are disabled; all content remains visible and usable. Animate only transform and opacity for spatial effects. Keep inputs mounted during live edits and preserve existing scroll behavior.

## 7. Anti-Patterns (Banned)

No general rounded UI, soft credential cards, floating tiles, CRT scanlines, neon, glow, pure-black canvas, fake uptime/security metrics, fake terminal output, simulated shell access, flashing secret values, or fake encrypted/connected states. No reset of production data or changes to deterministic derivation. No marketing hero inside the password manager.
