/* Appearance and layout settings. Saved natively outside the vault (they style the lock
   screen too), so they hold only fixed choices and colors: never inventory or search text. */
(function (root) {
  'use strict';
  var DEFAULTS = { theme: 'graphite', accent: '#66e1dc', background: 'glow', backgroundColor: '', textSize: '100', density: 'comfortable', corners: 'rounded', sidebar: 'left', cardSize: 'standard', defaultView: 'cards', startPage: 'firearms', showStats: true, motion: 'system' };
  var THEMES = {
    graphite: { label: 'Graphite', bg: '#0b1017', text: '#e6edf5', warn: '#f2c279', danger: '#ffaaa6' },
    midnight: { label: 'Midnight', bg: '#04060c', text: '#dce4f2', warn: '#f2c279', danger: '#ffaaa6' },
    slate: { label: 'Slate', bg: '#1a1e25', text: '#e9ecf1', warn: '#f2c279', danger: '#ffaaa6' },
    light: { label: 'Light', bg: '#f2f4f7', text: '#16202b', warn: '#8a5a00', danger: '#b3261e' },
    contrast: { label: 'High contrast', bg: '#000000', text: '#ffffff', warn: '#ffd166', danger: '#ff8a80' }
  };
  var ACCENTS = [['Cyan', '#66e1dc'], ['Blue', '#6aa8ff'], ['Green', '#6fdc8c'], ['Amber', '#f2b84b'], ['Orange', '#ff8a4c'], ['Rose', '#ff6f91'], ['Violet', '#a78bfa']];
  var CHOICES = {
    theme: Object.keys(THEMES), background: ['glow', 'solid', 'gradient', 'grid', 'dots'], textSize: ['90', '100', '112', '125'],
    density: ['comfortable', 'compact'], corners: ['rounded', 'sharp'], sidebar: ['left', 'right'], cardSize: ['compact', 'standard', 'large'],
    defaultView: ['cards', 'table'], startPage: ['firearms', 'ammunition', 'optics', 'accessories', 'journal'], motion: ['system', 'reduce']
  };
  var COLOR = /^#[0-9a-fA-F]{6}$/;

  // Same rules as the native validator; anything unexpected falls back to the default.
  function normalize(value) {
    var input = value && typeof value === 'object' ? value : {}, out = {};
    Object.keys(DEFAULTS).forEach(function (key) {
      var v = input[key];
      if (key === 'showStats') out[key] = typeof v === 'boolean' ? v : DEFAULTS[key];
      else if (key === 'accent') out[key] = typeof v === 'string' && COLOR.test(v) ? v.toLowerCase() : DEFAULTS[key];
      else if (key === 'backgroundColor') out[key] = typeof v === 'string' && (v === '' || COLOR.test(v)) ? v.toLowerCase() : '';
      else out[key] = CHOICES[key].indexOf(v) >= 0 ? v : DEFAULTS[key];
    });
    return out;
  }
  function rgb(hex) { return [1, 3, 5].map(function (i) { return parseInt(hex.slice(i, i + 2), 16); }); }
  function hex(c) { return '#' + c.map(function (v) { return Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0'); }).join(''); }
  function luminance(color) {
    var c = rgb(color).map(function (v) { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  }
  function contrast(a, b) { var x = luminance(a), y = luminance(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); }
  function mix(a, b, t) { var x = rgb(a), y = rgb(b); return hex(x.map(function (v, i) { return v * (1 - t) + y[i] * t; })); }
  // Accents double as text colors, so shift them toward the text color until readable.
  function readable(color, bg, text, minimum) {
    for (var t = 0; t <= 1; t += 0.05) { var c = mix(color, text, t); if (contrast(c, bg) >= minimum) return c; }
    return text;
  }
  // Resolves saved settings into the concrete colors applied to the page.
  function palette(settings) {
    var s = normalize(settings), theme = THEMES[s.theme], bg = s.backgroundColor || theme.bg, text = theme.text;
    if (contrast(text, bg) < 4.5) text = contrast('#f4f7fb', bg) >= contrast('#111820', bg) ? '#f4f7fb' : '#111820';
    var light = luminance(bg) > luminance(text), accent = readable(s.accent, bg, text, 3);
    return {
      bg: bg, text: text, strong: light ? mix(text, '#000000', 0.5) : mix(text, '#ffffff', 0.5), accent: accent,
      onAccent: contrast('#0a1a20', accent) >= contrast('#ffffff', accent) ? '#0a1a20' : '#ffffff',
      warn: readable(theme.warn, bg, text, 3), danger: readable(theme.danger, bg, text, 3), scheme: light ? 'light' : 'dark'
    };
  }

  var api = { DEFAULTS: DEFAULTS, THEMES: THEMES, ACCENTS: ACCENTS, normalize: normalize, palette: palette, contrast: contrast };
  root.ArmorySettings = api;
  if (typeof module !== 'undefined' && module.exports) { module.exports = api; return; }

  var saved = normalize(), draft = normalize(), busy = false;
  var $ = function (id) { return document.getElementById(id); };
  var native = function () { return root.__TAURI__ && root.__TAURI__.core; };
  // app.js keeps vault state in script-scoped `let` bindings, not window properties.
  /* global vaultReady, vaultEpoch */
  var unlocked = function () { return typeof vaultReady !== 'undefined' && vaultReady; };
  var lockEpoch = function () { return typeof vaultEpoch !== 'undefined' ? vaultEpoch : 0; };

  function apply(settings) {
    var s = normalize(settings), p = palette(s), html = document.documentElement, body = document.body;
    if (html && html.style && html.style.setProperty) {
      [['--bg', p.bg], ['--text', p.text], ['--text-strong', p.strong], ['--accent', p.accent], ['--on-accent', p.onAccent], ['--warn', p.warn], ['--danger', p.danger]].forEach(function (pair) { html.style.setProperty(pair[0], pair[1]); });
      html.style.colorScheme = p.scheme;
    }
    if (body && body.dataset) {
      body.dataset.background = s.background; body.dataset.density = s.density; body.dataset.corners = s.corners; body.dataset.sidebar = s.sidebar;
      body.dataset.cards = s.cardSize; body.dataset.stats = s.showStats ? 'shown' : 'hidden'; body.dataset.motion = s.motion;
    }
    var webview = root.__TAURI__ && root.__TAURI__.webview;
    if (webview && webview.getCurrentWebview) webview.getCurrentWebview().setZoom(Number(s.textSize) / 100).catch(function () {});
  }
  async function load() {
    try { saved = normalize(native() ? await native().invoke('get_settings') : null); } catch (error) { saved = normalize(); }
    draft = normalize(saved); apply(saved); return saved;
  }

  // Settings dialog: changes preview live and are reverted unless saved.
  function swatches() {
    return ACCENTS.map(function (a) { return '<button type="button" class="swatch" data-accent="' + a[1] + '" aria-label="' + a[0] + ' accent" title="' + a[0] + '"></button>'; }).join('');
  }
  function fill() {
    ['theme', 'background', 'textSize', 'density', 'corners', 'sidebar', 'cardSize', 'defaultView', 'startPage', 'motion'].forEach(function (key) { $('setting-' + key).value = draft[key]; });
    $('setting-accent').value = draft.accent; $('setting-showStats').checked = draft.showStats;
    $('setting-customBackground').checked = !!draft.backgroundColor;
    $('setting-backgroundColor').disabled = !draft.backgroundColor;
    $('setting-backgroundColor').value = draft.backgroundColor || THEMES[draft.theme].bg;
    document.querySelectorAll('#settingsDialog .swatch').forEach(function (b) { b.setAttribute('aria-pressed', String(b.dataset.accent === draft.accent)); });
    var p = palette(draft); $('settingsContrast').hidden = p.accent === draft.accent;
    $('settingsError').hidden = true;
  }
  function read() {
    var next = {};
    ['theme', 'background', 'textSize', 'density', 'corners', 'sidebar', 'cardSize', 'defaultView', 'startPage', 'motion'].forEach(function (key) { next[key] = $('setting-' + key).value; });
    next.accent = $('setting-accent').value; next.showStats = $('setting-showStats').checked;
    next.backgroundColor = $('setting-customBackground').checked ? $('setting-backgroundColor').value : '';
    return normalize(next);
  }
  function preview(next) { draft = normalize(next); apply(draft); fill(); }
  function open() {
    if (!unlocked() || document.querySelector('dialog[open]')) return;
    draft = normalize(saved); $('setting-accentSwatches').innerHTML = swatches();
    // Inline style attributes are blocked by the CSP; set swatch colors through the CSSOM.
    document.querySelectorAll('#settingsDialog .swatch').forEach(function (b) { b.style.setProperty('--swatch', b.dataset.accent); });
    fill(); $('settingsDialog').showModal();
  }
  function close() { if ($('settingsDialog').open) $('settingsDialog').close(); }
  async function save(event) {
    event.preventDefault(); if (busy) return;
    var next = read(), epoch = lockEpoch(); busy = true; $('saveSettings').disabled = true;
    try {
      var stored = normalize(await native().invoke('save_settings', { value: next }));
      if (epoch !== lockEpoch()) return;
      saved = stored; close(); root.toast && root.toast('Settings saved.');
    } catch (error) {
      if (epoch === lockEpoch()) { $('settingsError').textContent = String(error); $('settingsError').hidden = false; }
    } finally { busy = false; $('saveSettings').disabled = false; }
  }
  // Applies the saved start page and inventory view right after unlocking.
  function start() {
    if (root.JournalUI && root.JournalUI.setView) root.JournalUI.setView(saved.defaultView === 'table');
    if (saved.startPage === 'journal') { if (root.JournalUI) root.JournalUI.show(); }
    else if (root.selectCategory) root.selectCategory(saved.startPage);
  }

  if ($('settingsDialog')) {
    $('settingsButton').addEventListener('click', open);
    $('settingsForm').addEventListener('submit', save);
    $('settingsForm').addEventListener('input', function (event) { if (event.target.id !== 'setting-backgroundColor' || $('setting-customBackground').checked) preview(read()); });
    $('settingsForm').addEventListener('change', function (event) { if (event.target.id === 'setting-customBackground') preview(read()); });
    $('setting-accentSwatches').addEventListener('click', function (event) { var b = event.target.closest('[data-accent]'); if (b) { $('setting-accent').value = b.dataset.accent; preview(read()); } });
    $('resetSettings').addEventListener('click', function () { preview(DEFAULTS); });
    $('cancelSettings').addEventListener('click', close);
    $('closeSettings').addEventListener('click', close);
    $('settingsDialog').addEventListener('close', function () { draft = normalize(saved); apply(saved); });
    document.addEventListener('keydown', function (event) { if (event.ctrlKey && !event.altKey && !event.metaKey && event.key === ',') { event.preventDefault(); open(); } });
  }
  api.load = load; api.apply = apply; api.open = open; api.close = close; api.start = start;
})(globalThis);
