// The "Actions" list of a thing in Alfred (SPEC-011 T-3, T-3b): open it with the button, then choose an entry by its words.
// `pickBtn` takes the button itself (a button of a panel), `pick` the row that holds the button (a branch, a stash, a name).
export async function openBtn(page, btn) {
  await page.click(btn);
  await page.waitForSelector('#ctx:not([hidden])');
}
export async function pickBtn(page, btn, text) {
  await openBtn(page, btn);
  await page.click(`#ctx button:has-text("${text}")`);
}
export const pick = (page, row, text) => pickBtn(page, `${row} button[aria-haspopup=menu]`, text);
// The open list as data: text, the reason of a grey entry, and whether the entry is dangerous.
export const entries = (page) => page.evaluate(() => [...document.querySelectorAll('#ctx button')].map((b) => ({
  text: [...b.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent).join(''),
  off: b.getAttribute('aria-disabled') === 'true' ? b.querySelector('.why')?.textContent || '?' : '',
  danger: b.classList.contains('ctx-danger'),
})));
export const close = async (page) => { await page.keyboard.press('Escape'); await page.waitForSelector('#ctx', { state: 'hidden' }); };
