async (request) => {
  const { goal, selector, value, wait } = request;
  function locate(root = document) {
    if (!selector) return null;
    const hit = root.querySelector(selector);
    if (hit) return hit;
    for (const el of root.querySelectorAll('*')) {
      if (el.shadowRoot) {
        const match = locate(el.shadowRoot);
        if (match) return match;
      }
    }
    return null;
  }
  const bodyText = () => document.body?.innerText.trim() || '';
  const ready = () => {
    if (goal === 'wait_for_text') return bodyText().includes(value);
    if (selector && goal !== 'screenshot') return !!locate();
    if (goal === 'extract_title') return !!document.title || document.contentType.includes('json');
    if (wait) return !/^(?:loading|please wait)?[.… ]*$/i.test(bodyText());
    return true;
  };
  if (!ready()) await new Promise((resolve, reject) => {
    const observer = new MutationObserver(() => {
      try { if (ready()) { observer.disconnect(); resolve(); } }
      catch (error) { observer.disconnect(); reject(error); }
    });
    observer.observe(document, {subtree:true,childList:true,characterData:true,attributes:true});
    if (ready()) { observer.disconnect(); resolve(); }
  });
  const el = locate();
  if (el && (el.disabled || el.getAttribute('aria-disabled') === 'true') &&
      ['click','fill','type_text','check','uncheck','select'].includes(goal))
    throw new Error('disabled control');
  switch (goal) {
    case 'click': el.click(); break;
    case 'check': case 'uncheck':
      if (el.type !== 'checkbox') throw new Error('checkbox required');
      if (el.checked !== (goal === 'check')) el.click();
      break;
    case 'fill': case 'type_text': case 'select': {
      if (!['INPUT','TEXTAREA','SELECT'].includes(el.tagName) || el.readOnly ||
          ['password','file','hidden'].includes(el.type)) throw new Error('unsupported field');
      el.focus();
      const next = goal === 'type_text' ? el.value + value : value;
      const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el),'value').set;
      setter.call(el, next);
      if (el.value !== next) throw new Error('invalid value');
      el.dispatchEvent(new Event('input',{bubbles:true}));
      el.dispatchEvent(new Event('change',{bubbles:true}));
      break;
    }
    case 'scroll': window.scrollBy(0, Number(value ?? 650)); break;
    case 'hover': el.dispatchEvent(new MouseEvent('mouseover',{bubbles:true})); break;
    case 'press': (el || document.activeElement).focus(); break;
  }
  const rect = el?.getBoundingClientRect();
  const jsonBody = document.contentType.includes('json') ? document.querySelector('pre')?.textContent : null;
  return {url:location.href,html:document.documentElement.outerHTML,jsonBody,
    clip:rect && {x:rect.x+scrollX,y:rect.y+scrollY,width:rect.width,height:rect.height,scale:1},
    shadowText:el?.getRootNode() instanceof ShadowRoot ? el.innerText : null};
}
