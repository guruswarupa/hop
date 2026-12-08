// Plumbing shared by every screen: talking to the Rust side, building DOM, icons, time, toasts.
import { ICONS } from "./icons.js";

const tauri = window.__TAURI__;

/** Calls the core: `hop("home_timeline", { limit: 30 })`. Rejects with a readable message. */
export const hop = (method, args = {}) => tauri.core.invoke("api", { method, args });
export const invoke = (cmd, args = {}) => tauri.core.invoke(cmd, args);

const listeners = new Set();
tauri.event.listen("hop-event", (e) => listeners.forEach((f) => f(e.payload)));
/** Subscribes to core events. Returns an unsubscribe function. */
export const onEvent = (f) => (listeners.add(f), () => listeners.delete(f));
/** Subscribes to one of the Rust side's own events (not the core's), e.g. sound problems. */
export const onTauri = (name, f) => tauri.event.listen(name, (e) => f(e.payload));

/** Builds an element. Children can be strings, nodes, arrays or null. */
export function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "on") for (const [ev, fn] of Object.entries(v)) el.addEventListener(ev, fn);
    else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, v);
  }
  add(el, kids);
  return el;
}
function add(el, kids) {
  for (const k of kids) {
    if (k == null || k === false) continue;
    if (Array.isArray(k)) add(el, k);
    else el.append(k.nodeType ? k : document.createTextNode(String(k)));
  }
}
export const clear = (el) => { while (el.firstChild) el.firstChild.remove(); return el; };

/** Runs `fn` once, `ms` after the calls stop: a burst of events becomes one refresh. */
export function debounce(fn, ms = 300) {
  let t;
  return (...args) => { clearTimeout(t); t = setTimeout(() => fn(...args), ms); };
}

/**
 * Replaces what is inside `el` in a single step, and only if `sig` (a string describing the data)
 * differs from last time. A refresh that finds nothing new changes nothing on screen: no blink, no
 * lost scroll position. `build()` returns the new children. Returns true if the screen changed.
 */
export function paint(el, sig, build) {
  if (el._sig === sig) return false;
  const top = el.scrollTop;
  el.replaceChildren(...[].concat(build()).flat().filter((n) => n != null && n !== false));
  el._sig = sig;
  el.scrollTop = top;
  return true;
}

const NS = "http://www.w3.org/2000/svg";
export function svg(tag, attrs = {}, ...kids) {
  const el = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
  kids.forEach((k) => k && el.append(k));
  return el;
}

/** One of Hop's own icons, by its name in HopIcons.kt (Home, Heart, Phone, ...). */
export function icon(name, size = 22, cls = "") {
  const d = ICONS[name];
  const el = svg("svg", { viewBox: "0 0 24 24", width: size, height: size, class: "icon " + cls, "aria-hidden": "true" });
  if (!d) return el;
  for (const p of d.p) {
    el.append(svg("path", {
      d: p,
      fill: d.f ? "currentColor" : "none",
      stroke: "currentColor",
      "stroke-width": d.s,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
    }));
  }
  return el;
}

// ---- time ---------------------------------------------------------------------------------
export function ago(ts) {
  const s = Math.max(0, (Date.now() - ts) / 1000);
  if (s < 45) return "now";
  if (s < 3600) return Math.round(s / 60) + "m";
  if (s < 86400) return Math.round(s / 3600) + "h";
  const d = new Date(ts);
  const sameYear = d.getFullYear() === new Date().getFullYear();
  return d.toLocaleDateString(undefined, sameYear ? { month: "short", day: "numeric" } : { year: "numeric", month: "short", day: "numeric" });
}
export const clock = (ts) => new Date(ts).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
export function duration(ms) {
  const t = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(t / 60), s = t % 60;
  return String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0");
}

// ---- text ----------------------------------------------------------------------------------
const MENTION = /@[a-z0-9]+\.[a-z2-7]{4}|@[A-Za-z0-9_]{2,}/g;
/** Post text with @mentions as links. `go` opens a search for the mention. */
export function richText(text, go) {
  const out = [];
  let last = 0;
  for (const m of text.matchAll(MENTION)) {
    out.push(text.slice(last, m.index));
    out.push(h("a", { class: "mention", href: "#", on: { click: (e) => { e.preventDefault(); e.stopPropagation(); go(m[0]); } } }, m[0]));
    last = m.index + m[0].length;
  }
  out.push(text.slice(last));
  return out;
}

export const name = (p) => (p.display_name && p.display_name.trim()) || p.generated_name;
export const firstName = (p) => name(p).split(" ")[0];

