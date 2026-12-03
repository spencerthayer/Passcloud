# Passcloud v4: product and design spec

Status: draft for review, written 2026-12-02 from a design interview.
Working name stays "Passcloud" until the rebrand decision in [§10](#10-rebrand).

## 1. Product in one paragraph

A password manager that looks and works like 1Password or Codebook (unlock, search, list, detail, copy, autofill) but keeps the Passcloud rule: **secrets are derived, not stored**. The vault stores encrypted *metadata* (titles, sites, usernames, tags, recipes, notes). Each secret is recomputed on the device from the master password and its recipe. If a secret cannot be derived (a TOTP seed, a password a site assigned, a card number), the user may store it, and the UI marks it as a stored secret everywhere it appears.

## 2. Decisions from the interview

| Topic | Decision |
|---|---|
| Mental model | Hybrid: a vault of items with a search bar that also generates for sites not in the vault. Stored metadata is encrypted with standard crypto; secrets are derived. The user picks per field whether a value is derived or stored. |
| Platforms | One TypeScript/Svelte UI. Web PWA, browser extension, and Tauri 2 shells for macOS, Windows, Linux, iOS, Android. Phone and desktop are equal priorities. |
| Look | Precision tool, in the style of Linear and Raycast: dense, keyboard-first, crisp. Follows the system light/dark setting. |
| Item kinds | All: logins, security questions, PINs, throwaway identities, derived keys (SSH, tokens, seeds), and encrypted notes. Items are composed of fields; each field is Derived or Stored. |
| Non-derivable secrets | Allowed, encrypted, visibly flagged as a stored secret with a warning. |
| Sync | An encrypted export file, plus regular sync to git (pass-style, as in instantCLI), a chosen folder (iCloud Drive, Dropbox, Syncthing), and Google Drive. |
| Git layout | One encrypted file per item with random-ID filenames. The remote learns neither site names nor item count by name. The app resolves conflicts per item. |
| Unlock | Always type the master password. No key is persisted on any device. Auto-lock when idle. |
| Autofill | Full: browser extension (Chrome, Firefox, Safari), iOS and Android system AutoFill, and a desktop global hotkey palette. |
| Organization | Tags, favorites, smart lists, multiple vaults. Vaults can share one git repo or use one repo each; the user picks. |
| Migration | Import from 1Password, Bitwarden, and browser CSV as flagged stored secrets, plus a rotation queue that replaces each with a derived password. |
| Health | Local checks only. No network. |
| Compatibility | v3 derivation is frozen. Every existing password stays identical. New features add new derivation kinds and never change old outputs. |
| Layout | Three panes on desktop (sidebar, list, detail), with a ⌘K command palette. Collapses to list → detail on phone. |
| Brand | Open to a full rebrand: name and mark. |
| UI framework | Svelte 5. |
| Process | This spec and a phase-1 plan, reviewed before phase 1 is built. |

Non-negotiable: everything v3 does today keeps working, with the same outputs. See [§9](#9-v3-parity-checklist).

## 3. Information architecture

```
Lock screen ──unlock──▶ Vault
                          ├─ Sidebar: Vaults · All items · Favorites · Tags · Smart lists · Health
                          ├─ List: search, sort, filtered items
                          ├─ Detail: fields, copy, reveal, large type, edit
                          ├─ ⌘K palette: search, actions, "Generate for <site>"
                          └─ Settings: vaults, sync, security, appearance, import/export, about
```

### 3.1 Screens

**Lock.** Vault picker (when there is more than one), a master password field, and the fingerprint words, which fade in once Argon2id finishes (it runs in a Web Worker). There is no "remember me". A different-master warning appears when the key-check value does not decrypt: "This vault was created with a different master password. Your fingerprint words are *x y*."

**Sidebar.** Vault switcher at the top. Below it: All items, Favorites, Recently used, then Tags (collapsible), then Smart lists: Stored secrets, Rotation due, Weak recipes, Rotation queue (imports), Duplicates. A Lock button and a sync status dot sit at the bottom.

**List.** A search field at the top on desktop and at the bottom on phone, for thumb reach. Rows show a monogram avatar (letter plus a hue hashed from the site, with no network favicon fetch), the title, a secondary line (username or site), and badges: ★, a stored-secret dot, rotation due. Sort by title, recently used, or recently changed. j/k and ↑/↓ move the selection; Enter focuses the detail.

**Detail.** The header shows the avatar, title, site link, tags, and a favorite toggle. Each field is a row: label · value in mono, masked by default · actions (copy, reveal, large type). Derived fields carry a `Derived` badge and a recipe summary, e.g. `16 chars · a-Z 0-9 !@# · #1`. Stored secrets carry an amber `Stored` badge. The footer shows created and changed dates, version history, and the item ID (for git debugging).

**Editor.** Edits happen in place in the detail pane, not in a modal. Templates pre-fill fields. Each field has a Derived ⇄ Stored segmented toggle. Derived fields show a recipe editor (type, length, counter, yearly, charset options) with a live preview. Changing a recipe on a saved item shows a diff, "This changes the password. Old: ••••7Q, new: ••••xP", and requires confirmation. The previous recipe is kept in history, so the old password stays viewable during a site's change-password flow.

**Command palette (⌘K).** Fuzzy search over items and actions. If the query looks like a site with no match, the first row is **Generate for example.com**: an ephemeral derived password with the default recipe, copyable at once, plus **Save as item**. This keeps v3's calculator flow one keystroke away.

**Settings.** Vaults (create, rename, choose a sync target), Sync (targets, status, last error, conflict log), Security (auto-lock timeout, clipboard clear time, lock on background, reveal behavior), Appearance (system, light, or dark; accent; density), Import/Export, and About (security model, fingerprint, version, self-hosting).

### 3.2 Responsive behavior

Container queries drive the layout, not viewport media queries, so the same components work in the extension popup, a phone, and a 1920px window.

| Width of app container | Layout |
|---|---|
| ≥ 1100px | Three panes: sidebar 240px · list 340px · detail flexible |
| 720–1099px | Sidebar collapses to a 56px icon rail · list · detail |
| < 720px | Single column with push navigation: list → detail. Sidebar becomes a sheet. Bottom search bar. View Transitions between levels. |
| Extension popup (380×600) | Compact single column, prefiltered to the active tab's site, with a Fill action |

Density follows the pointer: `pointer: coarse` sets 44px minimum targets and a 16px base; `pointer: fine` sets 32px rows and a 13–14px base.

## 4. Visual design system

Direction: a precision tool. Quiet chrome, information-dense, with color used only to carry meaning.

- **Color.** OKLCH tokens defined with `light-dark()` under `color-scheme: light dark`. Neutrals are slightly cool, with 3 surface layers and 2 rule weights. One brand accent (set by the rebrand; user-adjustable hue). Semantic colors: `derived` (accent family), `stored-secret` (amber), `danger` (red), `success` (green). Body text contrast ≥ 7:1; UI boundaries ≥ 3:1.
- **Type.** Inter Variable for UI, with tabular figures and `ss01`/`cv11` for unambiguous letterforms. Atkinson Hyperlegible Mono for every secret value, kept from v3 because it separates `I l 1 | O 0`. Both self-hosted (CSP `font-src 'self'`).
- **Shape.** Radius 6px on controls, 10px on panels and sheets. 1px hairlines. Elevation through surface lightness, not drop shadows, except on the palette and sheets, which get one soft shadow and a backdrop blur.
- **Motion.** 120ms for hovers and presses, 200ms for panes and sheets, ease-out. View Transitions for list → detail on phones. Every animation honors `prefers-reduced-motion`.
- **Iconography.** One stroke icon set (Lucide, tree-shaken SVG, 1.5px stroke) and a new mark from the rebrand.
- **States.** Every interactive element has rest, hover, active, focus-visible, disabled, and loading states. Disabled styling never relies on opacity alone.
- **Accessibility.** WCAG 2.2 AA. Full keyboard operation. Masked values are announced as "password, hidden". Copy announces "Copied, clears in 30 seconds" through a live region.

## 5. Data model

```ts
type ItemId = string;          // 128-bit random, base32, also the filename
type Hlc = string;             // hybrid logical clock "wallMs:counter:deviceId", for merge order

interface Item {
  id: ItemId;
  template: "login" | "pin" | "note" | "security-questions" | "identity" | "ssh-key" | "token" | "seed" | "card" | "custom";
  title: string;
  site?: string;               // normalized with v3 normalizeSite
  tags: string[];
  favorite: boolean;
  fields: Field[];
  created: Hlc;
  updated: Hlc;
  lastUsed?: number;           // device-local; not synced
  history: ItemRevision[];     // previous field sets, capped (default 20)
  deleted?: true;              // tombstone, kept 90 days for non-git targets
}

interface Field {
  id: string;
  label: string;
  kind: "text" | "url" | "username" | "email" | "password" | "pin" | "words" | "answer" | "ssh-key" | "token" | "seed" | "totp" | "note" | "number";
  mode: "derived" | "stored";
  secret: boolean;             // stored + secret = flagged "Stored secret"
  value?: string;              // only when mode = "stored"
  recipe?: Recipe;             // only when mode = "derived"
}
```

A derived field's recipe is **self-contained**: it snapshots the `site` and `login` it derives from. Renaming an item or editing its username field never silently changes a password. When they diverge, the UI shows "Derived from github.com · spencer" and offers to re-bind, which counts as a recipe change and needs confirmation.

### 5.1 Recipes

`Recipe = V3Recipe | AnswerRecipe | IdentityRecipe | KeyRecipe`.

- **`V3Recipe`** is exactly v3's `SiteConfig` (`site, login, counter, type, length, yearly, unique, alpha, numeric, separateLookalikes, special, extended`) plus an optional pinned `year`. It is computed by the unchanged `generate()`. Types: password, PIN, username, phrase, pronounceable, diceware.
- **New kinds**, each with its own domain-separated context and frozen by test vectors when it ships:
  - `answer`: security-question answers. Context `["passcloud/answer/1", site, login, normalize(question), counter]`, output as pronounceable words. The question text is stored; the answer is derived.
  - `identity`: throwaway username, email local part, birthday, and postal code for sign-ups. Context `["passcloud/identity/1", site, counter, facet]`.
  - `ssh-key`: Ed25519 key from a 32-byte seed `HMAC(masterKey, ["passcloud/ssh-ed25519/1", label, counter])`, exported in OpenSSH private and public formats. Uses `@noble/curves`.
  - `token`: random-looking API or secret token (hex, base32, base64url; 128–512 bits).
  - `seed`: BIP-39 mnemonic (12 or 24 words). Marked "Advanced", with a warning that anyone who learns the master password can recreate the seed.

### 5.2 Stored secrets

Stored values are encrypted like all other item data. They are flagged because they break the "nothing to steal" property: the vault file plus the master password reveals them, whereas derived secrets need the master password alone. Flags appear on the field, the list row, the Stored secrets smart list, and the health score. TOTP fields store the seed and show the live 6-digit code with a countdown ring.

## 6. Cryptography and storage format

Unchanged from v3: `masterKey = Argon2id(master, "passcloud.v3.master", t=3, m=64MiB, p=1)`, `subkey = HMAC-SHA256`, and the fingerprint words.

New in v4:

- **Vault key** `= HMAC(masterKey, "passcloud-v4/vault/" + vaultId)`, used as an AES-256-GCM key. Nothing is wrapped or stored, so any device with the master password and the vault ID can open the vault.
- **Vault header** `vault.json` (plaintext): `{format: "passcloud-vault", version: 4, vaultId, check}`. `check` is the AES-GCM encryption of a fixed canary. It detects a wrong master password before any item is touched, which carries over v3's "won't overwrite a vault made with another master password" protection.
- **Item file** `items/<itemId>.pc` = `{v: 4, iv, ct}`, where `ct = AES-256-GCM(vaultKey, iv, pad(JSON(item)))` with `AAD = "passcloud-item-v4|" + vaultId + "|" + itemId`. The AAD prevents swapping or replaying a file under another ID or vault. Padding rounds plaintext up to a multiple of 512 bytes, so file sizes don't hint at the contents.
- **Vault metadata** `items/<random>.pc` with `template: "_meta"` holds the encrypted vault name, tag colors, and settings that should sync, so the git remote learns no names.
- **Export archive** `.passcloud`: a single JSON file `{format: "passcloud-archive", version: 4, header, items: {id: file}}`. Same ciphertexts, so import is a merge.
- **Legacy import**: v3 `passcloud.vault` from localStorage and v3 export files become Login items with identical `V3Recipe`s. A test proves each migrated item derives the same password as v3.

### 6.1 Merge rules

Each item merges independently, with last writer wins by `updated` HLC. The losing version is appended to `history`, so no edit is silently lost. Deletions are tombstones (the git backend may `git rm` after a sync both sides have acknowledged). When two devices change the same item, the conflict log in Settings → Sync lists it with "keep mine / keep theirs".

## 7. Sync

A `VaultStore` interface (`list`, `read`, `write`, `remove`, optional `history`) over a directory of opaque files. Backends:

| Backend | Web PWA | Extension | Tauri desktop | Tauri mobile |
|---|---|---|---|---|
| Local (IndexedDB / app data dir) | ✓ | ✓ | ✓ | ✓ |
| Export / import `.passcloud` | ✓ | ✓ | ✓ | ✓ |
| Folder (iCloud Drive, Dropbox, Syncthing) | Chromium only (File System Access) | – | ✓ | iOS Files / Android SAF |
| Google Drive (`drive.file` scope, OAuth PKCE) | ✓ | ✓ | ✓ | ✓ |
| Git (HTTPS + token, or system git with SSH) | – (git servers send no CORS headers) | – | ✓ system git, falling back to isomorphic-git through the Tauri HTTP plugin | ✓ isomorphic-git through the Tauri HTTP plugin |

**Git specifics.** The repo holds `vault.json` and `items/*.pc`. Commit messages are generic (`sync`), and the commit author is configurable (default `passcloud <noreply>`). Multiple vaults go either in subfolders of one repo (`<vaultId>/…`) or one repo each; the user picks per vault. Pull happens on unlock, then every 5 minutes while unlocked and on change (debounced 10s); push follows a local commit. Merge happens at the item level in the app, never with textual git merges of ciphertext.

**Credentials.** Git tokens and Google refresh tokens are stored secrets of the device. They live in a device-local item encrypted under the vault key and are decrypted only while unlocked. They are never synced.

**Network policy.** The web build's CSP stays `connect-src 'self'` unless the user enables Google Drive, which requires a build or host that allows `https://www.googleapis.com` and `https://oauth2.googleapis.com`. Generating and unlocking never touch the network.

## 8. Platforms, security hygiene, autofill

- **Tauri 2** wraps the same Vite build. Native extras: global shortcut (⌥Space opens a quick palette window), concealed clipboard (macOS `org.nspasteboard.ConcealedType`, Windows `ExcludeClipboardContentFromMonitorProcessing`, Android `EXTRA_IS_SENSITIVE`), screenshot blocking on mobile (`FLAG_SECURE`, iOS app-switcher blur), and file system and git access. Argon2id may run natively for speed, but only with output pinned to the same test vectors.
- **Browser extension** (Chrome and Firefox MV3, Safari via the Web Extension converter): the compact popup, prefiltered by the tab's site, with Fill for username and password. Permissions stay `activeTab` + `scripting`.
- **OS autofill.** iOS Credential Provider extension and Android AutofillService. These run in constrained processes (iOS extensions get ~120MB), so they unlock with the master password inside the extension. Risk: 64MiB Argon2id in a WebView inside that memory limit. The fallback is a native Swift/Kotlin port of `core/` checked against the shared vectors.
- **Desktop hotkey palette.** It searches items and copies the secret with auto-clear. Typing into other apps needs accessibility permission and is a later option.
- **Session.** The key lives only in memory. Auto-lock defaults to 5 minutes idle and is configurable. Mobile also locks when backgrounded (optional). Lock zeroes key buffers (best effort in JS) and drops decrypted items.
- **Clipboard.** Cleared after 30 seconds by default (configurable, 10s to 5 min), only if the clipboard still holds the copied value.

## 9. v3 parity checklist

Every item below ships in phase 1 with unchanged outputs:

- [ ] All six types: Password (8, 12, 16, 24, 32, 64), PIN (4, 6, 8), Username, Phrase, Pronounceable, Diceware (4–8)
- [ ] Counter, yearly rotation, and year override
- [ ] Character options: letters, digits, symbols, extended, no repeats, keep look-alikes apart
- [ ] Site normalization (`https://www.GitHub.com/login` → `github.com`) with a "Generating for github.com" hint, and case-insensitive logins
- [ ] Fingerprint words (shown, explained, copyable)
- [ ] Show/hide, copy with 30-second clipboard clear, and extension Fill
- [ ] Saved site settings: now items, with no password stored
- [ ] Encrypted export/import, and v3 backups still import
- [ ] Never overwrite data made with a different master password without explicit discard
- [ ] Offline PWA, installable, strict CSP, self-hostable on Cloudflare static assets
- [ ] The v3 spec vectors in `test/core.test.ts` pass unchanged

## 10. Rebrand

Pick one (trademark and domain checks are still to do). Each is shown with its mark concept:

| Name | Idea | Mark concept |
|---|---|---|
| **Derive** | Passwords are derived, not kept | A lowercase ∂ (partial derivative) in a rounded square |
| **Unvault** | The vault that doesn't hold your secrets | An open vault door with nothing behind it |
| **Keyless** | Nothing to steal | A key outline with a missing bit |
| **Recall** | You recompute rather than retrieve | Circular arrow forming a "R" |
| **Formula** | Same inputs, same password, anywhere | `f(x)` set in the mono face |
| **Echo** | Type the same, get the same back | Two concentric arcs |
| **Nullvault** | Zero stored secrets | ∅ inside a shield |
| **Passcloud** (keep) | Existing users and repo | Refined cloud-lock |

Until a name is chosen, the brand lives in one module (`src/app/brand.ts`) plus `public/icons/`, so the rename is a contained change.

## 11. Phases

| Phase | Scope | Exit criteria |
|---|---|---|
| **1. Foundation (web + extension)** | Svelte 5 app; v4 item model, encryption, and local store; v3 migration; lock screen; three-pane responsive shell; list, search, detail, and editor with Derived/Stored fields for all v3 types; templates Login, PIN, Note, Custom; tags, favorites, Recently used, and Stored secrets lists; ⌘K palette with Generate-for; settings; `.passcloud` export/import; light/dark design system; rebuilt extension popup | Parity checklist green; v3 vectors unchanged; migration identity test; visual check at 320/390/768/1280/1920 in light and dark |
| **2. Item kinds and health** | answer, identity, ssh-key, token, seed recipes with frozen vectors; TOTP; Health view and smart lists; importers (1Password `.1pux`/CSV, Bitwarden JSON, Chrome/Safari CSV); rotation queue using `/.well-known/change-password` | New vectors pinned; import fixtures round-trip |
| **3. Desktop and sync** | Tauri 2 desktop shells; folder and git sync; multiple vaults (shared repo or one repo each); conflict log; hotkey palette; concealed clipboard | Two-device sync test through a bare git repo and through a folder |
| **4. Mobile and autofill** | Tauri iOS/Android; Google Drive sync; iOS/Android autofill providers; Firefox and Safari extensions | Autofill on a real device; memory budget measured |
| **Brand rollout** | Name, mark, icons, store listings | Gate: name chosen; can land during any phase |

## 12. Open questions

1. Rebrand name (see §10).
2. Should the git backend also allow readable paths for users who want `pass`-style grep? Currently no.
3. Default auto-lock: 5 minutes, or "on tab hidden" for the web PWA?
4. Should the derived `seed` kind ship at all, given the risk if the master password leaks?
