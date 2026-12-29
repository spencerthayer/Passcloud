import NumberFlow from 'number-flow';

// Layout study only. No vault, password engine, persistence, or executable commands.
const params = new URLSearchParams(location.search);
const editing = params.get('mode') === 'edit';
const screen = ['records', 'detail', 'recipe'].includes(params.get('screen')) ? params.get('screen') : 'records';
document.body.dataset.screen = screen;
document.body.dataset.studyMode = editing ? 'edit' : 'browse';
const samples = [
  ['GitHub', 'github.com', 'preview', 'Development', 'derived'],
  ['Cloudflare', 'cloudflare.com', 'infra@sample.example', 'Development', 'derived'],
  ['GitLab', 'gitlab.com', 'preview', 'Development', 'derived'],
  ['Figma', 'figma.com', 'design@sample.example', 'Work', 'derived'],
  ['Fastmail', 'fastmail.com', 'mail@sample.example', 'Personal', 'derived'],
  ['Home network', 'home network', 'Guest', 'Personal', 'derived'],
  ['Travel PIN', 'travel pin', 'Travel', 'Personal', 'derived'],
  ['Recovery note', 'recovery note', 'Reference', 'Personal', 'stored'],
];
const link = (nextScreen, mode = editing ? 'edit' : 'browse') => `?screen=${nextScreen}&mode=${mode}`;
const button = (label, primary = false) => `<button type="button" class="study-button ${primary ? 'primary' : ''}" disabled><span class="bracket">[</span> ${label} <span class="bracket">]</span></button>`;
const heading = (name, tail = '') => `<div class="pane-heading"><h2>${name}</h2><span class="rule"></span><span class="muted">${tail}</span></div>`;
const kv = (label, value, tone = '') => `<div class="study-kv" data-recipe-field="${label}"><dt>${label}</dt><dd class="${tone}">${value}</dd></div>`;
const count = (value, key) => `<span data-count="${value}" data-number-key="${key}">${value}</span>`;

const navigation = `<nav class="workspace-nav" aria-label="Proposed workspace navigation">
  <p class="nav-caption">personal/</p>
  <div class="nav-current"><span>▸ all records</span>${count(samples.length, 'all')}</div>
  <div class="nav-line"><span>  favorites</span><span>3</span></div>
  <div class="nav-line"><span>  derived</span><span>7</span></div>
  <div class="nav-line"><span>  stored</span><span>1</span></div>
  <p class="nav-caption">folders</p>
  <div class="nav-line"><span>├ development</span><span>3</span></div>
  <div class="nav-line"><span>├ work</span><span>1</span></div>
  <div class="nav-line"><span>└ personal</span><span>4</span></div>
  <p class="nav-caption">saved views</p>
  <div class="nav-line"><span>≡ list</span></div>
  <div class="nav-line"><span>▦ table</span></div>
  <div class="nav-line"><span>⌘ tree</span></div>
  <div class="nav-bottom">${button('+ new record')}</div>
</nav>`;

const rows = samples.map(([title, site, login, collection, origin], i) => `<${i === 0 ? 'a' : 'div'} class="sample-row ${i === 0 ? 'selected' : ''}" ${i === 0 ? `href="${link('detail')}" aria-current="true"` : ''}>
  <span class="row-pointer" aria-hidden="true">${i === 0 ? '›' : ' '}</span>
  <span class="sample-name"><b>${title}</b><span class="sample-site muted">${site}</span></span>
  <span class="table-login muted">${login}</span>
  <span class="table-folder muted">${collection}</span>
  <span class="sample-origin ${origin === 'derived' ? 'green' : 'amber'}">${origin === 'derived' ? '»' : '≡'}<span>${origin}</span></span>
</${i === 0 ? 'a' : 'div'}>`).join('');

