// From ego-browser nodejs, import and await verifyQueryDesign(page, screenshotDirectory).
import assert from 'node:assert/strict';

export default async function verifyQueryDesign(page, screenshots) {
  const url = new URL(await page.url());
  url.search = `query-design=${Date.now()}`; url.hash = 'library';
  const draft = () => page.evaluate(() => document.querySelector('#query-source').value);
  const shot = async name => {
    if (!screenshots) return;
    await page.evaluate(() => {
      document.querySelector('.app-body').scrollTo({ top: 0, behavior: 'instant' });
      document.querySelector('main').scrollTo({ top: 0, behavior: 'instant' });
    });
    await page.waitForFunction(() => document.getAnimations().every(a => a.playState !== 'running'));
    await page.screenshot({ path: `${screenshots}/${name}.png` });
  };
  try {
    await page.cdp('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    await page.goto(url.href);
    await page.click('.terminal-tools button[data-view=workbench]');
    assert.equal(await page.evaluate(() => location.hash), '#workbench');
    const sql = await draft();
    assert.ok(sql.startsWith('SELECT'));
    await page.fill('#query-source', '<em>literal SQL draft</em>');
    await page.click('button[data-query-language=graphql]');
    const graphql = await draft();
    assert.ok(graphql.startsWith('query'));
    await page.fill('#query-source', '# edited GraphQL draft');
    await page.click('button[data-query-language=sql]');
    assert.equal(await draft(), '<em>literal SQL draft</em>');
    assert.ok(await page.evaluate(() => !document.querySelector('.query-editor em')), 'Draft text must never become HTML');
    await page.fill('#query-source', '');
    await page.click('button[data-query-language=graphql]');
    assert.equal(await draft(), '# edited GraphQL draft');
    await page.click('button[data-query-language=sql]');
    assert.equal(await draft(), '', 'An empty draft must survive a language switch');
    await page.click('button[data-query-reset]');
    assert.equal(await draft(), sql);
    await page.fill('#query-parameters', '{"collection":"Personal"}');
    await page.click('button[data-query-purpose=program]');
    assert.ok((await draft()).includes('ROLLBACK'));
    await page.click('button[data-query-language=graphql]');
    assert.ok((await draft()).startsWith('mutation'));
    await page.click('button[data-query-purpose=search]');
    assert.equal(await draft(), '# edited GraphQL draft', 'Search and recipe-program drafts must stay independent');
    await page.click('button[data-query-reset]');
    assert.equal(await draft(), graphql);
    assert.ok(await page.evaluate(() => document.querySelector('#query-parameters').value.includes('Personal')));
    await page.fill('#query-parameters', '{"collection":"Development"}');
    for (const language of ['sql', 'graphql']) {
      await page.click(`button[data-query-language=${language}]`);
      for (const purpose of ['search', 'program']) {
        await page.click(`button[data-query-purpose=${purpose}]`);
        assert.ok(await page.evaluate(() => [...document.querySelectorAll('.query-pane button')].filter(b => /Run|apply/.test(b.textContent)).every(b => b.disabled)), 'Execution and apply controls must remain disabled');
        assert.ok(await page.evaluate(() => document.querySelector('.query-preview-note').textContent.includes('No parser')));
        await shot(`desktop-${language}-${purpose}`);
      }
    }
    await page.click('.rail nav button[data-view=library]');
    assert.equal(await page.evaluate(() => document.querySelectorAll('.record-row').length), 8, 'Draft editing must not change records');
    await page.cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await page.click('.mobile-navigation button[data-open-commands]');
    await page.click('#commands button[data-command=sql]');
    assert.equal(await page.evaluate(() => location.hash), '#workbench');
    for (const language of ['sql', 'graphql']) {
      await page.click(`button[data-query-language=${language}]`);
      await page.click(`button[data-query-purpose=${language === 'sql' ? 'search' : 'program'}]`);
      for (const panel of ['editor', 'schema', 'preview']) {
        await page.click(`button[data-query-panel=${panel}]`);
        assert.ok(await page.evaluate(panel => {
          const active = document.querySelector(`.query-${panel}`);
          return active.getBoundingClientRect().height > 0 && [...document.querySelectorAll('.query-pane')].filter(e => e.getBoundingClientRect().height > 0).length === 1;
        }, panel), 'Mobile must show exactly one full-width workbench panel');
        assert.ok(await page.evaluate(() => document.querySelector('.query-notice').textContent.includes('No SQL or GraphQL is executed')));
        await shot(`mobile-${language}-${panel}`);
      }
    }
    await page.click('button[data-query-panel=editor]');
    await page.click('.mobile-navigation button[data-open-commands]');
    await page.click('#commands button[data-command=graphql]');
    assert.ok((await draft()).startsWith('mutation'), 'GraphQL command must open its existing draft');
    return { independentDrafts: true, emptyDraft: true, escapedMarkup: true, parameters: true, sql: true, graphql: true, searchAndProgramming: true, executionDisabled: true, recordsUnchanged: true, mobilePanels: true, commandEntryPoints: true };
  } finally {
    await page.cdp('Emulation.clearDeviceMetricsOverride', {});
    url.search = ''; url.hash = 'library'; await page.goto(url.href);
  }
}
