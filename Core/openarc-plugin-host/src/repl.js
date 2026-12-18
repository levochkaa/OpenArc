((request, print) => {
  const call = (method, params = {}) => {
    const reply = JSON.parse(request(method, JSON.stringify(params)));
    if (reply.error) throw new Error(reply.error);
    return reply.result;
  };
  const format = value => typeof value === 'string' ? value : JSON.stringify(value) ?? String(value);
  const display = (...values) => {
    if (!print(values.map(format).join(' '))) throw new Error('Output exceeds 256 KiB. Display a smaller selection.');
  };
  const target = ref => ref.startsWith('@') ? {ref} : {selector: ref};
  const page = {
    open: url => call('open', {url}),
    goto: url => call('navigate', {url}),
    tabs: () => call('tabs'),
    use: tab => call('use', {tab}),
    close: () => call('close'),
    snapshot: options => call('snapshot', options).snapshot,
    read: selector => call('read', {selector}).text,
    find: query => call('find', {query}).snapshot,
    form: () => call('form').snapshot,
    fill: (ref, text) => call('fill', {...target(ref), text}),
    fillForm: pairs => {
      for (const [ref, value] of Array.isArray(pairs) ? pairs : Object.entries(pairs))
        page.fill(ref, String(value));
      return page.form();
    },
    choose: (ref, value) => call('choose', {...target(ref), values: [value].flat()}),
    press: key => call('press', {key}),
    type: text => call('type', {text}),
    mouse: (action, x, y, toX, toY) => call('mouse', {action, x, y, toX, toY}),
    scroll: (dy, dx = 0) => call('scroll', {dy, dx}),
    wait: what => call('wait', typeof what === 'number' ? {ms: what} :
      typeof what === 'string' ? {selector: what} : what),
    screenshot: options => call('screenshot', options),
    evaluate: (fn, ...args) => call('eval', {script: typeof fn === 'function'
      ? '(' + fn + ')(...' + JSON.stringify(args) + ')' : fn}).value,
  };
  for (const method of ['back', 'forward', 'reload']) page[method] = () => call(method);
  for (const method of ['click', 'dblclick', 'hover', 'check', 'uncheck'])
    page[method] = ref => call(method, target(ref));
  page.select = page.choose;
  page.here = () => page.snapshot({interactive: true});
  page.locator = ref => ({
    click: () => page.click(ref), fill: text => page.fill(ref, text), hover: () => page.hover(ref),
    check: () => page.check(ref), uncheck: () => page.uncheck(ref), select: value => page.choose(ref, value),
  });
  Object.assign(globalThis, {
    page, display, console: {log: display}, openTab: page.open, listTabs: page.tabs, useTab: page.use,
    closeTab: tab => call('close', {tab}),
  });
})
