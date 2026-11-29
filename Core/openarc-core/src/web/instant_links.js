(() => {
  const engineHost = location.hostname.split('.').slice(-2).join('.');
  const ad = '[data-text-ad],.b_ad,.ads-ad,[data-testid="ad"],.result--ad,.ad_result,[data-type="ad"]';
  const unwrap = href => {
    let url;
    try { url = new URL(href, location.href); } catch (e) { return null; }
    const p = url.searchParams;
    if (url.pathname === '/url' && (p.get('q') || p.get('url'))) return p.get('q') || p.get('url');
    if (url.pathname === '/l/' && p.get('uddg')) return p.get('uddg');
    if (url.hostname.endsWith('bing.com') && url.pathname.startsWith('/ck/') && p.get('u')) {
      const u = p.get('u').replace(/^a1/, '').replace(/-/g, '+').replace(/_/g, '/');
      try { return atob(u + '='.repeat((4 - u.length % 4) % 4)); } catch (e) { return null; }
    }
    const ru = url.pathname.match(/\/RU=([^/]+)\//);
    if (ru) { try { return decodeURIComponent(ru[1]); } catch (e) { return null; } }
    return url.href;
  };
  const out = [];
  for (const selector of [/*SELECTORS*/]) {
    let anchors;
    try { anchors = document.querySelectorAll(selector); } catch (e) { continue; }
    for (const a of anchors) {
      if (a.closest(ad) || a.closest('header,nav,footer')) continue;
      const target = unwrap(a.getAttribute('href') || '');
      if (!target || !/^https?:/.test(target)) continue;
      let host;
      try { host = new URL(target).hostname; } catch (e) { continue; }
      // Google's /goto, Brave's /go and Baidu's /link hide the address; following them is a click.
      const redirect = /baidu\.com\/link/.test(target) || /^https?:\/\/[^/]*google\.[^/]+\/(goto|url)\?/.test(target)
        || /^https:\/\/search\.brave\.com\/go\//.test(target);
      if (!redirect && (host === engineHost || host.endsWith('.' + engineHost))) continue;
      if (!out.includes(target)) out.push(target);
    }
    if (out.length >= 5) break;
  }
  return JSON.stringify(out.slice(0, 8));
})()