const records = `<section class="records-pane study-pane" aria-label="Proposed record browser">
  ${heading('Records', `${count(samples.length, 'records')} samples`)}
  <label class="study-search"><span class="green">&gt;</span><input aria-label="Search appearance only" placeholder="Find a record or type a site" readonly><span class="key-hint">/</span></label>
  <div class="browser-tools"><span class="current">all</span><span>favorites</span><span>derived</span><span class="sort-label muted">name ↑</span></div>
  <div class="table-labels"><span>account / site</span><span class="table-login">username</span><span class="table-folder">folder</span><span>origin</span></div>
  <div class="sample-rows">${rows}</div>
  <div class="list-foot muted">End of sample records<span class="desktop-only">↑↓ choose · enter open</span></div>
  <div class="browser-note"><span class="pink">personal/</span><span class="muted">all records</span></div>
</section>`;

const detail = `<section class="detail-pane study-pane" aria-label="Proposed record details">
  <div class="detail-mobile-back"><a href="${link('records')}" aria-label="Back to records">←</a><h2>GitHub</h2><span class="green">» derived</span></div>
  ${heading('GitHub', '<span class="green">» derived</span>')}
  <div class="record-caption"><span>github.com</span><span class="muted">development /</span><span class="pink">★</span></div>
  <nav class="record-tabs" aria-label="Record sections"><a class="current" href="${link('detail', 'browse')}">record</a><a href="${link('recipe')}">recipe</a><span class="muted">links</span><span class="desktop-only muted">notes</span><span class="tabs-more">···</span></nav>
  <div class="detail-content">
    <div class="secret-heading"><span class="muted">password</span><span class="green">derived, not stored</span></div>
    <div class="study-secret" aria-label="Concealed placeholder, not a generated password">•••• •••• •••• ••••<span class="secret-cursor" aria-hidden="true">▌</span></div>
    <div class="credential-actions">${button('copy password', true)}${button('reveal')}</div>
    <dl class="record-fields">
      <div class="record-field"><dt>username</dt><dd>preview</dd><span class="field-tool">[ copy ]</span></div>
      <div class="record-field"><dt>website</dt><dd>github.com</dd><span class="field-tool">[ open ↗ ]</span></div>
      <div class="record-field"><dt>folder</dt><dd>Development</dd><span class="field-tool">[ move ]</span></div>
    </dl>
    <a class="mobile-recipe-link" href="${link('recipe')}"><span><span class="violet">recipe</span><br><span class="muted">password · 16 chars · counter 1</span></span><span>→</span></a>
    <section class="record-notes">${heading('Notes')}<p>Personal development account. Recipe inputs stay fixed when the display title changes.</p></section>
    <section class="related-records">${heading('Also in development')}<div><span>Cloudflare</span><span class="muted">cloudflare.com</span></div><div><span>GitLab</span><span class="muted">gitlab.com</span></div></section>
  </div>
  <div class="detail-bottom">${button('edit record')}<span class="muted desktop-only">No password is displayed in this study.</span></div>
</section>`;