// ---- toasts and dialogs -------------------------------------------------------------------------
export function toast(message, ms = 3200) {
  const box = document.getElementById("toasts");
  const t = h("div", { class: "toast", role: "status" }, message);
  box.append(t);
  setTimeout(() => t.classList.add("out"), ms);
  setTimeout(() => t.remove(), ms + 300);
}
/** Runs `fn`; shows any error as a toast instead of throwing. */
export async function attempt(fn) {
  try { return await fn(); } catch (e) { toast(String(e)); return undefined; }
}

/** Shows content in a centred dialog. Returns `close()`. */
export function modal(content, { wide = false, onClose } = {}) {
  const host = document.getElementById("modal");
  const back = h("div", { class: "scrim", on: { mousedown: (e) => e.target === back && dismiss() } });
  const card = h("div", { class: "dialog" + (wide ? " wide" : ""), role: "dialog" }, content);
  back.append(card);
  host.append(back);
  const key = (e) => e.key === "Escape" && dismiss();
  document.addEventListener("keydown", key);
  /** Closes the dialog (used by its own buttons, which report their own answer). */
  function close() {
    document.removeEventListener("keydown", key);
    back.remove();
  }
  /** The person closed it without choosing: Escape, or a click outside. Only this calls `onClose`.
   *  (If the buttons' `close()` also called it, "no" would be reported before their real answer.) */
  function dismiss() {
    if (!back.isConnected) return;
    close();
    onClose?.();
  }
  return close;
}
export function confirmDialog(title, body, action, danger = false) {
  return new Promise((resolve) => {
    const close = modal(
      h("div", { class: "pad" },
        h("h2", {}, title),
        h("p", { class: "muted" }, body),
        h("div", { class: "row end gap" },
          h("button", { class: "btn", on: { click: () => (close(), resolve(false)) } }, "Cancel"),
          h("button", { class: "btn " + (danger ? "danger" : "primary"), on: { click: () => (close(), resolve(true)) } }, action),
        )),
      { onClose: () => resolve(false) },
    );
  });
}

export function emptyState(title, body) {
  return h("div", { class: "empty" }, h("h3", {}, title), body && h("p", { class: "muted" }, body));
}
export const spinner = () => h("div", { class: "spinner", "aria-label": "Loading" });

// ---- images from the computer -----------------------------------------------------------------------------
const loadImage = (file) => new Promise((res, rej) => {
  const url = URL.createObjectURL(file);
  const img = new Image();
  img.onload = () => { URL.revokeObjectURL(url); res(img); };
  img.onerror = () => { URL.revokeObjectURL(url); rej("That file isn't an image Hop can read."); };
  img.src = url;
});
const blobOf = (canvas, q) => new Promise((r) => canvas.toBlob(r, "image/webp", q));
const b64 = async (blob) => {
  const buf = new Uint8Array(await blob.arrayBuffer());
  let s = "";
  for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return btoa(s);
};
function draw(img, w, h2, crop) {
  const c = document.createElement("canvas");
  c.width = w; c.height = h2;
  const g = c.getContext("2d");
  g.imageSmoothingQuality = "high";
  if (crop) {
    const side = Math.min(img.width, img.height);
    g.drawImage(img, (img.width - side) / 2, (img.height - side) / 2, side, side, 0, 0, w, h2);
  } else g.drawImage(img, 0, 0, w, h2);
  return c;
}
/** Shrinks until it is at most `max` bytes by lowering quality, then by size. */
async function squeeze(img, long, max, crop = false) {
  let scale = Math.min(1, long / Math.max(img.width, img.height));
  for (let attempt = 0; attempt < 6; attempt++) {
    const w = crop ? Math.round(long * scale) : Math.max(1, Math.round(img.width * scale));
    const hh = crop ? w : Math.max(1, Math.round(img.height * scale));
    for (const q of [0.82, 0.7, 0.55, 0.4, 0.28]) {
      const blob = await blobOf(draw(img, w, hh, crop), q);
      if (blob && blob.size <= max) return { blob, w, h: hh };
    }
    scale *= 0.8;
  }
  throw "That image is too detailed to shrink small enough.";
}
/** A file as what `post_with_images` wants: the picture (≤ 200 KB) and a tiny blurred preview. */
export async function prepareImage(file) {
  const img = await loadImage(file);
  const full = await squeeze(img, 1280, 200 * 1024);
  const small = await squeeze(img, 32, 1200);
  return { data: await b64(full.blob), preview: await b64(small.blob), width: full.w, height: full.h, mime: "image/webp", url: URL.createObjectURL(full.blob) };
}
/** A square profile photo of at most 4 KB. */
export async function prepareAvatar(file) {
  const img = await loadImage(file);
  const r = await squeeze(img, 96, 4096, true);
  return await b64(r.blob);
}
