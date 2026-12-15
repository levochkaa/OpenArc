// Sample the top of the visible document. Return only packed RGB and a light-ink bit.
// A translucent header borrows the colors behind it, including the page canvas.
(() => {
    const root = document.documentElement;
    if (!root || !innerWidth) return null;
    const stack = new Set(document.elementsFromPoint(innerWidth / 2, 1));
    stack.add(document.body);
    stack.add(root);
    let remaining = 1;
    const rgb = [0, 0, 0];
    for (const node of stack) {
        if (!node) continue;
        const color = getComputedStyle(node).backgroundColor;
        if (!/^rgba?\(/.test(color)) continue;
        const components = color.match(/[\d.]+/g).map(Number);
        const alpha = (components[3] ?? 1) * remaining;
        for (let i = 0; i < 3; i++) rgb[i] += alpha * components[i];
        remaining -= alpha;
        if (remaining <= 0) break;
    }
    const scheme = getComputedStyle(root).colorScheme;
    const dark = scheme.includes("dark") && (!scheme.includes("light") || matchMedia("(prefers-color-scheme: dark)").matches);
    const [r, g, b] = rgb.map(v => Math.round(v + remaining * (dark ? 18 : 255)));
    const lightInk = (299 * r + 587 * g + 114 * b) < 150000;
    return (lightInk << 24) | (r << 16) | (g << 8) | b;
})()
