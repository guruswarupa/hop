// Posts and everything around them: the post card, composer, home, thread, profile, search, people lists.
import { hop, h, clear, icon, ago, name, firstName, richText, toast, attempt, modal, confirmDialog, emptyState, spinner, onEvent, prepareImage, debounce, paint } from "./core.js";
import { avatar } from "./avatar.js";
import { S, enc } from "./state.js";

const MAX_CHARS = 500;
const count = (t) => [...t.trim()].length;
const mentionGo = (m) => S.go("/search/" + enc(m));

// ---- images in posts ---------------------------------------------------------------------------
const waiting = new Map(); // hash -> [img elements waiting for the full picture]
onEvent((e) => {
  const hash = e.ImageReady?.hash;
  if (hash && waiting.has(hash)) { waiting.get(hash).forEach((fn) => fn()); waiting.delete(hash); }
});

function imageEl(im) {
  const img = h("img", { alt: "", draggable: "false" });
  const cell = h("div", { class: "im" }, img);
  const show = async () => {
    const url = await hop("image", { hash: im.hash }).catch(() => null);
    if (url) { img.src = url; img.classList.remove("blur"); cell.querySelector("button")?.remove(); return true; }
    return false;
  };
  img.src = "data:image/webp;base64," + im.preview;
  img.classList.add("blur");
  show().then((ok) => {
    if (ok) return;
    const btn = h("button", { on: { click: async (e) => {
      e.stopPropagation();
      btn.textContent = "Loading…";
      await attempt(() => hop("fetch_image", { hash: im.hash }));
      (waiting.get(im.hash) || waiting.set(im.hash, []).get(im.hash)).push(show);
    } } }, "Load image");
    cell.append(btn);
  });
  return cell;
}

// ---- a post -----------------------------------------------------------------------------------------
export function quoteEl(q) {
  return h("div", { class: "quote", on: { click: (e) => { e.stopPropagation(); S.go("/thread/" + enc(q.id)); } } },
    h("div", { class: "who" }, avatar(q.author, 22), name(q.author), h("span", { class: "muted", style: { fontWeight: 400 } }, "@" + q.author.handle)),
    q.text == null ? h("div", { class: "muted" }, "This post was deleted.") : h("div", { class: "text" }, richText(q.text, mentionGo)));
}

export function postEl(p, { large = false, onDeleted } = {}) {
  const me = S.me;
  const liked = h("button", { class: "act" + (p.liked_by_me ? " liked" : ""), title: "Like" });
  const reposted = h("button", { class: "act" + (p.reposted_by_me ? " reposted" : ""), title: "Repost" });
  const draw = () => {
    liked.className = "act" + (p.liked_by_me ? " liked" : "");
    reposted.className = "act" + (p.reposted_by_me ? " reposted" : "");
    clear(liked).append(icon(p.liked_by_me ? "HeartFilled" : "Heart", 19), p.like_count || "");
    clear(reposted).append(icon("Repost", 19), p.repost_count || "");
  };
  draw();
  liked.onclick = async (e) => {
    e.stopPropagation();
    const now = !p.liked_by_me;
    p.liked_by_me = now; p.like_count += now ? 1 : -1; draw();
    try { await hop(now ? "like" : "unlike", { id: p.id }); }
    catch (err) { p.liked_by_me = !now; p.like_count += now ? -1 : 1; draw(); toast(String(err)); }
  };
  reposted.onclick = async (e) => {
    e.stopPropagation();
    if (p.reposted_by_me) return toast("You've already reposted this.");
    p.reposted_by_me = true; p.repost_count += 1; draw();
    try { await hop("repost", { id: p.id }); toast("Reposted"); }
    catch (err) { p.reposted_by_me = false; p.repost_count -= 1; draw(); toast(String(err)); }
  };
  const reply = h("button", { class: "act", title: "Reply", on: { click: (e) => { e.stopPropagation(); S.openCompose({ reply_to: p }); } } }, icon("Reply", 19), p.reply_count || "");
  const quote = h("button", { class: "act", title: "Quote", on: { click: (e) => { e.stopPropagation(); S.openCompose({ quote: p }); } } }, icon("Quote", 19));
  const del = p.author.is_me && p.text != null
    ? h("button", { class: "act", title: "Delete", on: { click: async (e) => {
        e.stopPropagation();
        if (await confirmDialog("Delete this post?", "It disappears from your followers' phones too, where they get the update.", "Delete", true)) {
          await attempt(async () => { await hop("delete_post", { id: p.id }); onDeleted?.(p); toast("Deleted"); });
        }
      } } }, icon("Trash", 19))
    : null;

  const body = h("div", { class: "body" });
  if (p.reposted_by) body.append(h("div", { class: "context" }, icon("Repost", 15), (p.reposted_by.is_me ? "You" : firstName(p.reposted_by)) + " reposted"));
  if (p.reply_to_handle && !large) body.append(h("div", { class: "context" }, icon("Reply", 15), "Replying to @" + p.reply_to_handle));
  body.append(h("div", { class: "meta" },
    h("a", { class: "name", href: "#", on: { click: (e) => { e.preventDefault(); e.stopPropagation(); S.go("/profile/" + enc(p.author.feed)); } } }, name(p.author)),
    h("span", { class: "handle" }, "@" + p.author.handle),
    h("span", { class: "time" }, "· " + ago(p.ts))));
  body.append(p.text == null ? h("div", { class: "deleted" }, "This post was deleted by its author.") : h("div", { class: "text" }, richText(p.text, mentionGo)));
  if (p.images?.length) body.append(h("div", { class: "images n" + Math.min(p.images.length, 4) }, p.images.map(imageEl)));
  if (p.quote) body.append(quoteEl(p.quote));
  body.append(h("div", { class: "actions" }, reply, reposted, liked, quote, del));

  return h("article", { class: "post" + (large ? " large" : ""), tabindex: "0", on: { click: () => S.go("/thread/" + enc(p.id)) } },
    h("a", { href: "#", on: { click: (e) => { e.preventDefault(); e.stopPropagation(); S.go("/profile/" + enc(p.author.feed)); } } }, avatar(p.author, large ? 52 : 44)),
    body);
}

