import {Browser} from '../../bindings/node/index.js';

async function read(url: string) {
  const browser = new Browser();
  try {
    const page = await browser.open(url);
    console.log(await page.markdown(), await page.metrics());
  } finally {
    await browser.close();
  }
}
void read("https://example.com");
