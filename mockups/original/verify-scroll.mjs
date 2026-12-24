// From ego-browser nodejs, import this module and await verifyScroll(page).
import assert from 'node:assert/strict';

export default async function verifyScroll(page) {
  const url = new URL(await page.url());
  const passed = [];
  const positions = () => page.evaluate(() => ['.app-body', '#main', '.rail'].map(selector => {
    const el = document.querySelector(selector);
    return { selector, top: el.scrollTop, max: Math.max(0, el.scrollHeight - el.clientHeight) };
  }));
  async function staysPut(selector, name, scroll = false) {
    await page.hover(selector);
    if (scroll) {
      await page.evaluate(selector => {
        const el = document.querySelector(selector);
        const main = document.querySelector('#main');
        const pane = getComputedStyle(main).overflowY === 'auto' ? main : document.querySelector('.app-body');
        const rect = el.getBoundingClientRect();
        const delta = rect.top - pane.getBoundingClientRect().top - (pane.clientHeight - rect.height) / 2;
        pane.scrollBy({ top: pane.scrollTop === 0 ? Math.max(40, delta) : delta, behavior: 'instant' });
      }, selector);
    }
    const before = await positions();
    assert.ok(before.some(p => p.top > 0), `${name}: the test must start scrolled`);
    await page.click(selector);
    if (selector.includes('data-copy')) await page.waitForFunction(() => !!document.querySelector('#feedback').textContent);
    const after = await positions();
    for (let i = 0; i < before.length; i++) {
      assert.ok(Math.abs(after[i].top - Math.min(before[i].top, after[i].max)) <= 1,
        `${name}: ${before[i].selector} jumped from ${before[i].top} to ${after[i].top}`);
    }
    assert.equal(await page.evaluate(() => window.scrollY), 0, `${name}: document scrolled`);
    passed.push(name);
  }
  try {
    for (const [device, width, height] of [['mobile', 390, 640], ['desktop', 1440, 540]]) {
      await page.cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
      url.search = `scroll-check=${device}-${Date.now()}`;
      url.hash = 'generator';
      await page.goto(url.href);
      await page.waitForSelector('button[data-reveal=generator]');
      await staysPut('button[data-reveal=generator]', `${device}: reveal`);
      await staysPut('button[data-copy=generator]', `${device}: copy`);
      await staysPut('button[data-reset-generator]', `${device}: reset`);
      await staysPut('button[data-type=pin]', `${device}: generator type`, true);
      const navigation = device === 'mobile' ? '.mobile-navigation' : '.rail nav';
      await page.click(`${navigation} button[data-view=settings]`);
      assert.ok((await positions()).every(p => p.top === 0), `${device}: a new screen must start at the top`);
      passed.push(`${device}: new-screen navigation`);
      await staysPut('button[data-theme-choice=light]', `${device}: appearance`, true);
      await page.click(`${navigation} button[data-view=library]`);
      await staysPut('button[data-sort]', `${device}: sort`, true);
      if (device === 'desktop') await staysPut('button[data-favorite=github]', `${device}: favorite`);
    }
    return passed;
  } finally {
    await page.cdp('Emulation.clearDeviceMetricsOverride', {});
    url.search = '';
    url.hash = 'library';
    await page.goto(url.href);
  }
}