// ---- who can be @-tagged (the same people the phone offers) ---------------------------------------------
let peopleCache = { at: 0, list: [] };
async function people() {
  if (Date.now() - peopleCache.at < 60_000) return peopleCache.list;
  const [a, b] = await Promise.all([hop("following", { feed: S.me.feed }), hop("followers", { feed: S.me.feed })]).catch(() => [[], []]);
  const seen = new Set();
  peopleCache = { at: Date.now(), list: [...a, ...b].filter((p) => !p.is_me && !p.blocked && !seen.has(p.feed) && seen.add(p.feed)) };
  return peopleCache.list;
}
function rank(list, q, first) {
  q = q.toLowerCase();
  const names = (p) => [p.handle, name(p), p.generated_name].map((s) => s.toLowerCase());
  return list
    .map((p) => {
      const n = names(p);
      const score = !q ? 2 : n.some((s) => s.startsWith(q) || s.split(" ").some((w) => w.startsWith(q))) ? 2 : n.some((s) => s.includes(q)) ? 1 : 0;
      return { p, score };
    })
    .filter((x) => x.score > 0)
    .sort((a, b) => (b.p.feed === first) - (a.p.feed === first) || b.score - a.score || b.p.i_follow - a.p.i_follow || name(a.p).localeCompare(name(b.p)))
    .slice(0, 5).map((x) => x.p);
}

/** Shows @-suggestions under a textarea. Returns nothing; wires itself to the field. */
export function mentionPicker(ta, host, firstFeed) {
  let box = null, items = [], sel = 0, token = null;
  const close = () => { box?.remove(); box = null; token = null; };
  const pick = (p) => {
    const v = ta.value, end = ta.selectionStart;
    const text = v.slice(0, token.start) + "@" + p.handle + " " + v.slice(end);
    const at = token.start + p.handle.length + 2;
    ta.value = text; ta.setSelectionRange(at, at); close();
    ta.dispatchEvent(new Event("input"));
    ta.focus();
  };
  const paint = () => {
    box?.remove();
    box = h("div", { class: "mention-list", style: { left: "56px", top: "100%" } },
      items.map((p, i) => h("div", { class: "opt" + (i === sel ? " sel" : ""), on: { mousedown: (e) => { e.preventDefault(); pick(p); } } },
        avatar(p, 28), h("span", { style: { fontWeight: 600 } }, name(p)), h("span", { class: "muted" }, "@" + p.handle))));
    host.append(box);
  };
  ta.addEventListener("input", async () => {
    const before = ta.value.slice(0, ta.selectionStart);
    const m = /(^|\s)@([A-Za-z0-9_.]*)$/.exec(before);
    if (!m) return close();
    token = { start: before.length - m[2].length - 1, q: m[2] };
    items = rank(await people(), token.q, firstFeed);
    sel = 0;
    items.length ? paint() : close();
  });
  ta.addEventListener("keydown", (e) => {
    if (!box) return;
    if (e.key === "ArrowDown") { sel = (sel + 1) % items.length; paint(); e.preventDefault(); }
    else if (e.key === "ArrowUp") { sel = (sel - 1 + items.length) % items.length; paint(); e.preventDefault(); }
    else if (e.key === "Enter" || e.key === "Tab") { pick(items[sel]); e.preventDefault(); e.stopPropagation(); }
    else if (e.key === "Escape") { close(); e.stopPropagation(); }
  });
  ta.addEventListener("blur", () => setTimeout(close, 120));
}

