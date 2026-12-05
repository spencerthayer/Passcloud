// Run from ego-browser nodejs: import this module and await verifyNumberFlow(page).
import assert from 'node:assert/strict';

export default async function verifyNumberFlow(page) {
  const url = new URL(await page.url());
  assert.equal(url.pathname, '/mockups/original/');
  url.search = `number-flow-check=${Date.now()}`;
  url.hash = 'library';
  await page.cdp('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await page.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
  await page.goto(url.href);
  await page.waitForSelector('number-flow[data-number="visible-records"]');
  await page.evaluate(async () => {
    await document.fonts.ready;
    const visible = document.querySelector('number-flow[data-number="visible-records"]');
    const personal = document.querySelector('number-flow[data-number="collection-Personal"]');
    window.__numberFlowCheck = { visible, personal, starts: 0 };
    visible.addEventListener('animationsstart', () => window.__numberFlowCheck.starts++);
  });
  try {
    await page.fill('#record-search', 'git');
    assert.ok(await page.evaluate(() => {
      const { visible, starts } = window.__numberFlowCheck;
      return visible === document.querySelector('number-flow[data-number="visible-records"]') && visible.value === 2 && starts > 0;
    }), 'Search must animate the same NumberFlow instance');
    for (const query of ['no-matching-sample', 'git', '']) await page.fill('#record-search', query);
    assert.ok(await page.evaluate(() => window.__numberFlowCheck.visible.value === 8), 'Rapid updates must settle on the last count');
    await page.waitForFunction(() => window.__numberFlowCheck.visible.shadowRoot.getAnimations().every(a => a.playState !== 'running'));
    await page.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    const starts = await page.evaluate(() => window.__numberFlowCheck.starts);
    await page.fill('#record-search', 'no-matching-sample');
    assert.ok(await page.evaluate(starts => {
      const check = window.__numberFlowCheck;
      return check.visible.value === 0 && check.starts === starts && check.visible.shadowRoot.getAnimations().every(a => a.playState !== 'running');
    }, starts), 'Reduced motion must display zero immediately without starting an animation');
    await page.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
    await page.fill('#record-search', '');
    for (let i = 0; i < 6; i++) {
      await page.click('button[data-new]');
      await page.fill('#edit-title', `NumberFlow example ${i + 1}`);
      await page.fill('#edit-site', `number-flow-${i + 1}.example`);
      await page.click('#editor-form button[type=submit]');
      await page.click('.rail nav button[data-view=library]');
    }
    assert.ok(await page.evaluate(() => {
      const { personal } = window.__numberFlowCheck;
      return personal === document.querySelector('number-flow[data-number="collection-Personal"]') && personal.value === 10;
    }), 'Collection counts must preserve their instance across forms and the 9-to-10 rollover');
    await page.click('button[data-record=cloudflare]');
    assert.ok(await page.evaluate(() => document.querySelector('number-flow[data-number="record-counter"]').value === 2), 'Selected recipe counter must reflect the record');
    await page.click('.rail nav button[data-view=generator]');
    await page.evaluate(() => { window.__numberFlowCheck.recipe = document.querySelector('number-flow[data-number="recipe-size"]'); });
    await page.click('button[data-type=pin]');
    await page.selectOption('#gen-length', '6');
    assert.ok(await page.evaluate(() => {
      const flow = window.__numberFlowCheck.recipe;
      return flow === document.querySelector('number-flow[data-number="recipe-size"]') && flow.value === 6 && flow.numberPrefix === 'PIN · ' && flow.numberSuffix === ' digits';
    }), 'Numeric and text/unit changes must update the retained component');
    const accessibility = await page.cdp('Accessibility.getFullAXTree', {});
    assert.ok(accessibility.nodes.some(node => node.role?.value === 'image' && node.name?.value === 'PIN · 6 digits'), 'The native accessibility tree must expose the complete current label');
    await page.click('button[data-reveal=generator]');
    assert.ok(await page.evaluate(() => {
      const secret = document.querySelector('[data-secret-value]');
      return /^\d{6}$/.test(secret.textContent) && !secret.querySelector('number-flow') && secret.getAnimations({ subtree: true }).length === 0;
    }), 'Generated PIN values must remain static, selectable text');
    return { search: true, rapidUpdates: true, zeroCount: true, reducedMotion: true, rollover: true, counter: true, textUnits: true, staticSecrets: true };
  } finally {
    await page.evaluate(() => { delete window.__numberFlowCheck; });
    await page.cdp('Emulation.setEmulatedMedia', { features: [] });
    await page.cdp('Emulation.clearDeviceMetricsOverride', {});
    url.search = '';
    url.hash = 'library';
    await page.goto(url.href);
  }
}
