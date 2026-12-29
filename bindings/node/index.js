'use strict';
const { Native } = require('./unrender.node');
class Page {
  constructor(browser, result, session) {
    this.browser = browser;
    this.result = result;
    this.session = session;
  }
  async markdown() {
    const data = this.result.data;
    return typeof data === 'string' ? data : JSON.stringify(data);
  }
  async actions() { return this.result.actions; }
  async links() { return this.result.actions.filter(node => node.role === 'a'); }
  async metrics() { return this.result.metrics; }
  async extract(options = {}) {
    return this.browser.open(this.result.final_url, {session: this.session, ...options});
  }
}
class Browser {
  #native;
  #serial = 0;
  constructor({mode='adaptive',fallback='chromium',headless=true,executable}={}) {
    this.mode = mode;
    this.#native = new Native(headless, fallback === 'chromium', executable);
  }
  async open(url, {signal, execution, goal='extract_main_content', ...options}={}) {
    if (signal?.aborted) throw signal.reason;
    const payload = JSON.stringify({url,goal,execution:{mode:this.mode,...execution},...options});
    const id = ++this.#serial;
    const cancel = () => this.#native.cancel(id);
    this.#native.prepare(id);
    signal?.addEventListener('abort',cancel,{once:true});
    try {
      const data = await this.#native.execute(payload,id);
      if (signal?.aborted) throw signal.reason;
      return new Page(this,JSON.parse(data),options.session);
    } finally { signal?.removeEventListener('abort',cancel); }
  }
  async snapshot(id) { return JSON.parse(await this.#native.state(id,'snapshot')); }
  async diff(id) { return JSON.parse(await this.#native.state(id,'diff')); }
  async closeSession(id) { await this.#native.state(id,'close'); }
  async close() { await this.#native.close(); }
}
exports.Browser = Browser;
exports.Page = Page;
