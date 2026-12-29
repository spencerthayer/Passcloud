import assert from 'node:assert/strict';

export async function verify(page, base, output) {
  const fs = await import('node:fs/promises');
  await fs.mkdir(output, { recursive: true });
  const results = [];
  try {
    for (const width of [320, 390, 768, 1024, 1440, 1920, 2560, 3440]) {
      for (const [mode, screen] of [['browse', 'records'], ['browse', 'detail'], ['browse', 'recipe'], ['edit', 'recipe']]) {
        await page.cdp('Emulation.setDeviceMetricsOverride', { width, height: width <= 900 ? 844 : 1080, deviceScaleFactor: 1, mobile: false });
        await page.goto(`${base}?mode=${mode}&screen=${screen}`);
        await page.waitForFunction(() => document.body.dataset.ready === 'true', undefined, { timeout: 5000 });
        const layout = await page.evaluate(() => {
          const visible = el => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
          const rect = el => ({ x: el.getBoundingClientRect().x, right: el.getBoundingClientRect().right, width: el.getBoundingClientRect().width, height: el.getBoundingClientRect().height });
          return {
            width: innerWidth,
            overflow: document.documentElement.scrollWidth > innerWidth || [...document.querySelectorAll('.workspace, .study-pane')].filter(visible).some(el => el.scrollWidth > el.clientWidth + 1),
            panes: [...document.querySelectorAll('.study-pane')].filter(visible).map(el => el.className),
            buttonsDisabled: [...document.querySelectorAll('button')].every(el => el.disabled),
            smallPhoneTargets: innerWidth <= 900 ? [...document.querySelectorAll('.phone-actions > *, .record-tabs > a, .detail-mobile-back > a, .mobile-recipe-link, .mobile-unchanged > summary')].filter(visible).filter(el => rect(el).height < 44).length : 0,
            footerInside: rect(document.querySelector('.phone-actions')).right <= innerWidth + 1,
            navWidth: rect(document.querySelector('.workspace-nav')).width,
            paneRight: Math.max(...[...document.querySelectorAll('.study-pane')].filter(visible).map(el => rect(el).right)),
            rounded: [...document.querySelectorAll('.study-button, .study-search, .sample-row')].filter(visible).some(el => getComputedStyle(el).borderRadius !== '0px'),
            fontLoaded: document.fonts.check('15px "JetBrains Mono"'),
            secretsAnimated: !!document.querySelector('.study-secret number-flow'),
            recipeActionsVisible: innerWidth <= 900 || [...document.querySelectorAll('.recipe-action > *')].every(el => rect(el).height > 0 && el.getBoundingClientRect().bottom <= innerHeight),
            counters: [...document.querySelectorAll('[data-count] number-flow')].length,
          };
        });
        assert.equal(layout.overflow, false, `horizontal overflow at ${width}, ${mode}/${screen}`);
        assert.equal(layout.buttonsDisabled, true, 'Mockup must not imply working password actions');
        assert.equal(layout.smallPhoneTargets, 0, `small touch target at ${width}`);
        assert.equal(layout.rounded, false, 'General UI stays square');
        assert.equal(layout.fontLoaded, true, 'Reuse the actual app font');
        assert.equal(layout.secretsAnimated, false, 'Do not animate secret characters');
        assert.equal(layout.recipeActionsVisible, true, 'Desktop draft actions remain visible without scrolling');
        assert.ok(layout.counters > 0, 'NumberFlow is retained for nonsecret numbers');
        if (width <= 900) assert.equal(layout.panes.length, 1, `one mobile task at a time, ${width}`);
        if (width > 1500) {
          assert.ok(layout.panes.length === 3 && layout.navWidth > 0, 'Wide layout shows navigation, browser, detail and recipe');
          assert.ok(Math.abs(layout.paneRight - width) <= 1, 'Use available width instead of a centered fixed-width canvas');
        }
        results.push({ width, mode, screen, passed: true });
      }
    }
    for (const [name, width, height, mode, screen] of [
      ['desktop-browse', 1920, 1080, 'browse', 'records'],
      ['desktop-draft', 1920, 1080, 'edit', 'recipe'],
      ['ultrawide-browse', 3440, 1440, 'browse', 'records'],
      ['mobile-records', 390, 844, 'browse', 'records'],
      ['mobile-detail', 390, 844, 'browse', 'detail'],
      ['mobile-recipe', 390, 844, 'browse', 'recipe'],
      ['mobile-draft', 390, 844, 'edit', 'recipe'],
    ]) {
      await page.cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      await page.goto(`${base}?mode=${mode}&screen=${screen}`);
      await page.waitForFunction(() => document.body.dataset.ready === 'true', undefined, { timeout: 5000 });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await page.screenshot({ path: `${output}/${name}.png` });
    }
    await page.cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await page.goto(`${base}?mode=edit&screen=recipe`);
    await page.waitForFunction(() => document.body.dataset.ready === 'true', undefined, { timeout: 5000 });
    await page.click('css:.mobile-unchanged > summary');
    assert.equal(await page.evaluate(() => document.querySelector('.mobile-unchanged').open && [...document.querySelectorAll('.mobile-unchanged .study-kv')].filter(el => el.getClientRects().length).length === 5), true, 'Unchanged inputs remain accessible through the mobile disclosure');
    assert.equal(await page.evaluate(() => document.querySelector('.phone-actions .primary').getBoundingClientRect().bottom <= innerHeight), true, 'Mobile save action remains in reach with the disclosure open');
    await page.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await page.goto(`${base}?mode=edit&screen=recipe`);
    await page.waitForFunction(() => document.body.dataset.ready === 'true', undefined, { timeout: 5000 });
    const running = await page.evaluate(() => document.getAnimations({ subtree: true }).filter(a => a.playState === 'running').length);
    assert.equal(running, 0, 'Reduced-motion layout is still');
    const report = { layouts: results.length, checks: ['no horizontal overflow', 'single-pane mobile', 'wide panes span the viewport', '44px primary touch targets', 'square controls', 'self-hosted app font', 'disabled mock actions', 'NumberFlow nonsecret counts', 'reduced motion'], results };
    await fs.writeFile(`${output}/verification.json`, `${JSON.stringify(report, null, 2)}\n`);
    return report;
  } finally {
    await page.cdp('Emulation.clearDeviceMetricsOverride', {});
    await page.cdp('Emulation.setEmulatedMedia', { features: [] });
  }
}
