// From ego-browser nodejs, import and await verifyTerminal(page, screenshotDirectory).
import assert from 'node:assert/strict';

export default async function verifyTerminal(page, screenshots) {
  const url = new URL(await page.url());
  url.search = `terminal-check=${Date.now()}`;
  url.hash = 'library';
  const layouts = [];
  try {
    await page.cdp('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
    await page.goto(url.href);
    await page.focus('button[data-record=cloudflare]');
    await page.press('button[data-record=cloudflare]', 'ArrowDown');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.record), 'fastmail');
    await page.press('button[data-record=fastmail]', 'Home');
    await page.press('button[data-record=cloudflare]', 'ArrowUp');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.record), 'cloudflare');
    await page.press('button[data-record=cloudflare]', 'End');
    await page.press('button[data-record=pin]', 'ArrowDown');
    assert.equal(await page.evaluate(() => document.activeElement.dataset.record), 'pin');
    await page.press('button[data-record=pin]', 'Enter');
    assert.equal(await page.evaluate(() => document.querySelector('.record-title h2').textContent), 'Travel PIN');
    url.search = `terminal-layout-${Date.now()}`;
    await page.goto(url.href);
    for (const width of [320, 390, 768, 1024, 1440, 1920]) {
      await page.cdp('Emulation.setDeviceMetricsOverride', { width, height: width < 901 ? 844 : 900, deviceScaleFactor: 1, mobile: false });
      for (const view of ['library', 'item', 'generator', 'editor', 'sync', 'settings', 'locked', 'workbench']) {
        url.hash = view;
        await page.goto(url.href);
        const result = await page.evaluate(() => {
          const main = document.querySelector('main'), body = document.querySelector('.app-body');
          const curved = [...document.querySelectorAll('button,input,select,textarea,dialog,.credential,.search,.terminal,.avatar,.sync-config,.sync-symbol,.lock-art,kbd')].filter(el => {
            const rect = el.getBoundingClientRect();
            return rect.width > 0 && rect.height > 0 && parseFloat(getComputedStyle(el).borderTopLeftRadius) !== 0;
          }).map(el => el.className || el.tagName);
          const selected = document.querySelector('.record-row.selected'), primary = document.querySelector('button.primary');
          const selectionReadable = !selected || getComputedStyle(selected).backgroundColor === getComputedStyle(primary).backgroundColor;
          return { overflow: document.documentElement.scrollWidth > innerWidth || body.scrollWidth > body.clientWidth || main.scrollWidth > main.clientWidth, curved, selectionReadable, font: getComputedStyle(main).fontFamily, terminal: document.querySelector('#terminal-command').getBoundingClientRect().bottom <= innerHeight, secretFlow: !!document.querySelector('[data-secret-value] number-flow') };
        });
        assert.ok(!result.overflow, `${width} ${view}: horizontal overflow`);
        assert.ok(result.selectionReadable, `${width} ${view}: reverse-video selection lost its background`);
        assert.deepEqual(result.curved, [], `${width} ${view}: curved general UI`);
        assert.ok(result.font.includes('Atkinson'));
        assert.ok(!result.secretFlow);
        if (width > 900) assert.ok(result.terminal, `${width} ${view}: command dock below viewport`);
        layouts.push({ width, view });
        if (screenshots && [390, 1440].includes(width)) {
          await page.waitForFunction(() => document.getAnimations().every(a => a.playState !== 'running'));
          await page.screenshot({ path: `${screenshots}/${width === 390 ? 'mobile' : 'desktop'}-${view}.png` });
        }
      }
    }
    await page.cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    url.hash = 'library'; await page.goto(url.href);
    await page.click('button[data-record=cloudflare]');
    assert.equal(await page.evaluate(() => location.hash), '#item');
    await page.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await page.waitForFunction(() => document.getAnimations().every(a => a.playState !== 'running'));
    await page.click('.mobile-navigation button[data-view=generator]');
    assert.ok(await page.evaluate(() => document.getAnimations().every(a => a.playState !== 'running')), 'Reduced motion must disable screen entry and cursor motion');
    await page.click('.mobile-navigation button[data-open-commands]');
    assert.ok(await page.evaluate(() => document.getAnimations().every(a => a.playState !== 'running')), 'Reduced motion must disable dialog entry');
    await page.press('#dialog-command', 'Escape');
    return { layouts: layouts.length, squareGeometry: true, monoTypography: true, keyboardBoundaries: true, touchNavigation: true, reducedMotion: true };
  } finally {
    await page.cdp('Emulation.setEmulatedMedia', { features: [] });
    await page.cdp('Emulation.clearDeviceMetricsOverride', {});
    url.search = ''; url.hash = 'library'; await page.goto(url.href);
  }
}