// ---- the composer ------------------------------------------------------------------------------------------
export function composerEl({ reply_to = null, quote = null, onPosted, placeholder, autofocus = false } = {}) {
  const ta = h("textarea", { rows: "2", placeholder: placeholder || (reply_to ? "Write your reply" : quote ? "Add your thoughts" : "What's on your mind?"), maxlength: "4000" });
  const attach = h("div", { class: "attach" });
  const files = [];
  const counter = h("span", { class: "muted small" });
  const send = h("button", { class: "btn primary small" }, reply_to ? "Reply" : "Post");
  const input = h("input", { type: "file", accept: "image/*", multiple: true, class: "hidden" });
  const photo = h("button", { class: "icon-btn", title: "Add images", on: { click: () => input.click() } }, icon("Photo", 22));
  const refresh = () => {
    const n = count(ta.value);
    counter.textContent = n > MAX_CHARS - 60 ? String(MAX_CHARS - n) : "";
    counter.style.color = n > MAX_CHARS ? "var(--danger)" : "";
    send.disabled = !(ta.value.trim() || files.length) || n > MAX_CHARS;
    photo.disabled = files.length >= 4;
  };
  const fit = () => { ta.style.height = "auto"; ta.style.height = Math.min(ta.scrollHeight, 320) + "px"; };
  ta.addEventListener("input", () => { refresh(); fit(); });
  input.onchange = async () => {
    for (const f of [...input.files].slice(0, 4 - files.length)) {
      try {
        const img = await prepareImage(f);
        files.push(img);
        const thumb = h("div", { class: "thumb" }, h("img", { src: img.url, alt: "" }),
          h("button", { title: "Remove", on: { click: () => { files.splice(files.indexOf(img), 1); thumb.remove(); refresh(); } } }, icon("Close", 13)));
        attach.append(thumb);
      } catch (e) { toast(String(e)); }
    }
    input.value = ""; refresh();
  };
  const post = async () => {
    if (send.disabled) return;
    send.disabled = true;
    const args = { text: ta.value.trim(), reply_to: reply_to?.id ?? null, quote: quote?.id ?? null };
    try {
      const p = files.length
        ? await hop("post_with_images", { ...args, images: files.map(({ data, preview, width, height, mime }) => ({ data, preview, width, height, mime })) })
        : await hop("post", args);
      ta.value = ""; files.length = 0; clear(attach); fit(); refresh();
      onPosted?.(p);
      if (reply_to) toast("Reply sent");
    } catch (e) { toast(String(e)); refresh(); }
  };
  send.onclick = post;
  ta.addEventListener("keydown", (e) => { if ((e.ctrlKey || e.metaKey) && e.key === "Enter") post(); });
  const host = h("div", { class: "grow", style: { position: "relative" } }, ta, attach,
    quote && h("div", { style: { marginTop: "6px" } }, quoteEl({ id: quote.id, author: quote.author, text: quote.text })),
    h("div", { class: "tools" }, photo, h("span", { class: "grow" }), counter, send), input);
  mentionPicker(ta, host, reply_to?.author.feed);
  refresh();
  if (autofocus) setTimeout(() => ta.focus(), 30);
  return h("div", { class: "composer" }, avatar(S.me, 44), host);
}

