// Runs in the Google panel before the page's own scripts. Shows "Add to note"
// beside selected text and on pictures, and lets both be dragged out of the
// panel into the notes.
//
// Any page can be open here, so the app only takes messages that start with
// KEY (new for every panel). The page can't read it: this script's variables
// are its own, and what it sends with is taken before the page can replace it.
// It acts only on real clicks and key presses (isTrusted).
(() => {
  'use strict';
  if (window !== window.top) return;
  const KEY = '__KEY__';
  const host = (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.ipc)
    || (window.chrome && window.chrome.webview);
  if (!host) return;
  const post = host.postMessage.bind(host);
  const text = JSON.stringify;
  const send = (message) => post(KEY + text(message));

  const LEAST = 40; // smaller pictures are icons
  const listen = (name, act) => window.addEventListener(name, act, { capture: true, passive: false });

  // ----- the button -----
  let holder, button, offer = null;
  const style = (el, rules) => { for (const k in rules) el.style.setProperty(k, rules[k], 'important'); };
  const build = () => {
    if (holder && holder.isConnected) return;
    holder = document.createElement('div');
    style(holder, { all: 'initial', position: 'fixed', 'z-index': '2147483647', display: 'none' });
    button = document.createElement('button');
    button.textContent = '+ Add to note';
    style(button, {
      font: '600 13px -apple-system, "Segoe UI", sans-serif', color: '#fff', background: '#1a1a1a',
      border: '0', 'border-radius': '14px', padding: '6px 11px', cursor: 'pointer',
      'box-shadow': '0 2px 8px rgba(0,0,0,.35)', 'white-space': 'nowrap',
    });
    holder.attachShadow({ mode: 'closed' }).append(button);
    document.documentElement.append(holder);
  };
  const show = (x, y, what) => {
    build();
    offer = what;
    style(holder, {
      display: 'block',
      left: Math.max(4, Math.min(x, innerWidth - 124)) + 'px',
      top: Math.max(4, Math.min(y, innerHeight - 36)) + 'px',
    });
  };
  const hide = () => { offer = null; if (holder) style(holder, { display: 'none' }); };
  const onButton = (e) => holder && e.target === holder;

  // ----- what is there -----
  const chosen = () => String(getSelection() || '').trim();
  const chosenRects = () => {
    const s = getSelection();
    return s && s.rangeCount && chosen() ? [...s.getRangeAt(0).getClientRects()] : [];
  };
  const inside = (r, x, y) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;
  const pictureAt = (x, y) => document.elementsFromPoint(x, y).find((el) => {
    if (el.tagName !== 'IMG') return false;
    const r = el.getBoundingClientRect();
    return r.width >= LEAST && r.height >= LEAST;
  });
  const picture = (img) => {
    const src = img.currentSrc || img.src || '';
    if (/^(https?|data):/i.test(src)) return { kind: 'picture', src };
    // Made by the page itself: copy its pixels.
    try {
      const c = document.createElement('canvas');
      c.width = img.naturalWidth;
      c.height = img.naturalHeight;
      c.getContext('2d').drawImage(img, 0, 0);
      return { kind: 'picture', src: c.toDataURL('image/png') };
    } catch (_) {
      return null;
    }
  };

  // ----- dragging -----
  // The browser's own drag can't reach the notes, so this does its own:
  // while the button is held the page still hears the mouse outside itself.
  let press = null; // { x, y, what } under a press that may become a drag
  let dragging = false, skipClick = false;
  const at = (e) => ({ x: e.clientX * devicePixelRatio, y: e.clientY * devicePixelRatio });
  const stop = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };
  const cancel = () => { if (dragging) send({ do: 'cancel' }); dragging = false; press = null; };

  listen('mousedown', (e) => {
    skipClick = false;
    if (!e.isTrusted) return;
    if (onButton(e)) return e.preventDefault(); // keep the selection
    press = null;
    if (e.button !== 0) return;
    const { clientX: x, clientY: y } = e;
    if (chosenRects().some((r) => inside(r, x, y))) {
      press = { x, y, what: { kind: 'text', text: chosen() } };
    } else {
      const img = pictureAt(x, y);
      const what = img && picture(img);
      if (what) press = { x, y, what };
      if (!what) hide();
    }
  });
  listen('dragstart', (e) => { if (press) stop(e); });
  listen('selectstart', (e) => { if (press) e.preventDefault(); });
  listen('mousemove', (e) => {
    if (!e.isTrusted) return;
    if (dragging || press) {
      if (!(e.buttons & 1)) return cancel();
      if (!dragging && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 6) {
        dragging = true;
        hide();
        send({ do: 'drag', ...press.what, ...at(e) });
      } else if (dragging) {
        send({ do: 'move', ...at(e) });
      }
      if (dragging) stop(e);
      return;
    }
    if (e.buttons || onButton(e)) return;
    const img = pictureAt(e.clientX, e.clientY);
    if (img) {
      const r = img.getBoundingClientRect();
      const what = picture(img);
      if (what) show(r.left + 6, r.top + 6, what);
    } else if (offer && offer.kind === 'picture') {
      hide();
    }
  });
  listen('mouseup', (e) => {
    if (!e.isTrusted || onButton(e)) return;
    if (dragging) {
      send({ do: 'drop', ...at(e) });
      dragging = false;
      press = null;
      skipClick = true;
      return stop(e);
    }
    press = null;
    // (The selection is settled a moment later.)
    setTimeout(() => {
      const rects = chosenRects();
      const last = rects[rects.length - 1];
      if (last) show(last.right - 60, last.bottom + 6, { kind: 'text', text: chosen() });
      else if (offer && offer.kind === 'text') hide();
    }, 0);
  });
  listen('click', (e) => {
    if (!e.isTrusted) return;
    if (onButton(e)) {
      stop(e);
      if (offer) send({ do: 'add', ...offer });
      hide();
    } else if (skipClick) {
      stop(e); // the end of a drag isn't a click on the link under it
    }
    skipClick = false;
  });
  listen('scroll', hide);
  listen('blur', (e) => { if (e.target === window) cancel(); });
  listen('keydown', (e) => {
    if (!e.isTrusted) return;
    if (e.key === 'Escape') { cancel(); hide(); }
    // The app has no Edit menu, which Cmd+C in a web view on a Mac needs.
    if (e.metaKey && !e.ctrlKey && !e.altKey && e.key === 'c' && chosen()) {
      send({ do: 'copy', text: chosen() });
    }
  });
})();
