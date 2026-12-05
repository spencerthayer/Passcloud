# Design System: Passcloud, the recipe library

## 1. Visual Theme & Atmosphere

An original application interface, not a marketing page or a replica of the references. Keep Charm's legible commands, visible focus, and explicit state. Replace its literal terminal frames with a dense record library and a tactile credential panel.

Desktop density 8/10; mobile density 6/10; layout variance 4/10; motion 2/10. The work is the first screen. No hero, stock photography, security score, ornamental dashboard, or giant blank inspector.

Three references inform different decisions, not copied assets:
- [Happai, Daria Po](https://www.behance.net/gallery/257941969/Happai): strong contrast between an expressive primary surface and restrained supporting controls; generous curvature belongs only to the credential surface.
- [Employee Database, Yana Abdulaeva](https://www.behance.net/gallery/220554227/Employee-Database): compact aligned rows, column-level hierarchy, explicit filters, and selection. The duplicate supplied URL represents one reference.
- [Password Manager Mobile App, Alina Zasikina](https://www.behance.net/gallery/168887201/Password-Manager-Mobile-App-UXUI-Design): single-task phone routes, direct copy controls, and reachable navigation. Do not inherit its security-score gauge, biometric login, subscriptions, or stored-password-only model.

Prototype boundary: all records are labeled sample data, held in memory only. Generated examples use the unchanged v3 generator with an explicit fixed preview key. This is not an encrypted vault. There is no real unlock, sync, or autofill. Do not invite real passwords into the prototype.

## 2. Color Palette & Roles

One brand accent, muted rose. Keep the Charm ancestry without neon, multi-accent gradients, or glow.

- **Archive charcoal** `#18191B`: app canvas, never pure black.
- **Raised charcoal** `#202123`: navigation and record surfaces.
- **Focused graphite** `#292A2D`: hover and focused structural surfaces.
- **Quiet rule** `#393A3F`: structural separators, not a box around every label.
- **Chalk** `#F4F2F3`: primary text.
- **Silver** `#B1AFB5`: supporting text.
- **Muted rose** `#D6A5BE`: primary action, selection marker, and credential panel. Dark-mode text and focus outlines use this rose; light-mode text and focus use its deeper shade `#80526B`. Its HSL saturation is below 80%.
- **Rose ink** `#30212B`: text on rose. Stored/derived states use icons, explicit words and borders, not additional brand colors.

Light mode uses the same accent and hierarchy with canvas `#F4F2F3`, surface `#FFFFFF`, rule `#D7D3D7`, ink `#252329`, supporting ink `#625B65`, and rose-panel ink `#30212B`. Rose text uses `#80526B` rather than the pale panel fill. Appearance may follow the OS.

## 3. Typography Rules

Reuse the repository's self-hosted **Switzer 400/500** for navigation, headings and prose, and **Atkinson Hyperlegible Mono 400** for secrets, inputs, commands, counts, dates, and version numbers. Fontpool was unavailable in this environment; these files already exist in the repository. No new font or font dependency is installed.

- Main heading: 30px/1.12, 500, tracking -0.035em; 28px on phone.
- Record heading: 23px/1.2, 500.
- Body: 14px/1.5 desktop, 16px/1.5 mobile; prose maximum 60ch.
- Metadata: 12px desktop and supporting mobile labels; mobile record descriptions 14px. Keep primary mobile content at 16px.
- Credential output: 23px/1.4; no artificial spacing in copied values.
- All dense numbers use monospace and tabular figures.
- No Inter, generic serifs, all-caps walls, oversized numbers standing in for content, or gradient text.

## 4. Component Stylings

- **Navigation:** narrow charcoal rail on desktop, labeled 4-action bottom navigation on phone. One selected state: rose ink and a short left marker, not a filled rainbow of items.
- **Record library:** aligned site, identity, origin and recipe columns on desktop; meaningful two-line rows on phone. A single divider per row. Rows are actual named buttons; no nested interactive controls. Hover changes surface, selection adds a rose rail.
- **Credential cassette:** one tactile rose surface for the selected derived value. Radius 20px, no shadow or glow. Label, masked value, reveal action, and a primary copy action. An input trace below it explains reproducibility using real recipe inputs, never a security score.
- **Buttons:** 8px radius. Primary rose, secondary neutral, tertiary text. Press translates 1px down. Desktop controls at least 32px high; touch targets at least 44px. Focus outlines remain visible.
- **Fields:** persistent label above an inset neutral input; error below it, tied with aria-describedby. No disappearing floating labels. Recipe controls are compact groups, not independent cards.
- **Terminal dock:** integrated lower strip on desktop with two sanitized activity lines and a real app-command input. No shell privileges. No secrets in logs. On mobile, open a dedicated Commands dialog only on request.
- **Dialogs:** native dialog with a visible close control and browser-managed focus. Full-width phone action rows remain separate from content. Errors are inline. Loading uses reserved space and short text, not a decorative spinner.
- **Empty state:** name the reason and offer an actual action: clear filters or add a sample record. Never fabricate account counts or metrics.

## 5. Layout Principles

CSS Grid for the page. A 164px desktop rail and a flexible workspace. The library occupies the wider column; its inspector is 342px and contains only useful fields. A compact top toolbar and terminal dock bracket an independently scrolling workspace. The command input stays visible without covering content.

Below 1150px the rail collapses to an icon strip while retaining accessible labels. At 900px and below the library becomes one column; detail and editing become separate routes. Below 768px all content columns collapse. A phone is not a reduced spreadsheet: no sideways tables, permanent command log, or hidden clipped action row.

Use a 48px desktop row minimum with 8px vertical padding; mobile records are at least 72px with 12px padding. No percentage width hacks. Use dynamic viewport heights, intrinsic field groups, safe-area padding, and a dedicated in-flow mobile navigation grid row rather than controls covering content. Long values wrap or truncate only where the complete value has a detail route. No horizontal document overflow at 320px.

## 6. Motion & Interaction

Short control feedback only; no list-entry animation or cascade delaying access to records. Keep search inputs and recipe controls mounted during live updates. Use the native input caret, not a simulated terminal animation. No perpetual dashboard motion, rotating backgrounds, parallax, or noise filters. Respect reduced motion: everything stays visible and still.

Use [NumberFlow](https://github.com/barvian/number-flow) for live record totals, filter and collection counts, recipe counters, and the generator's numeric size with changing type/unit text. Keep the component instances across updates so values roll rather than restart. Use 320ms eased digit/layout transitions and 160ms text fades, respect the OS reduced-motion preference, and show initial values immediately. No count-up from zero or fabricated intermediate values. Never animate passwords, PINs, stored content, editable inputs, or clipboard payloads. NumberFlow is a mockup-only development dependency; arbitrary headings remain plain text.

Search, filters, selection, preview generation, editor changes, appearance, terminal commands and navigation work inside this demo. All edits reset on reload. Copy reports success only after the browser accepts the write. Visual unlock and sync previews explicitly state that no real security or external connection is implemented.

## 7. Anti-Patterns (Banned)

No emojis, neon, outer glows, purple/blue gradients, pure-black canvas, custom cursors, serif software headings, decorative equal-card grids, invented metrics, performance claims, fake success logs, default biometric unlock, or fabricated production readiness.

No copied artwork, photographs, logos, prose or code from the references. No marketing hero inside a password manager. No typing animation pretending a command ran. No secret in autocomplete/history. No invisible overflow masking. No reset of production storage or changes to existing derivation output.