S.openCompose = ({ reply_to = null, quote = null } = {}) => {
  let close;
  const wrap = h("div", {},
    reply_to && h("div", { class: "pad", style: { paddingBottom: 0 } }, h("div", { class: "muted small" }, "Replying to @" + reply_to.author.handle),
      h("div", { class: "text", style: { margin: "6px 0", maxHeight: "90px", overflow: "hidden", whiteSpace: "pre-wrap" } }, reply_to.text || "")),
    composerEl({ reply_to, quote, autofocus: true, onPosted: () => { close(); S.refreshFeed?.(); } }));
  close = modal(wrap, { wide: true });
};

// ---- lists -------------------------------------------------------------------------------------------------
export function pageHead(title, ...extra) {
  return h("div", { class: "page-head" }, h("h1", {}, title), h("span", { class: "grow" }), ...extra);
}
export function backHead(title, ...extra) {
  return h("div", { class: "page-head" }, h("button", { class: "icon-btn", title: "Back", on: { click: () => history.back() } }, icon("Back", 22)), h("h1", {}, title), h("span", { class: "grow" }), ...extra);
}

const pageSig = (items) => items.map((p) => [p.id, p.like_count, p.repost_count, p.reply_count, p.liked_by_me, p.reposted_by_me, p.text == null].join(":")).join("|");

/**
 * A paged list of posts. `load(beforeTs)` returns one page. `box.refresh(apply)` quietly re-reads the
 * first page and, if it differs from what is shown, swaps it in (or only reports the difference when
 * `apply` is false). Nothing is redrawn when nothing changed.
 */
function postList(load, empty) {
  const box = h("div", {});
  let oldest = null;
  const more = h("div", { class: "pad", style: { textAlign: "center" } }, h("button", { class: "btn small", on: { click: () => page() } }, "Load more"));
  async function page() {
    more.remove();
    const wait = spinner(); box.append(wait);
    try {
      const items = await load(oldest);
      wait.remove();
      if (oldest == null) box._sig = pageSig(items);
      items.forEach((p) => box.append(postEl(p, { onDeleted: () => {} })));
      if (items.length) oldest = Math.min(...items.map((p) => p.sort_ts));
      if (!oldest && !items.length) box.append(emptyState(empty[0], empty[1]));
      if (items.length >= 20) box.append(more);
    } catch (e) { wait.remove(); box.append(emptyState("Couldn't load", String(e))); }
  }
  box.refresh = async (apply = true) => {
    const items = await load(null).catch(() => null);
    if (!items) return false;
    const sig = pageSig(items);
    if (sig === box._sig) return false;
    if (apply) {
      paint(box, sig, () => [
        ...items.map((p) => postEl(p, { onDeleted: () => {} })),
        !items.length && emptyState(empty[0], empty[1]),
        items.length >= 20 && more,
      ]);
      oldest = items.length ? Math.min(...items.map((p) => p.sort_ts)) : null;
    }
    return true;
  };
  page();
  return box;
}

// ---- home ----------------------------------------------------------------------------------------------------
export function home(root) {
  let tab = sessionStorage.getItem("hometab") || "home";
  const feed = h("div", {});
  const pill = h("div", { class: "new-pill hidden" }, h("button", { class: "btn primary small", on: { click: () => { root.scrollTo({ top: 0 }); S.refreshFeed(); } } }, "New posts"));
  const tabs = h("div", { class: "tabs" });
  const drawTabs = () => clear(tabs).append(...[["home", "Following"], ["network", "Network"]].map(([k, label]) =>
    h("button", { class: tab === k ? "on" : "", on: { click: () => { tab = k; sessionStorage.setItem("hometab", k); drawTabs(); S.refreshFeed(); } } }, label)));
  drawTabs();
  S.refreshFeed = () => {
    pill.classList.add("hidden");
    clear(feed).append(postList((before) => hop(tab === "home" ? "home_timeline" : "network_timeline", { limit: 30, before_ts: before }),
      tab === "home" ? ["Nothing here yet", "Follow people, or share an invite from the Invite page, and their posts will hop your way."] : ["Nothing from friends of friends yet", "Posts from people two hops away show up here."]));
  };
  root.append(pageHead("Home"), tabs, composerEl({ onPosted: () => S.refreshFeed() }), pill, feed);
  S.refreshFeed();
  const onNew = debounce(async () => {
    const list = feed.firstChild;
    if (!list?.refresh) return;
    // At the top, new posts slide in; further down, a pill offers them, and only if there are any.
    if (root.scrollTop < 40) await list.refresh(true);
    else if (await list.refresh(false)) pill.classList.remove("hidden");
  }, 800);
  return onEvent((e) => { if (e === "TimelineChanged") onNew(); });
}