const recipe = `<aside class="recipe-pane study-pane" aria-label="Proposed recipe inspector">
  <div class="detail-mobile-back"><a href="${link('detail')}">← GitHub</a><span class="muted">recipe</span></div>
  ${heading(editing ? 'Recipe draft' : 'Recipe', editing ? '<span class="amber">1 change</span>' : 'read only')}
  <div class="recipe-content">
    <p class="recipe-description muted">${editing ? 'Counter change · not saved' : 'Saved derivation inputs.'}</p>
    <dl class="recipe-values">
      ${kv('site', 'github.com')}${kv('login', 'preview')}${kv('type', 'password <span class="muted">⌄</span>')}
      ${kv('length', '16 <span class="muted">characters</span>')}
      ${kv('counter', editing ? `<span class="old-counter">1</span><span class="amber">→</span>${count(2, 'draft-counter')}<span class="counter-controls">[ − ] [ + ]</span>` : `${count(1, 'counter')}<span class="counter-controls">[ − ] [ + ]</span>`, editing ? 'counter-change' : '')}
      ${kv('year', '<span class="muted">off</span>')}
    </dl>
    ${editing ? `<details class="mobile-unchanged"><summary>5 unchanged inputs</summary><dl>${kv('site', 'github.com')}${kv('login', 'preview')}${kv('type', 'password')}${kv('length', '16 characters')}${kv('year', '<span class="muted">off</span>')}</dl></details>` : ''}
    <p class="recipe-warning"><span class="amber">!</span><span>${editing ? 'A new counter means a new password. Update GitHub before saving this recipe.' : 'Changing these inputs changes the password. Update the service before replacing a working recipe.'}</span></p>
    ${editing ? `<section class="draft-review">${heading('Review change')}<p class="diff-old">− counter  1</p><p class="diff-new">+ counter  2</p><p class="muted">Site, login, type, length and year remain unchanged.</p><div class="draft-passwords"><span class="muted">current password</span><code>•••• •••• •••• ••••</code><span class="muted">draft password</span><code>•••• •••• •••• ••••</code></div><p class="amber">Illustration only. Neither password has been generated.</p></section>` : `<section class="recipe-explainer">${heading('On demand')}<pre><span class="violet">master secret + recipe</span>
          ↓
<span class="green">password on demand</span></pre><p class="muted">The generated password is not a saved field.</p></section>`}
  </div>
  <div class="recipe-action">${editing ? `${button('discard draft')}${button('save recipe', true)}` : `<a class="study-button" href="${link('recipe', 'edit')}"><span class="bracket">[</span> edit recipe <span class="bracket">]</span></a>`}</div>
</aside>`;

document.querySelector('#study').innerHTML = `<header class="study-header"><a class="study-brand" href="${link('records', 'browse')}"><span class="pink">▞</span> Passcloud<span class="brand-hatch" aria-hidden="true">▒░</span></a><span class="workspace-label">personal <span class="muted">⌄</span><span class="header-path muted"> / ${editing ? 'github / recipe / draft' : 'records / github'}</span></span><span class="study-badge">layout study · sample data</span><span class="header-command">${button('commands ⌘K')}${button('lock')}</span><span class="phone-menu">[ ··· ]</span></header>
<div class="workspace">${navigation}${records}${detail}${recipe}</div>
<div class="study-console"><span class="green">&gt;</span><span class="console-placeholder">Type a command<span class="muted"> — search, views, settings…</span></span><span class="muted">⌘K commands</span></div>
<footer class="study-footer"><div class="desktop-keys"><span><b>↑↓</b> choose</span><span><b>enter</b> open</span><span><b>c</b> copy</span><span><b>r</b> recipe</span><span><b>esc</b> back</span></div><nav class="study-switcher" aria-label="Layout study pages"><a href="${link('records', 'browse')}" ${!editing ? 'aria-current="page"' : ''}>browse</a><a href="${link('recipe', 'edit')}" ${editing ? 'aria-current="page"' : ''}>draft</a><span class="muted">design only · not connected</span></nav></footer>
<nav class="phone-actions" aria-label="Proposed mobile actions">${screen === 'records' ? `<span class="phone-active">[ records ]</span>${button('+ new')}${button('> cmds')}` : screen === 'detail' ? `${button('copy', true)}${button('reveal')}${button('more')}` : editing ? `${button('discard')}${button('save recipe', true)}` : `${button('edit recipe')}${button('more')}`}</nav>`;

for (const slot of document.querySelectorAll('[data-count]')) {
  const flow = new NumberFlow();
  flow.locales = 'en-US';
  flow.format = { useGrouping: false };
  flow.respectMotionPreference = true;
  slot.replaceChildren(flow);
  flow.update(Number(slot.dataset.count));
}
await document.fonts.ready;
document.body.dataset.ready = 'true';
