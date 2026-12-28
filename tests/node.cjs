const assert = require('node:assert/strict');
const { Browser } = require(process.argv[3] || '../bindings/node');
async function run() {
  const url = process.argv[2];
  const browser = new Browser();
  try {
    const p = await browser.open(url, {session:'demo'});
    assert.equal(p.result.status,'complete');
    assert.match(await p.markdown(),/Local title/);
    assert.equal((await p.links()).length, 1);
    assert.equal((await browser.snapshot('demo')).revision, 1);
    assert.equal((await p.extract({goal:'extract_title'})).result.data,'Local title');
    assert.equal((await browser.diff('demo')).current_revision, 2);
    await browser.closeSession('demo');
    const controller = new AbortController();
    const slow = browser.open(url + 'slow', {signal:controller.signal});
    setTimeout(()=>controller.abort(),20);
    await assert.rejects(slow, {name:'AbortError'});
    await assert.rejects(browser.open("file:///anything"));
  } finally { await browser.close(); }
}
run().then(()=>console.log('Node API passed')).catch(e=>{console.error(e);process.exitCode=1});