// ---- a thread -----------------------------------------------------------------------------------------------------
export function thread(root, id) {
  // The reply box is made once and stays put, so reloads never wipe what is being typed.
  const above = h("div", {}, spinner());
  const composerHost = h("div", {});
  const below = h("div", {});
  root.append(backHead("Post"), above, composerHost, below);
  const load = async () => {
    try {
      const t = await hop("thread", { id });
      paint(above, pageSig([...t.ancestors, t.post]), () => [...t.ancestors.map((a) => postEl(a)), postEl(t.post, { large: true, onDeleted: () => history.back() })]);
      if (!composerHost.firstChild) composerHost.append(composerEl({ reply_to: t.post, placeholder: "Write your reply", onPosted: load }));
      paint(below, pageSig(t.replies), () => (t.replies.length ? t.replies.map((r) => postEl(r)) : [emptyState("No replies yet", null)]));
    } catch (e) {
      if (!above._sig) paint(above, "err", () => [emptyState("Couldn't open this post", String(e))]);
    }
  };
  load();
  const again = debounce(load, 500);
  return onEvent((e) => { if (e === "TimelineChanged") again(); });
}

// ---- people -----------------------------------------------------------------------------------------------------------
export function personRow(p, { action = true } = {}) {
  const follow = !p.is_me && action ? followButton(p) : null;
  return h("div", { class: "person", on: { click: () => S.go("/profile/" + enc(p.feed)) } },
    avatar(p, 46),
    h("div", { class: "grow" }, h("div", { style: { fontWeight: 700 } }, name(p), p.follows_me && !p.is_me && h("span", { class: "pill", style: { marginLeft: "8px" } }, "Follows you")),
      h("div", { class: "muted small" }, "@" + p.handle), p.bio && h("div", { class: "bio" }, p.bio)),
    follow);
}

export function followButton(p, after) {
  const b = h("button", { class: "btn small" });
  const draw = () => { b.textContent = p.i_follow ? "Following" : "Follow"; b.className = "btn small" + (p.i_follow ? "" : " primary"); };
  draw();
  b.onclick = async (e) => {
    e.stopPropagation();
    const now = !p.i_follow;
    try { await hop(now ? "follow" : "unfollow", { feed: p.feed }); p.i_follow = now; p.followers_count += now ? 1 : -1; draw(); after?.(); if (now) toast("Following " + firstName(p) + ". Their posts start hopping your way."); }
    catch (err) { toast(String(err)); }
  };
  return b;
}

