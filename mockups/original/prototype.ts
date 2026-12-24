import NumberFlow from 'number-flow';
import { DEFAULT_CONFIG, LENGTHS, generate, type PassType, type SiteConfig } from '../../src/core/generate';
import { normalizeSite } from '../../src/core/site';

type View = 'library' | 'item' | 'generator' | 'editor' | 'sync' | 'settings' | 'locked' | 'workbench';
type RecordItem = { id: string; title: string; login: string; site: string; tag: string; favorite: boolean; mode: 'derived' | 'stored'; config: SiteConfig; note: string; stored: string };
const previewKey = new Uint8Array(32).fill(7);
const types: [PassType, string][] = [['password', 'Password'], ['pin', 'PIN'], ['username', 'Username'], ['phrase', 'Phrase'], ['noun', 'Pronounceable'], ['diceware', 'Diceware']];
const root = document.querySelector<HTMLDivElement>('#prototype')!;
const feedback = document.querySelector<HTMLDivElement>('#feedback')!;
const commands = document.querySelector<HTMLDialogElement>('#commands')!;
const commandError = document.querySelector<HTMLParagraphElement>('#command-error')!;
const icons: Record<string, string> = {
  mark: '<path d="M5 9V5h4M15 5h4v4M19 15v4h-4M9 19H5v-4"/><path d="M10 12a3 3 0 1 1 2 2.83V18M12 15h2"/>',
  library: '<rect x="4" y="4" width="6" height="16" rx="1"/><path d="M14 4h6v16h-6M7 8v1M17 8v1"/>',
  generate: '<path d="m13 3-9 11h7l-1 7 10-12h-7l1-6Z"/>',
  sync: '<path d="M20 7v5h-5M4 17v-5h5"/><path d="M6 7a7 7 0 0 1 12-1l2 3M4 15l2 3a7 7 0 0 0 12-1"/>',
  settings: '<path d="M4 7h16M4 17h16"/><rect x="8" y="4" width="4" height="6" rx="1"/><rect x="14" y="14" width="4" height="6" rx="1"/>',
  lock: '<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3M12 14v3"/>',
  search: '<circle cx="10" cy="10" r="6"/><path d="m15 15 5 5"/>',
  arrow: '<path d="M5 12h14m-5-5 5 5-5 5"/>',
  back: '<path d="M19 12H5m5-5-5 5 5 5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  copy: '<rect x="8" y="8" width="12" height="13" rx="2"/><path d="M16 8V4a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v11a1 1 0 0 0 1 1h4"/>',
  eye: '<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Z"/><circle cx="12" cy="12" r="3"/>',
  terminal: '<path d="m4 6 6 6-6 6M13 18h7"/>',
  derived: '<path d="m4 8 4 4-4 4m7-8 4 4-4 4M18 4v16"/>',
  stored: '<rect x="5" y="5" width="14" height="15" rx="2"/><path d="M8 5V3h8v2M9 10h6M9 14h6"/>',
  star: '<path d="m12 3 2.8 5.7 6.2.9-4.5 4.4 1.1 6.2-5.6-2.9-5.6 2.9 1.1-6.2L3 9.6l6.2-.9L12 3Z"/>',
  down: '<path d="m7 10 5 5 5-5"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v6M12 7v.1"/>',
  filter: '<path d="M4 6h16M7 12h10M10 18h4"/>',
  check: '<path d="m5 12 4 4L19 6"/>',
  external: '<path d="M14 3h7v7m0-7L10 14M10 3H4v17h17v-6"/>',
};
const icon = (name: string) => `<svg viewBox="0 0 24 24" aria-hidden="true">${icons[name] || icons.info}</svg>`;
const escape = (value: unknown) => String(value).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const baseConfig = (site: string, login: string): SiteConfig => ({ ...DEFAULT_CONFIG, site, login });
const records: RecordItem[] = [
  { id: 'github', title: 'GitHub', login: 'preview', site: 'github.com', tag: 'Development', favorite: true, mode: 'derived', config: baseConfig('github.com', 'preview'), note: 'Personal development account. Recipe inputs stay fixed when the display title changes.', stored: '' },
  { id: 'figma', title: 'Figma', login: 'design@sample.example', site: 'figma.com', tag: 'Work', favorite: true, mode: 'derived', config: baseConfig('figma.com', 'design@sample.example'), note: 'Sample design account.', stored: '' },
  { id: 'cloudflare', title: 'Cloudflare', login: 'infra@sample.example', site: 'cloudflare.com', tag: 'Development', favorite: false, mode: 'derived', config: { ...baseConfig('cloudflare.com', 'infra@sample.example'), counter: 2, length: 24 }, note: 'Counter 2 is part of this sample recipe.', stored: '' },
  { id: 'fastmail', title: 'Fastmail', login: 'mail@sample.example', site: 'fastmail.com', tag: 'Personal', favorite: true, mode: 'derived', config: { ...baseConfig('fastmail.com', 'mail@sample.example'), type: 'diceware', length: 6 }, note: 'A six-word example. Word choices are deterministic for the preview key.', stored: '' },
  { id: 'gitlab', title: 'GitLab', login: 'preview', site: 'gitlab.com', tag: 'Development', favorite: false, mode: 'derived', config: baseConfig('gitlab.com', 'preview'), note: 'Another sample account for filtering.', stored: '' },
  { id: 'wifi', title: 'Home network', login: 'Guest', site: 'home network', tag: 'Personal', favorite: false, mode: 'derived', config: { ...baseConfig('home network', 'Guest'), length: 24 }, note: 'Non-domain labels work as recipe inputs too.', stored: '' },
  { id: 'pin', title: 'Travel PIN', login: 'Travel', site: 'travel pin', tag: 'Personal', favorite: false, mode: 'derived', config: { ...baseConfig('travel pin', 'Travel'), type: 'pin', length: 4 }, note: 'Four-digit example, not a PIN for an actual card.', stored: '' },
  { id: 'note', title: 'Recovery note', login: 'Reference', site: 'recovery note', tag: 'Personal', favorite: false, mode: 'stored', config: baseConfig('recovery note', 'Reference'), note: 'This record illustrates a stored, confidential field.', stored: 'Sample note: keep a printed recovery envelope offline.' },
];
const state = {
  view: 'library' as View, selected: 'github', filter: 'all', tag: '', query: '', ascending: true,
  revealed: new Set<string>(), editing: '' as string, syncTarget: '',
  generator: { ...baseConfig('github.com', 'preview') }, year: 2026,
  theme: 'dark', logs: ['Eight sample records loaded. Nothing is persisted.', 'Use “help” to see the available app commands.'],
};
type QueryLanguage = 'sql' | 'graphql';
type QueryPurpose = 'search' | 'program';
const queryExamples: Record<QueryLanguage, Record<QueryPurpose, string>> = {
  sql: {
    search: "SELECT name, site, kind, counter\nFROM records\nWHERE collection = :collection\n  AND origin = 'derived'\nORDER BY name;",
    program: "BEGIN;\nUPDATE recipes\nSET counter = counter + 1\nWHERE collection = :collection\n  AND kind = 'password';\nROLLBACK; -- illustration only",
  },
  graphql: {
    search: 'query FindRecords($collection: String!) {\n  records(collection: $collection, origin: DERIVED) {\n    name\n    site\n    kind\n    counter\n  }\n}',
    program: 'mutation PreviewRotation($collection: String!) {\n  previewRecipeChanges(\n    where: { collection: $collection }\n    changes: { incrementCounter: 1 }\n  ) {\n    requiresConfirmation\n    changes { recordName previousCounter proposedCounter }\n  }\n}',
  },
};
const queryState = {
  language: 'sql' as QueryLanguage,
  purpose: 'search' as QueryPurpose,
  panel: 'editor' as 'editor' | 'schema' | 'preview',
  drafts: { sql: { ...queryExamples.sql }, graphql: { ...queryExamples.graphql } },
  parameters: '{\n  "collection": "Development"\n}',
};
let feedbackTimer = 0;
const motionPreference = matchMedia('(prefers-reduced-motion: no-preference)');
function notify(message: string) {
  feedback.textContent = message;
  clearTimeout(feedbackTimer);
  if (motionPreference.matches) feedback.animate([
    { opacity: 0, transform: 'translate(-50%, 6px)' },
    { opacity: 1, transform: 'translate(-50%, 0)' },
  ], { duration: 180, easing: 'cubic-bezier(.16,1,.3,1)' });
  feedbackTimer = window.setTimeout(() => { feedback.textContent = ''; }, 3800);
}
function log(message: string) { state.logs.push(message); state.logs = state.logs.slice(-2); }
function current() { return records.find(item => item.id === state.selected) || records[0]!; }
function output(item = current()) { return item.mode === 'stored' ? item.stored : generate(previewKey, item.config, state.year); }
function origin(item: RecordItem) { return `<span class="origin ${item.mode}">${icon(item.mode)}<span class="origin-label">${item.mode === 'derived' ? 'Derived' : 'Stored'}</span></span>`; }
function filtered() {
  return records.filter(item => (!state.query || `${item.title} ${item.site} ${item.login} ${item.tag}`.toLowerCase().includes(state.query.toLowerCase())) && (state.filter !== 'favorites' || item.favorite) && (state.filter !== 'stored' || item.mode === 'stored') && (!state.tag || item.tag === state.tag)).sort((a, b) => (state.ascending ? 1 : -1) * a.title.localeCompare(b.title));
}
const routeNames: Record<View, string> = { library: 'Library', item: 'Record', generator: 'Generate', editor: 'Edit record', sync: 'Connections', settings: 'Settings', locked: 'Lock preview', workbench: 'Query lab' };
function numberText(key: string, value: number, prefix = '', suffix = '', digits = 1) {
  return `<span data-number="${key}" data-value="${value}" data-prefix="${escape(prefix)}" data-suffix="${escape(suffix)}" data-digits="${digits}"></span>`;
}
function renderContent(target: HTMLElement, html: string) {
  const retained = new Map([...target.querySelectorAll<NumberFlow>('number-flow[data-number]')].map(flow => [flow.dataset.number!, flow]));
  target.innerHTML = html;
  for (const slot of target.querySelectorAll<HTMLSpanElement>('span[data-number]')) {
    const key = slot.dataset.number!;
    let flow = retained.get(key);
    if (!flow) {
      flow = new NumberFlow();
      flow.dataset.number = key;
      flow.locales = 'en-US';
      flow.format = { minimumIntegerDigits: Number(slot.dataset.digits), useGrouping: false };
      flow.transformTiming = { duration: 320, easing: 'cubic-bezier(.2,.8,.2,1)' };
      flow.opacityTiming = { duration: 160, easing: 'ease-out' };
      flow.respectMotionPreference = true;
    }
    flow.numberPrefix = slot.dataset.prefix;
    flow.numberSuffix = slot.dataset.suffix;
    slot.replaceWith(flow);
    flow.update(Number(slot.dataset.value));
  }
}
function navButton(view: View, name: string, symbol: string, mobile = false) { const active = state.view === view || view === 'library' && ['item', 'editor'].includes(state.view); return `<button data-view="${view}" class="${active ? 'active' : ''}" ${active ? 'aria-current="page"' : ''} aria-label="${name}">${icon(symbol)}<span class="${mobile ? '' : 'nav-word'}">${name}</span></button>`; }
function selectedBadge(item: RecordItem) { return `<div class="record-title"><span class="avatar big" aria-hidden="true">${escape(item.title.slice(0, 2))}</span><div><h2>${escape(item.title)}</h2><span class="site-link">${escape(item.site)}</span></div></div>`; }
function credential(item: RecordItem, key = item.id) {
  const revealed = state.revealed.has(key);
  const value = output(item);
  return `<section class="credential" aria-label="${item.mode === 'derived' ? 'Example derived value' : 'Sample stored value'}">
    <div class="credential-top"><span>${icon(item.mode)}${item.mode === 'derived' ? 'Derived, not saved' : 'Stored confidential field'}</span><span class="mono">${item.mode === 'derived' ? 'v3' : 'sample'}</span></div>
    <div class="credential-value" data-secret-value>${revealed ? escape(value) : '•••• •••• •••• ••••'}</div>
    <div class="credential-note">${item.mode === 'derived' ? 'Fixed preview key · example output only' : 'Prototype text only · not encrypted'}</div>
    <div class="credential-actions"><button class="copy-main" data-copy="${escape(key)}">${icon('copy')}Copy ${item.config.type === 'pin' ? 'PIN' : item.mode === 'stored' ? 'sample' : 'example'}</button><button data-reveal="${escape(key)}" aria-label="${revealed ? 'Hide' : 'Reveal'} example" aria-pressed="${revealed}">${icon('eye')}</button></div>
  </section>`;
}
function inspector(item: RecordItem, full = false) {
  return `<section class="inspector" aria-label="Selected record">
    <div class="record-heading">${selectedBadge(item)}<div class="record-actions"><button class="icon-button quiet" data-favorite="${item.id}" aria-label="${item.favorite ? 'Remove favorite' : 'Add favorite'}" aria-pressed="${item.favorite}">${icon('star')}</button><button class="quiet" data-edit="${item.id}">Edit</button></div></div>
    ${credential(item)}
    <div class="detail-row"><div><div class="detail-label">${item.mode === 'stored' ? 'Record label' : 'Username'}</div><div class="value">${escape(item.login)}</div></div><button class="icon-button quiet" data-copy-user="${item.id}" aria-label="Copy username">${icon('copy')}</button></div>
    <div class="detail-row"><div><div class="detail-label">Collection</div><div class="value">${escape(item.tag)}</div></div><span class="tag">${item.favorite ? 'favorite' : 'personal'}</span></div>
    ${item.mode === 'derived' ? `<div class="recipe-caption"><h3>The recipe</h3><span>Reproducible inputs</span></div><div class="input-trace"><div><span>01 / site</span><code>${escape(item.config.site)}</code></div><div><span>02 / login</span><code>${escape(item.config.login || '(empty)')}</code></div><div><span>03 / counter</span><code>${numberText('record-counter', item.config.counter, '', '', 2)}</code></div></div><div class="recipe-foot"><span>${escape(types.find(t => t[0] === item.config.type)?.[1])} · ${['password', 'pin', 'diceware'].includes(item.config.type) ? `${item.config.length} ${item.config.type === 'diceware' ? 'words' : 'characters'}` : 'automatic length'}</span><button data-recipe="${item.id}">Edit recipe ${icon('arrow')}</button></div>` : `<div class="detail-note">Stored values need the encrypted vault as well as the master password. This prototype does not encrypt or persist data.</div>`}
    ${full ? `<p class="detail-note"><strong>Record note</strong><br>${escape(item.note)}</p>` : ''}
  </section>`;
}
function recordResults(list: RecordItem[]) {
  return list.length ? list.map(item => `<button class="record-row ${item.id === state.selected ? 'selected' : ''}" data-record="${item.id}" aria-label="Open ${escape(item.title)}, ${item.mode}"><span class="row-cursor" aria-hidden="true">${item.id === state.selected ? '&gt;' : '·'}</span><span><span class="record-name">${escape(item.title)}</span><span class="record-sub">${escape(item.site)}</span></span><span class="record-login">${escape(item.login)}</span>${origin(item)}<span class="record-recipe">${item.mode === 'stored' ? '—' : item.config.type === 'diceware' ? `${item.config.length} words` : item.config.type === 'pin' ? `${item.config.length} digits` : `${item.config.length} chars`}</span></button>`).join('') : `<div class="empty-state"><h2>No matching records</h2><p>Clear the filters or make an example for a new site.</p><button data-clear>Clear filters ${icon('arrow')}</button><button data-view="generator">Open generator</button></div>`;
}
function libraryView() {
  const list = filtered();
  return `<section class="view"><div class="page-heading"><div><h1>personal/</h1><p>Select a recipe. Derive on demand.</p></div><div class="heading-actions"><span class="count-label">${numberText('total-records', records.length, '', ' sample records', 2)}</span><button class="primary" data-new aria-label="New record">${icon('plus')}<span class="button-word">New record</span></button></div></div>
    <div class="library-grid"><section class="library" aria-label="Records"><div class="pane-title"><span>records</span><span class="key-help">↑↓ focus · enter open</span></div><div class="library-toolbar"><label class="search">${icon('search')}<span class="sr-only">Search records</span><input id="record-search" type="search" name="search" value="${escape(state.query)}" placeholder="Filter records..." autocomplete="off"><kbd>/</kbd></label><button class="icon-button quiet" data-sort aria-label="Sort ${state.ascending ? 'descending' : 'ascending'}">${icon('filter')}</button></div>
    <div class="filter-chips" aria-label="Filter records">${[['all', 'All records', records.length], ['favorites', 'Favorites', records.filter(r => r.favorite).length], ['stored', 'Stored', records.filter(r => r.mode === 'stored').length]].map(([key, label, count]) => `<button data-filter="${key}" class="${state.filter === key ? 'active' : ''}" aria-pressed="${state.filter === key}">${label}<span>${numberText(`filter-${key}`, Number(count))}</span></button>`).join('')}</div>
    ${state.tag ? `<div class="inline-note">Collection: ${escape(state.tag)} <button class="quiet" data-clear>Clear filter</button></div>` : ''}
    <div class="table-head" aria-hidden="true"><span></span><span>Record</span><span class="identity-heading">Identity</span><span>Origin</span><span class="recipe-heading" style="text-align:right">Recipe</span></div>
    <div id="record-results">${recordResults(list)}</div>
    <div class="table-footer"><span>${numberText('visible-records', list.length, '', ` of ${records.length} sample records`)}</span><span>Nothing leaves this browser.</span></div></section>${inspector(current())}</div></section>`;
}
function itemView() {
  const item = current();
  return `<section class="view full-detail"><div class="mobile-back"><button class="quiet" data-view="library">${icon('back')}Personal</button><button class="quiet" data-edit="${item.id}">Edit record</button></div><div class="page-heading"><div><h1>Record details</h1><p>A value and the inputs that make it yours.</p></div><button class="quiet" data-view="library">${icon('back')}Back to library</button></div><div class="full-detail-grid">${inspector(item, true)}<section class="side-notes"><h3>Origin matters</h3><p>Derived fields store their recipe, not the generated value. Stored fields need the encrypted backup. A field can change mode without changing every other field.</p><h3>Recipe versions</h3><div class="revision"><span class="mono">v3</span><div><strong>Current sample recipe</strong><small>Counter ${item.config.counter} · ${escape(item.config.type)}</small></div></div><div class="inline-note">${icon('info')}No production history is available in this preview.</div><button data-recipe="${item.id}">Review the recipe ${icon('arrow')}</button></section></div></section>`;
}
function generatorView() {
  const config = state.generator;
  let value = ''; let error = '';
  try { value = generate(previewKey, config, state.year); } catch (e) { error = e instanceof Error ? e.message : 'Invalid recipe.'; }
  const sample: RecordItem = { ...current(), id: 'generator', mode: 'derived', config, title: 'Example', stored: '' };
  const lengthOptions = LENGTHS[config.type]?.options;
  return `<section class="view form-page"><div class="page-heading"><div><h1>derive</h1><p>Same inputs. Same output.</p></div><button class="quiet" data-view="library">${icon('back')}Library</button></div>
    <div class="form-grid"><form id="generator-form"><section class="form-section"><div class="section-heading"><span class="step">01</span><h2>Where is it for?</h2></div><div class="form-fields"><div class="field"><label for="gen-site">Site or label</label><input id="gen-site" name="site" value="${escape(config.site)}" required spellcheck="false" aria-describedby="normalized-site"><small id="normalized-site">Generating for ${escape(normalizeSite(config.site) || 'a site')}</small></div><div class="field"><label for="gen-login">Login <small>(optional)</small></label><input id="gen-login" name="login" value="${escape(config.login)}" spellcheck="false"></div></div></section>
    <section class="form-section"><div class="section-heading"><span class="step">02</span><h2>Choose the shape</h2></div><div class="option-grid" aria-label="Generator type">${types.map(([key, label]) => `<button type="button" data-type="${key}" aria-pressed="${config.type === key}" class="${config.type === key ? 'active' : ''}">${label}</button>`).join('')}</div><div class="form-fields" style="margin-top:16px"><div class="field"><label for="gen-length">${config.type === 'diceware' ? 'Words' : 'Length'}</label><select id="gen-length" name="length" ${lengthOptions ? '' : 'disabled'}>${lengthOptions ? lengthOptions.map(n => `<option value="${n}" ${n === config.length ? 'selected' : ''}>${n}</option>`).join('') : '<option>Automatic</option>'}</select></div><div class="field"><label for="gen-counter">Counter</label><input id="gen-counter" name="counter" type="number" min="1" step="1" value="${config.counter}" required></div></div>
    ${config.type === 'password' ? `<div class="check-grid">${(['alpha', 'numeric', 'special', 'extended', 'unique', 'separateLookalikes'] as const).map((key, i) => `<label class="check-line"><input type="checkbox" name="${key}" ${config[key] ? 'checked' : ''}>${['Letters a–Z', 'Digits 0–9', 'Symbols !@#', 'Extended characters', 'No repeated characters', 'Separate look-alikes'][i]}</label>`).join('')}</div>` : ''}</section>
    <section class="form-section"><div class="section-heading"><span class="step">03</span><h2>A little more control</h2></div><div class="form-fields"><label class="check-line"><input type="checkbox" name="yearly" ${config.yearly ? 'checked' : ''}>Change every year</label><div class="field"><label for="gen-year">Year override</label><input id="gen-year" name="year" type="number" step="1" value="${state.year}" ${config.yearly ? '' : 'disabled'}></div></div><p class="form-help">Changing an input changes the output. The v3 algorithm stays the same.</p></section><p class="inline-error" id="generator-error" role="status">${escape(error)}</p><div class="form-actions"><button type="button" data-reset-generator>Reset recipe</button><button type="submit" class="primary">Update example ${icon('arrow')}</button></div></form>
    <aside class="preview-aside" aria-label="Generated example"><div class="preview-kicker">PREVIEW KEY · NOT FOR REAL ACCOUNTS</div>${value ? `<p class="recipe-readout count-label">${numberText('recipe-size', LENGTHS[config.type] ? config.length : value.length, `${types.find(t => t[0] === config.type)![1]} · `, config.type === 'diceware' ? ' words' : config.type === 'pin' ? ' digits' : ' characters')}</p>${credential(sample, 'generator')}` : '<div class="inline-note">Choose a valid recipe to see its example.</div>'}<p class="preview-explanation">Same key. Same inputs. Same output.<br>Only the recipe needs to be remembered.</p><div class="inline-note">${icon('info')}This example uses a public demo key, not a master password. Never use it on an account.</div><button data-save-generator ${error ? 'disabled' : ''}>${icon('plus')}Save sample record</button></aside></div></section>`;
}
function editorView() {
  const item = records.find(r => r.id === state.editing);
  return `<section class="view form-page"><div class="page-heading"><div><h1>${item ? 'Edit the record.' : 'Make room for another.'}</h1><p>${item ? 'Display labels never silently rewrite the recipe.' : 'A site, a login, and a reproducible recipe.'}</p></div><button class="quiet" data-view="library">Cancel</button></div><div class="form-grid"><form id="editor-form"><section class="form-section"><div class="section-heading"><span class="step">01</span><h2>The basics</h2></div><div class="form-fields"><div class="field wide"><label for="edit-title">Record name</label><input id="edit-title" name="title" value="${escape(item?.title || '')}" placeholder="A name you will recognize" required maxlength="100"></div><div class="field"><label for="edit-site">Site or label</label><input id="edit-site" name="site" value="${escape(item?.site || '')}" placeholder="example.com" required spellcheck="false"></div><div class="field"><label for="edit-login">Username or login</label><input id="edit-login" name="login" value="${escape(item?.login || '')}" placeholder="username" spellcheck="false"></div><div class="field"><label for="edit-tag">Collection</label><select id="edit-tag" name="tag">${['Personal', 'Development', 'Work'].map(tag => `<option ${item?.tag === tag ? 'selected' : ''}>${tag}</option>`).join('')}</select></div><label class="check-line"><input type="checkbox" name="favorite" ${item?.favorite ? 'checked' : ''}>Keep in favorites</label></div></section>
    <section class="form-section"><div class="section-heading"><span class="step">02</span><h2>Choose what is kept</h2></div><div class="field"><label for="edit-mode">Value origin</label><select id="edit-mode" name="mode"><option value="derived" ${item?.mode !== 'stored' ? 'selected' : ''}>Derived from a recipe</option><option value="stored" ${item?.mode === 'stored' ? 'selected' : ''}>Stored confidential field</option></select></div><div class="inline-note">${icon('info')}Production stored fields would be encrypted. These sample edits are only in memory and disappear on reload.</div><div class="field"><label for="edit-stored">Stored sample text <small>(used only in Stored mode)</small></label><textarea id="edit-stored" name="stored" placeholder="Sample content only. No real secrets.">${escape(item?.stored || '')}</textarea></div></section>
    <section class="form-section"><div class="section-heading"><span class="step">03</span><h2>A note to yourself</h2></div><div class="field"><label for="edit-note">Note</label><textarea id="edit-note" name="note" placeholder="Optional context for this record">${escape(item?.note || '')}</textarea></div></section><p class="inline-error" id="editor-error" role="status"></p><div class="form-actions"><button type="button" data-view="library">Cancel</button><button type="submit" class="primary">${icon('check')}Save sample</button></div></form><aside class="preview-aside"><div class="preview-kicker">A RECORD IS A SET OF FIELDS</div><h2>Labels can change.<br>The recipe stays put.</h2><p class="preview-explanation">In the finished app, each field can be derived or stored. This mockup lets one sample field change mode, without touching a real vault.</p><div class="compact-note"><div class="detail-label">Existing recipe</div><code>${escape(item?.config.site || 'new site')} · counter ${item?.config.counter || 1}</code></div>${item ? `<button class="quiet" style="margin-top:15px" data-recipe="${item.id}">Open recipe settings ${icon('arrow')}</button>` : ''}</aside></div></section>`;
}
function syncView() {
  const destinations = [['git', 'Git repository', 'Versioned encrypted records. Own the remote.', 'terminal'], ['folder', 'A folder you choose', 'iCloud Drive, Dropbox, or a local directory.', 'library'], ['drive', 'Google Drive', 'An optional connection, never a requirement.', 'sync']];
  const label = destinations.find(d => d[0] === state.syncTarget)?.[1];
  return `<section class="view form-page"><div class="page-heading"><div><h1>Your vault. Your way out.</h1><p>Local first. Connections are always optional.</p></div><span class="count-label">Connection design preview</span></div><div class="form-grid"><div>${destinations.map(([key, title, description, symbol]) => `<section class="sync-destination"><span class="sync-symbol">${icon(symbol!)}</span><div><h2>${title}</h2><p>${description}</p></div><button data-sync-target="${key}">${state.syncTarget === key ? 'Selected' : 'Set up'} ${icon('arrow')}</button></section>`).join('')}${state.syncTarget ? `<form id="sync-preview-form" class="sync-config"><h3>${label} settings preview</h3><div class="form-fields"><div class="field wide"><label for="sync-path">${state.syncTarget === 'git' ? 'Repository URL' : state.syncTarget === 'folder' ? 'Folder label' : 'Drive folder label'}</label><input id="sync-path" name="path" placeholder="${state.syncTarget === 'git' ? 'https://git.example/me/vault.git' : 'Personal vault'}" required></div>${state.syncTarget === 'git' ? '<div class="field"><label for="sync-branch">Branch</label><input id="sync-branch" name="branch" value="main"></div>' : ''}<div class="field"><label for="sync-layout">Vault layout</label><select id="sync-layout"><option>Folder in a shared repository</option><option>Separate destination</option></select></div></div><div class="connection-actions"><button type="button" data-cancel-sync>Cancel</button><button class="primary" type="submit">Preview settings</button></div><p class="form-help">This screen never connects, authenticates, uploads, or reads a local folder.</p></form>` : ''}</div><aside class="sync-safety"><div class="preview-kicker">A BACKUP IS STILL IMPORTANT</div><h2>Derived does not mean<br>nothing to remember.</h2><p>The recipe includes site, login, counter, type, and options. Stored fields need the encrypted file too.</p><p>Git can keep a history of encrypted item files. It can still reveal file counts and change timing. The contents stay encrypted in the planned app.</p><div class="inline-note">${icon('lock')}No connection is active in this design prototype.</div><button data-backup-preview>${icon('external')}About encrypted backups</button></aside></div></section>`;
}
function settingsView() {
  return `<section class="view form-page"><div class="page-heading"><div><h1>Quietly, in control.</h1><p>The useful settings. Nothing to tune for its own sake.</p></div><button class="quiet" data-view="locked">${icon('lock')}Preview lock screen</button></div><div class="settings-grid"><section><h2 class="settings-title">APPEARANCE</h2><div class="setting-row"><div><strong>The view</strong><p>Terminal colors. The same hierarchy, day or night.</p></div><div class="setting-options">${['dark', 'light', 'system'].map(theme => `<button data-theme-choice="${theme}" class="${state.theme === theme ? 'active' : ''}" aria-pressed="${state.theme === theme}">${theme[0]!.toUpperCase() + theme.slice(1)}</button>`).join('')}</div></div><div class="setting-row"><div><strong>Motion</strong><p>Follows the device's reduced-motion setting.</p></div><span class="tag">system</span></div><div class="setting-row"><div><strong>Typography</strong><p>Atkinson Mono throughout. Fixed-width, distinguishable characters.</p></div></div><div class="setting-row"><div><strong>Keyboard shortcuts</strong><p>⌘K commands · / search · Esc closes dialogs</p></div><button data-open-commands>View commands</button></div></section><section><h2 class="settings-title">SECURITY DESIGN</h2><div class="setting-row"><div><strong>Always the master password</strong><p>No persisted master key. No remembered unlock.</p></div>${icon('lock')}</div><div class="setting-row"><div><strong>Auto-lock</strong><p>Planned setting. Not enforced by this mockup.</p></div><span class="mono">5 min</span></div><div class="setting-row"><div><strong>Clipboard clearing</strong><p>Planned best effort while open. Never overwrite an unrelated clipboard.</p></div><span class="mono">30 sec</span></div><div class="inline-note">${icon('info')}This prototype does not secure real secrets. Appearance and sample edits reset when the page reloads.</div><button class="quiet" data-view="library">${icon('back')}Back to the sample vault</button></section></div></section>`;
}
function lockedView() {
  return `<section class="view"><div class="lock-layout"><div><div class="preview-kicker">PERSONAL · LOCK DESIGN</div><h1>Only you hold<br>the starting point.</h1><p class="lock-copy">A master password and a recipe. The same value, whenever it is needed.</p><form id="lock-preview-form" class="lock-form"><div class="field"><label for="preview-master">Master password <small>(visual field only)</small></label><input id="preview-master" name="preview-master" type="password" autocomplete="off" placeholder="Do not enter a real password"></div><button class="primary" type="submit">Enter the design preview ${icon('arrow')}</button></form><p class="lock-warning">No authentication runs here. This button opens sample records and immediately clears the visual password field.</p><p class="fingerprint">Fingerprint words <span>appear after derivation</span></p></div><aside class="lock-illustration"><div class="lock-art">${icon('mark')}</div><h2>The recipe is kept.<br>The value is made.</h2><p>No stored master key. Passwords are derived on-device in the real application. Confidential notes and other assigned secrets are encrypted separately.</p></aside></div></section>`;
}
function workbenchView() {
  const { language, purpose, panel, drafts, parameters } = queryState;
  const programming = purpose === 'program';
  return `<section class="view workbench">
    <div class="page-heading"><div><h1>query/lab</h1><p>Search the recipe. Never expose the secret.</p></div><span class="design-label">DESIGN PREVIEW</span></div>
    <div class="query-notice"><span class="design-label">NOT CONNECTED</span><span>No SQL or GraphQL is executed. Nothing changes.</span></div>
    <div class="query-toolbar">
      <div class="query-languages" role="group" aria-label="Query language">${(['sql', 'graphql'] as const).map(value => `<button data-query-language="${value}" class="${language === value ? 'active' : ''}" aria-pressed="${language === value}">${value === 'sql' ? 'SQL' : 'GraphQL'}</button>`).join('')}</div>
      <div class="query-purposes" role="group" aria-label="Query purpose">${(['search', 'program'] as const).map(value => `<button data-query-purpose="${value}" class="${purpose === value ? 'active' : ''}" aria-pressed="${purpose === value}">${value === 'search' ? 'Search records' : 'Recipe changes'}</button>`).join('')}</div>
    </div>
    <div class="query-mobile-tabs" role="group" aria-label="Workbench panel">${(['editor', 'schema', 'preview'] as const).map(value => `<button data-query-panel="${value}" class="${panel === value ? 'active' : ''}" aria-pressed="${panel === value}">${value[0]!.toUpperCase() + value.slice(1)}</button>`).join('')}</div>
    <div class="query-grid">
      <section class="query-pane query-editor ${panel === 'editor' ? 'active' : ''}" aria-label="Draft editor">
        <div class="pane-title"><span>draft.${language === 'sql' ? 'sql' : 'graphql'}</span><small>IN MEMORY ONLY</small></div>
        <label for="query-source" class="sr-only">${language === 'sql' ? 'SQL' : 'GraphQL'} draft</label>
        <textarea id="query-source" name="query-source" class="query-source" spellcheck="false" autocapitalize="off" autocomplete="off" wrap="soft" aria-describedby="query-draft-note">${escape(drafts[language][purpose])}</textarea>
        <div class="query-parameters"><label for="query-parameters">Parameters · draft JSON</label><textarea id="query-parameters" name="query-parameters" spellcheck="false" autocapitalize="off">${escape(parameters)}</textarea></div>
        <div class="query-editor-footer"><button data-query-reset>Restore example</button><button data-query-copy>Copy draft</button><button class="primary" disabled>Run · not connected</button></div>
        <p class="query-preview-note" id="query-draft-note">Edits stay in this preview until reload. No parser, validation, or execution engine is connected.</p>
      </section>
      <aside class="query-pane query-schema ${panel === 'schema' ? 'active' : ''}" aria-label="Proposed schema">
        <div class="pane-title"><span>schema / proposed</span><small>NOT A LIVE API</small></div>
        <div class="query-schema-content"><h2>${language === 'sql' ? 'Metadata views' : 'Record type'}</h2>
        <pre><code>${language === 'sql'
          ? `<span class="syntax-keyword">records</span>
  name        <span class="syntax-type">text</span>
  site        <span class="syntax-type">text</span>
  collection  <span class="syntax-type">text</span>
  origin      <span class="syntax-type">derived | stored</span>
  kind        <span class="syntax-type">password | pin | …</span>
  counter     <span class="syntax-type">integer</span>

<span class="syntax-keyword">recipes</span>
  counter, kind, collection`
          : `<span class="syntax-keyword">type</span> <span class="syntax-type">Record</span> {
  name: String!
  site: String!
  collection: String!
  origin: ValueOrigin!
  kind: RecipeKind!
  counter: Int!
}`}</code></pre>
        <span class="design-label">${programming ? 'REVIEW REQUIRED · PLANNED' : 'METADATA SEARCH · PLANNED'}</span>
        <p>${programming ? 'Counter changes produce different passwords. The intended flow reviews each affected recipe before applying any change.' : 'Queries are intended to inspect record metadata. Master passwords, keys, and generated values are not query fields.'}</p>
        <p>Table names, types, and operations shown here are a proposed interface, not an implemented database or API.</p></div>
      </aside>
      <section class="query-pane query-preview ${panel === 'preview' ? 'active' : ''}" aria-label="Illustrative preview">
        <div class="pane-title"><span>${programming ? 'change review / illustration' : 'results / illustration'}</span><small>NO QUERY HAS RUN</small></div>
        <p class="query-preview-note">These sample rows show the intended layout. They are not calculated from the draft.</p>
        <table class="query-results"><thead><tr><th scope="col">Record</th><th scope="col">${programming ? 'Planned change' : 'Site'}</th><th scope="col">${programming ? 'Review' : 'Counter'}</th></tr></thead>
        <tbody><tr><td>GitHub</td><td>${programming ? 'counter: 1 → 2' : 'github.com'}</td><td>${programming ? 'Required' : '1'}</td></tr><tr><td>Cloudflare</td><td>${programming ? 'counter: 2 → 3' : 'cloudflare.com'}</td><td>${programming ? 'Required' : '2'}</td></tr></tbody></table>
        <div class="query-plan"><strong>01 Draft</strong><span>→ 02 Review</span><span>→ 03 ${programming ? 'Apply' : 'Inspect'}</span></div>
        ${programming ? '<div class="query-editor-footer"><span class="design-label">Nothing has been applied</span><button disabled>Review &amp; apply · not connected</button></div>' : ''}
      </section>
    </div>
  </section>`;
}
function render() {
  const pageTop = window.scrollY;
  const scrollPositions = ['.app-body', '#main', '.rail'].map(selector => ({
    selector, top: root.querySelector(selector)?.scrollTop ?? 0,
  }));
  const active = document.activeElement instanceof HTMLInputElement || document.activeElement instanceof HTMLSelectElement ? document.activeElement : null;
  const activeButton = document.activeElement instanceof HTMLButtonElement ? document.activeElement : null;
  const actionName = activeButton?.getAttributeNames().find(name => name.startsWith('data-'));
  const actionValue = actionName ? activeButton!.getAttribute(actionName) : null;
  const focusName = active?.name; const position = active instanceof HTMLInputElement && ['text', 'search'].includes(active.type) ? active.selectionStart : null;
  renderContent(root, `<div class="app-shell"><aside class="rail"><a class="brand" href="#library" aria-label="Passcloud library">${icon('mark')}<span class="brand-word">passcloud<span class="underscore">_</span></span></a><div><div class="rail-label">WORKSPACE</div><nav aria-label="Main navigation">${navButton('library', 'Library', 'library')}${navButton('generator', 'Generate', 'generate')}${navButton('workbench', 'Query lab', 'terminal')}${navButton('sync', 'Connections', 'sync')}${navButton('settings', 'Settings', 'settings')}</nav></div><div class="rail-group"><div class="rail-label">COLLECTIONS</div>${['Development', 'Work', 'Personal'].map(tag => `<button data-tag="${tag}" class="tag-nav ${state.tag === tag && state.view === 'library' ? 'active' : ''}"><span aria-hidden="true">#</span><span class="nav-word">${tag}</span><span class="nav-count">${numberText(`collection-${tag}`, records.filter(r => r.tag === tag).length)}</span></button>`).join('')}</div><div class="rail-bottom"><button data-view="locked">${icon('lock')}<span class="nav-word">Lock preview</span></button><div class="tiny-mark">${icon('stored')}<span>Sample data<br>No active sync</span></div></div></aside>
    <div class="app-body"><header class="utility-bar"><div class="breadcrumb"><strong>passcloud</strong><span aria-hidden="true">:</span>~/personal/${state.view}</div><a class="brand mobile-brand" href="#library">${icon('mark')}<span>passcloud<span class="underscore">_</span></span></a><div class="utility-actions"><span class="preview-label">DEMO · MEMORY ONLY</span><button class="quiet commands-top" data-open-commands>${icon('terminal')}Commands <kbd>⌘ K</kbd></button><button class="icon-button quiet" data-view="${state.view === 'locked' ? 'library' : 'locked'}" aria-label="${state.view === 'locked' ? 'Open design preview' : 'Preview lock screen'}">${icon('lock')}</button></div></header>
    <main id="main" tabindex="-1">${state.view === 'library' ? libraryView() : state.view === 'item' ? itemView() : state.view === 'generator' ? generatorView() : state.view === 'editor' ? editorView() : state.view === 'sync' ? syncView() : state.view === 'settings' ? settingsView() : state.view === 'workbench' ? workbenchView() : lockedView()}</main>
    <section class="terminal" aria-label="App command terminal"><div class="terminal-header"><strong>${icon('terminal')}App terminal</strong><span class="terminal-tools"><button class="quiet" data-view="workbench">SQL / GraphQL</button><span>App commands, not a shell</span><button class="quiet" data-open-commands>Help</button></span></div><div class="terminal-output" aria-live="polite">${state.view === 'locked' ? '<span class="log-kind">view</span><span>Lock-screen design. Enter preview to use commands.</span>' : state.logs.map(text => `<span class="log-kind">preview</span><span>${escape(text)}</span>`).join('')}</div><form id="terminal-form" class="terminal-form"><label for="terminal-command">personal <span aria-hidden="true">›</span></label><input id="terminal-command" name="terminal-command" autocomplete="off" spellcheck="false" placeholder="${state.view === 'locked' ? 'Enter the design preview to use commands' : 'open github'}" ${state.view === 'locked' ? 'disabled' : ''}><button type="submit" ${state.view === 'locked' ? 'disabled' : ''}>Run ${icon('arrow')}</button></form></section>
    <footer class="prototype-disclosure"><span>INTERACTIVE MOCKUP · Sample records only. No encryption, persistence, or real sync.</span><a href="./DESIGN.md">Design notes ${icon('external')}</a></footer></div>
    ${state.view !== 'locked' ? `<nav class="mobile-navigation" aria-label="Mobile navigation">${navButton('library', 'Library', 'library', true)}${navButton('generator', 'Generate', 'generate', true)}<button data-open-commands class="${state.view === 'workbench' ? 'active' : ''}">${icon('terminal')}Commands</button>${navButton('settings', 'Settings', 'settings', true)}</nav>` : ''}</div>`);
  if (focusName) { const next = root.querySelector<HTMLInputElement | HTMLSelectElement>(`[name="${focusName}"]`); next?.focus({ preventScroll: true }); if (next instanceof HTMLInputElement && position !== null) next.setSelectionRange(position, position); }
  else if (actionName && actionValue !== null) {
    const candidates = root.querySelectorAll<HTMLButtonElement>(`button[${actionName}="${CSS.escape(actionValue)}"]`);
    [...candidates].find(button => button.getClientRects().length > 0)?.focus({ preventScroll: true });
  }
  for (const { selector, top } of scrollPositions) root.querySelector(selector)?.scrollTo({ top, behavior: 'instant' });
  window.scrollTo({ top: pageTop, behavior: 'instant' });
}
function setView(view: View) {
  const changed = state.view !== view;
  state.view = view;
  history.replaceState(null, '', `#${view}`);
  render();
  document.querySelector<HTMLElement>('#main')?.focus({ preventScroll: true });
  if (changed) {
    for (const selector of ['.app-body', '#main', '.rail']) root.querySelector(selector)?.scrollTo({ top: 0, behavior: 'instant' });
    window.scrollTo({ top: 0, behavior: 'instant' });
    if (motionPreference.matches) root.querySelector('.view')?.animate([
      { opacity: 0, transform: 'translateY(6px)' },
      { opacity: 1, transform: 'translateY(0)' },
    ], { duration: 180, easing: 'cubic-bezier(.16,1,.3,1)' });
  }
}
function generatorFrom(item: RecordItem) { state.generator = { ...item.config }; state.revealed.delete('generator'); setView('generator'); }
function applyTheme(choice: string) { state.theme = choice; document.documentElement.dataset.theme = choice === 'system' ? (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark') : choice; render(); }
matchMedia('(prefers-color-scheme: light)').addEventListener('change', () => { if (state.theme === 'system') applyTheme('system'); });
async function copy(value: string, label: string) { try { await navigator.clipboard.writeText(value); notify(`${label} copied. Sample data only.`); log(`${label} copied. Value omitted from activity.`); render(); } catch { notify('Clipboard unavailable. Select the text to copy it manually.'); } }
function command(value: string): boolean {
  const query = value.trim(); const [verb, ...args] = query.split(/\s+/); const argument = args.join(' ');
  if (!verb) return false;
  if (verb === 'open') { const item = records.find(r => `${r.title} ${r.site}`.toLowerCase().includes(argument.toLowerCase())); if (!argument || !item) { commandError.textContent = 'No matching sample record. Try “open github”.'; return false; } state.selected = item.id; log(`Opened ${item.title}.`); commands.close(); setView('item'); }
  else if (verb === 'generate') { if (argument) state.generator.site = argument; log('Opened the example generator. Public preview key only.'); commands.close(); setView('generator'); }
  else if (verb === 'settings' || verb === 'sync' || verb === 'library' || verb === 'lock') { commands.close(); setView(verb === 'lock' ? 'locked' : verb === 'sync' ? 'sync' : verb); }
  else if (verb === 'new') { state.editing = ''; commands.close(); setView('editor'); }
  else if (verb === 'copy') { commands.close(); void copy(output(), 'Example value'); }
  else if (verb === 'sql' || verb === 'graphql') { queryState.language = verb; queryState.panel = 'editor'; commands.close(); setView('workbench'); }
  else if (verb === 'help') { commands.close(); openCommands(); }
  else { commandError.textContent = 'Unknown app command. Use open, generate, copy, new, sql, graphql, sync, settings, library, lock, or help.'; notify('Unknown command. Open Commands for the supported actions.'); return false; }
  return true;
}
function openCommands() { commandError.textContent = ''; if (!commands.open) commands.showModal(); document.querySelector<HTMLInputElement>('#dialog-command')!.focus(); }
function readGenerator(form: HTMLFormElement) {
  const data = new FormData(form);
  const config = state.generator;
  config.site = String(data.get('site') || ''); config.login = String(data.get('login') || ''); config.counter = Number(data.get('counter')); config.yearly = data.has('yearly');
  if (LENGTHS[config.type]) config.length = Number(data.get('length'));
  if (config.type === 'password') for (const key of ['alpha', 'numeric', 'special', 'extended', 'unique', 'separateLookalikes'] as const) config[key] = data.has(key);
  if (data.has('year')) state.year = Number(data.get('year'));
}
root.addEventListener('click', event => {
  const el = (event.target as Element).closest<HTMLButtonElement>('button'); if (!el || el.disabled) return;
  if (el.dataset.view) setView(el.dataset.view as View);
  else if (el.hasAttribute('data-open-commands')) openCommands();
  else if (el.dataset.queryLanguage) { queryState.language = el.dataset.queryLanguage as QueryLanguage; render(); }
  else if (el.dataset.queryPurpose) { queryState.purpose = el.dataset.queryPurpose as QueryPurpose; render(); }
  else if (el.dataset.queryPanel) { queryState.panel = el.dataset.queryPanel as typeof queryState.panel; render(); }
  else if (el.hasAttribute('data-query-reset')) { queryState.drafts[queryState.language][queryState.purpose] = queryExamples[queryState.language][queryState.purpose]; render(); }
  else if (el.hasAttribute('data-query-copy')) void copy(queryState.drafts[queryState.language][queryState.purpose], 'Draft');
  else if (el.dataset.record) { state.selected = el.dataset.record; state.revealed.clear(); log(`Selected ${current().title}.`); if (matchMedia('(max-width:900px)').matches) setView('item'); else render(); }
  else if (el.hasAttribute('data-new')) { state.editing = ''; setView('editor'); }
  else if (el.dataset.filter) { state.filter = el.dataset.filter; state.tag = ''; render(); }
  else if (el.dataset.tag) { state.tag = el.dataset.tag; state.filter = 'all'; setView('library'); }
  else if (el.hasAttribute('data-clear')) { state.query = ''; state.filter = 'all'; state.tag = ''; render(); }
  else if (el.hasAttribute('data-sort')) { state.ascending = !state.ascending; render(); }
  else if (el.dataset.reveal) { const key = el.dataset.reveal; state.revealed.has(key) ? state.revealed.delete(key) : state.revealed.add(key); render(); }
  else if (el.dataset.copy) { const value = el.dataset.copy === 'generator' ? generate(previewKey, state.generator, state.year) : output(records.find(r => r.id === el.dataset.copy)); void copy(value, 'Example value'); }
  else if (el.dataset.copyUser) void copy(records.find(r => r.id === el.dataset.copyUser)!.login, 'Sample username');
  else if (el.dataset.favorite) { const item = records.find(r => r.id === el.dataset.favorite)!; item.favorite = !item.favorite; render(); }
  else if (el.dataset.edit) { state.editing = el.dataset.edit; setView('editor'); }
  else if (el.dataset.recipe) generatorFrom(records.find(r => r.id === el.dataset.recipe)!);
  else if (el.dataset.type) { const form = root.querySelector<HTMLFormElement>('#generator-form'); if (form) readGenerator(form); state.generator.type = el.dataset.type as PassType; const lengths = LENGTHS[state.generator.type]; if (lengths) state.generator.length = lengths.default; state.revealed.delete('generator'); render(); }
  else if (el.hasAttribute('data-reset-generator')) { state.generator = baseConfig('github.com', 'preview'); state.year = 2026; state.revealed.delete('generator'); render(); }
  else if (el.hasAttribute('data-save-generator')) { const item: RecordItem = { id: crypto.randomUUID(), title: normalizeSite(state.generator.site), site: normalizeSite(state.generator.site), login: state.generator.login, tag: 'Personal', favorite: false, mode: 'derived', config: { ...state.generator }, note: 'Saved in this preview only. Reload clears it.', stored: '' }; records.push(item); state.selected = item.id; log('Added a sample recipe in memory only.'); setView('item'); notify('Added to the preview. Not saved to a real vault.'); }
  else if (el.dataset.themeChoice) applyTheme(el.dataset.themeChoice);
  else if (el.dataset.syncTarget) { state.syncTarget = el.dataset.syncTarget; render(); }
  else if (el.hasAttribute('data-cancel-sync')) { state.syncTarget = ''; render(); }
  else if (el.hasAttribute('data-backup-preview')) notify('Backups will contain encrypted records and recipes. No backup is exported by this mockup.');
});
root.addEventListener('input', event => {
  const input = event.target as HTMLTextAreaElement;
  if (input.name === 'query-source') { queryState.drafts[queryState.language][queryState.purpose] = input.value; return; }
  if (input.name === 'query-parameters') { queryState.parameters = input.value; return; }
  if ((event.target as HTMLInputElement).name !== 'search') return;
  state.query = (event.target as HTMLInputElement).value;
  const list = filtered();
  root.querySelector('#record-results')!.innerHTML = recordResults(list);
  root.querySelector<NumberFlow>('number-flow[data-number="visible-records"]')!.update(list.length);
});
root.addEventListener('change', event => {
  const form = (event.target as Element).closest<HTMLFormElement>('#generator-form');
  if (!form) return;
  readGenerator(form);
  state.revealed.delete('generator');
  const template = document.createElement('template');
  template.innerHTML = generatorView();
  renderContent(root.querySelector<HTMLElement>('.preview-aside')!, template.content.querySelector('.preview-aside')!.innerHTML);
  root.querySelector('#generator-error')!.textContent = template.content.querySelector('#generator-error')!.textContent;
  root.querySelector('#normalized-site')!.textContent = `Generating for ${normalizeSite(state.generator.site) || 'a site'}`;
  (form.elements.namedItem('year') as HTMLInputElement).disabled = !state.generator.yearly;
});
root.addEventListener('submit', event => {
  const form = event.target as HTMLFormElement; event.preventDefault();
  if (form.id === 'terminal-form') { const input = form.elements.namedItem('terminal-command') as HTMLInputElement; const done = command(input.value); if (!done && !commands.open) openCommands(); }
  else if (form.id === 'generator-form') { readGenerator(form); state.revealed.delete('generator'); render(); log('Updated the sample recipe. Output uses the fixed preview key.'); render(); }
  else if (form.id === 'editor-form') {
    const data = new FormData(form); const title = String(data.get('title') || '').trim(); const site = normalizeSite(String(data.get('site') || '')); const login = String(data.get('login') || '').trim(); const stored = String(data.get('stored') || '').trim(); const mode = data.get('mode') === 'stored' ? 'stored' : 'derived';
    if (!title || !site || mode === 'stored' && !stored) { root.querySelector('#editor-error')!.textContent = 'Enter a name and site. Stored mode also needs sample text.'; return; }
    const old = records.find(r => r.id === state.editing);
    const item: RecordItem = { id: old?.id || crypto.randomUUID(), title, site, login, tag: String(data.get('tag')), favorite: data.has('favorite'), mode, config: old ? { ...old.config } : baseConfig(site, login), note: String(data.get('note') || ''), stored };
    if (old) records.splice(records.indexOf(old), 1, item); else records.push(item);
    state.selected = item.id; state.editing = ''; state.revealed.clear(); log('Sample record updated in memory. No real vault changed.'); setView('item'); notify('Sample updated. Changes reset on reload.');
  } else if (form.id === 'sync-preview-form') { notify('Settings preview only. No connection or file access attempted.'); log('Viewed connection settings. No network request made.'); render(); }
  else if (form.id === 'lock-preview-form') { form.reset(); state.revealed.clear(); log('Entered the design preview. No authentication performed.'); setView('library'); }
});
commands.addEventListener('click', event => {
  const button = (event.target as Element).closest<HTMLButtonElement>('button'); if (!button) return;
  if (button.hasAttribute('data-close-dialog')) commands.close();
  if (button.dataset.command) command(button.dataset.command);
});
document.querySelector<HTMLFormElement>('#command-dialog-form')!.addEventListener('submit', event => { event.preventDefault(); command(document.querySelector<HTMLInputElement>('#dialog-command')!.value); });
document.addEventListener('keydown', event => {
  const row = (event.target as Element).closest<HTMLButtonElement>('button[data-record]');
  if (row && ['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
    const rows = [...root.querySelectorAll<HTMLButtonElement>('button[data-record]')];
    const index = rows.indexOf(row);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1 : Math.max(0, Math.min(rows.length - 1, index + (event.key === 'ArrowDown' ? 1 : -1)));
    event.preventDefault();
    rows[next]?.focus();
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') { event.preventDefault(); openCommands(); }
  if (event.key === '/' && !commands.open && !['INPUT', 'TEXTAREA', 'SELECT'].includes((event.target as Element).tagName)) { event.preventDefault(); setView('library'); document.querySelector<HTMLInputElement>('#record-search')!.focus(); }
});
function readRoute() { const view = location.hash.slice(1) as View; state.view = Object.hasOwn(routeNames, view) ? view : 'library'; render(); }
window.addEventListener('hashchange', readRoute);
readRoute();