export function profile(root, feed) {
  const head = h("div", {}, spinner());
  let tab = "posts";
  const tabs = h("div", { class: "tabs" });
  const list = h("div", {});
  root.append(backHead("Profile"), head, tabs, list);
  let p;
  const drawTabs = () => clear(tabs).append(...[["posts", "Posts"], ["replies", "Replies"], ["likes", "Likes"]].map(([k, label]) =>
    h("button", { class: tab === k ? "on" : "", on: { click: () => { tab = k; drawTabs(); drawList(); } } }, label)));
  const drawList = () => clear(list).append(postList((before) => hop({ posts: "posts_by", replies: "replies_by", likes: "likes_by" }[tab], { feed, limit: 30, before_ts: before }),
    [tab === "posts" ? "No posts yet" : tab === "replies" ? "No replies yet" : "No likes yet", null]));
  const draw = () => {
    const actions = h("div", { class: "row gap", style: { flexWrap: "wrap", marginTop: "12px" } });
    if (p.is_me) actions.append(h("button", { class: "btn small", on: { click: () => S.go("/settings") } }, "Edit profile"));
    else {
      actions.append(followButton(p, draw));
      if (p.hop != null && p.hop <= 2 && !p.blocked) {
        actions.append(h("button", { class: "btn small", on: { click: () => S.go("/messages/dm/" + enc(feed)) } }, icon("Messages", 16), "Message"));
        actions.append(h("button", { class: "btn small", on: { click: () => S.startCall(p) } }, icon("Phone", 16), "Call"));
      }
      actions.append(h("button", { class: "btn small", on: { click: async () => {
        if (p.blocked) { await attempt(() => hop("unblock", { feed })); p.blocked = false; draw(); return; }
        if (await confirmDialog("Block " + firstName(p) + "?", "You won't see their posts, and they can't message or call you.", "Block", true)) { await attempt(() => hop("block", { feed })); p.blocked = true; draw(); }
      } } }, icon("Block", 16), p.blocked ? "Unblock" : "Block"));
    }
    paint(head, JSON.stringify(p), () => h("div", { class: "profile-head" },
      h("div", { class: "top" }, avatar(p, 84), h("div", { class: "grow" },
        h("h2", {}, name(p)), h("div", { class: "muted" }, "@" + p.handle),
        h("div", { class: "row gap", style: { marginTop: "6px" } }, p.follows_me && !p.is_me && h("span", { class: "pill" }, "Follows you"), p.hop != null && !p.is_me && h("span", { class: "pill" }, p.hop === 1 ? "You follow" : p.hop === 2 ? "Friend of a friend" : ""), p.blocked && h("span", { class: "pill" }, "Blocked")))),
      p.bio && h("p", { class: "bio" }, p.bio),
      h("div", { class: "counts" },
        h("a", { on: { click: () => S.go(`/follows/${enc(feed)}/following`) } }, h("b", {}, p.following_count), " ", h("span", { class: "muted" }, "Following")),
        h("a", { on: { click: () => S.go(`/follows/${enc(feed)}/followers`) } }, h("b", {}, p.followers_count), " ", h("span", { class: "muted" }, "Followers")),
        h("span", {}, h("b", {}, p.posts_count), " ", h("span", { class: "muted" }, "Posts"))),
      actions));
  };
  hop("profile", { feed }).then((x) => { p = x; draw(); drawTabs(); drawList(); }).catch((e) => clear(head).append(emptyState("Couldn't open this profile", String(e))));
  const again = debounce(() => hop("profile", { feed }).then((x) => { p = x; draw(); }).catch(() => {}), 500);
  return onEvent((e) => { if (e.ProfilesChanged?.feeds.includes(feed)) again(); });
}

export function follows(root, feed, kind) {
  const box = h("div", {}, spinner());
  root.append(backHead(kind === "followers" ? "Followers" : "Following"), box);
  hop(kind, { feed }).then((list) => {
    clear(box);
    if (!list.length) box.append(emptyState(kind === "followers" ? "No followers yet" : "Not following anyone yet", null));
    list.forEach((p) => box.append(personRow(p)));
  }).catch((e) => clear(box).append(emptyState("Couldn't load", String(e))));
}

// ---- search and discovery ---------------------------------------------------------------------------------------------------
export function search(root, q = "") {
  const input = h("input", { type: "search", placeholder: "Search people and posts", value: q, "aria-label": "Search" });
  const results = h("div", {});
  const run = async () => {
    const query = input.value.trim();
    clear(results);
    if (!query) {
      results.append(h("div", { class: "section" }, "People you might know"));
      try { const s = await hop("suggestions", { limit: 12 }); s.forEach((p) => results.append(personRow(p))); if (!s.length) results.append(emptyState("No suggestions yet", "Suggestions are friends of friends. They appear once the people you follow have followers of their own.")); }
      catch (e) { results.append(emptyState("Couldn't load", String(e))); }
      return;
    }
    results.append(spinner());
    try {
      const r = await hop("search", { query });
      clear(results);
      if (r.people.length) { results.append(h("div", { class: "section" }, "People")); r.people.forEach((p) => results.append(personRow(p))); }
      if (r.posts.length) { results.append(h("div", { class: "section" }, "Posts")); r.posts.forEach((p) => results.append(postEl(p))); }
      if (!r.people.length && !r.posts.length) results.append(emptyState("Nothing found", "Hop searches the people and posts on this phone: you, who you follow and who they follow."));
    } catch (e) { clear(results).append(emptyState("Search failed", String(e))); }
  };
  let t;
  input.addEventListener("input", () => { clearTimeout(t); t = setTimeout(run, 250); });
  root.append(h("div", { class: "page-head" }, input), results);
  run();
  if (!q) setTimeout(() => input.focus(), 30);
}
