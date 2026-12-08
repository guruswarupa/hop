// Notifications, messages (people and groups), invites and settings.
import { hop, invoke, h, clear, icon, ago, clock, name, firstName, toast, attempt, modal, confirmDialog, emptyState, spinner, onEvent, prepareAvatar, debounce, paint } from "./core.js";
import { avatar } from "./avatar.js";
import { S, enc } from "./state.js";
import { pageHead } from "./feed.js";

// ---- notifications ----------------------------------------------------------------------------------------
const VERB = {
  Like: "liked your post",
  Repost: "reposted your post",
  Reply: "replied to you",
  Mention: "mentioned you",
  Follow: "followed you",
  Quote: "quoted your post",
  InviteAccepted: "accepted your invite",
  GroupMessage: "added you to a group",
};
const KIND_ICON = { Like: "HeartFilled", Repost: "Repost", Reply: "Reply", Mention: "At", Follow: "PersonAdd", Quote: "Quote", InviteAccepted: "PersonAdd", GroupMessage: "People" };

export function notifications(root) {
  let tab = "all";
  const tabs = h("div", { class: "tabs" });
  const list = h("div", {});
  const drawTabs = () =>
    clear(tabs).append(...[["all", "All"], ["mentions", "Mentions"]].map(([k, label]) =>
      h("button", { class: tab === k ? "on" : "", on: { click: () => { tab = k; drawTabs(); load(); } } }, label)));
  let quietUntil = 0; // marking as read raises an event of its own: don't reload on that
  async function load(first = true) {
    if (first) clear(list).append(spinner());
    try {
      let items = await hop("notifications", { limit: 80 });
      if (tab === "mentions") items = items.filter((g) => ["Mention", "Reply", "Quote"].includes(g.kind));
      const sig = tab + JSON.stringify(items.map((g) => [g.id, g.read, g.actor_count, g.ts]));
      const rows = [];
      if (!items.length) {
        rows.push(tab === "mentions"
          ? emptyState("No mentions yet", "Replies, mentions and quotes of your posts gather here.")
          : emptyState("Nothing yet", "Likes, replies and new followers will show up here."));
      }
      items.forEach((g) => {
        const who = g.actors.map(firstName);
        const text = g.actor_count > 1
          ? `${who[0]} and ${g.actor_count - 1} other${g.actor_count > 2 ? "s" : ""} ${VERB[g.kind]}`
          : `${who[0]} ${VERB[g.kind]}`;
        rows.push(
          h("div", {
            class: "notif" + (g.read ? "" : " unread"),
            on: {
              click: () => {
                if (g.post && g.kind !== "Follow") S.go("/thread/" + enc(g.post.id));
                else if (g.kind === "GroupMessage") S.go("/messages");
                else S.go("/profile/" + enc(g.actors[0].feed));
              },
            },
          },
            h("div", { class: "kind k-" + g.kind }, icon(KIND_ICON[g.kind] || "Bell", 22)),
            h("div", { class: "grow" },
              h("div", { class: "faces" }, g.actors.slice(0, 5).map((a) => avatar(a, 32))),
              h("div", {}, h("b", {}, text)),
              g.post?.text && h("div", { class: "muted", style: { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" } }, g.post.text)),
            h("span", { class: "muted small" }, ago(g.ts))),
        );
      });
      paint(list, sig, () => rows);
      if (items.some((g) => !g.read)) {
        quietUntil = Date.now() + 2500;
        hop("mark_notifications_read").then(() => { S.badges.notifications = 0; S.refreshNav(); }).catch(() => {});
      }
    } catch (e) {
      if (first) clear(list).append(emptyState("Couldn't load", String(e)));
    }
  }
  root.append(pageHead("Notifications"), tabs, list);
  drawTabs();
  load();
  const again = debounce(() => load(false), 600);
  return onEvent((e) => { if (e === "NotificationsChanged" && Date.now() > quietUntil) again(); });
}

// ---- choosing people --------------------------------------------------------------------------------------------
async function pickPeople({ title, multi = false, exclude = [], action = "Done" }) {
  const [a, b] = await Promise.all([
    hop("following", { feed: S.me.feed }).catch(() => []),
    hop("followers", { feed: S.me.feed }).catch(() => []),
  ]);
  const seen = new Set(exclude);
  const people = [...a, ...b].filter((p) => !p.is_me && !p.blocked && !seen.has(p.feed) && seen.add(p.feed));
  return new Promise((resolve) => {
    const chosen = new Set();
    const rows = h("div", { style: { maxHeight: "340px", overflow: "auto", margin: "8px -20px" } });
    const done = h("button", {
      class: "btn primary",
      disabled: true,
      on: { click: () => { close(); resolve([...chosen].map((f) => people.find((p) => p.feed === f))); } },
    }, action);
    const draw = () => {
      clear(rows);
      if (!people.length) rows.append(emptyState("Nobody to pick yet", "Follow some people first."));
      people.forEach((p) => {
        const on = chosen.has(p.feed);
        rows.append(
          h("div", {
            class: "person",
            style: { background: on ? "var(--accent-soft)" : "" },
            on: {
              click: () => {
                if (!multi) { close(); return resolve([p]); }
                on ? chosen.delete(p.feed) : chosen.add(p.feed);
                done.disabled = !chosen.size;
                draw();
              },
            },
          },
            avatar(p, 40),
            h("div", { class: "grow" }, h("b", {}, name(p)), h("div", { class: "muted small" }, "@" + p.handle)),
            on && icon("Check", 20)),
        );
      });
    };
    draw();
    const close = modal(
      h("div", { class: "pad" },
        h("h2", {}, title),
        rows,
        h("div", { class: "row end gap" }, h("button", { class: "btn", on: { click: () => { close(); resolve([]); } } }, "Cancel"), multi && done)),
      { onClose: () => resolve([]) },
    );
  });
}

// ---- messages ------------------------------------------------------------------------------------------------------
function groupFace(size) {
  return h("span", { class: "avatar group-face", style: { width: size + "px", height: size + "px" } }, icon("People", Math.round(size * 0.5)));
}

export function messages(root, kind, id) {
  let tab = kind === "group" ? "groups" : "chats";
  let convos = [];
  let groups = [];
  const listBox = h("div", { class: "list" });
  const pane = h("div", { class: "pane" });
  root.append(h("div", { class: "split" }, listBox, pane));
  let stopChat = () => {};

  const row = (face, title, when, last, unread, on, go) =>
    h("div", { class: "convo" + (on ? " on" : ""), on: { click: go } },
      face,
      h("div", { class: "grow" },
        h("div", { class: "row" }, h("b", { class: "grow", style: { overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" } }, title), when && h("span", { class: "muted small" }, ago(when))),
        h("div", { class: "last" }, last)),
      unread > 0 && h("span", { class: "badge" }, unread));

  const drawList = () => {
    const sig = [tab, kind, id, JSON.stringify(convos.map((c) => [c.peer.feed, c.last_text, c.last_ts, c.unread])), JSON.stringify(groups.map((g) => [g.id, g.name, g.last_text, g.last_ts, g.unread]))].join("|");
    paint(listBox, sig, buildList);
  };
  const buildList = () => {
    const out = [];
    const tabs = h("div", { class: "tabs" }, ["chats", "groups"].map((k) =>
      h("button", { class: tab === k ? "on" : "", on: { click: () => { tab = k; drawList(); } } }, k === "chats" ? "Chats" : "Groups")));
    const newBtn = h("button", { class: "icon-btn", title: tab === "chats" ? "New message" : "New group", on: { click: tab === "chats" ? newChat : newGroup } }, icon("Plus", 20));
    out.push(h("div", { class: "page-head" }, h("h1", {}, "Messages"), h("span", { class: "grow" }), newBtn), tabs);
    if (tab === "chats") {
      if (!convos.length) out.push(emptyState("No messages yet", "Start one with the + button, or from someone's profile."));
      convos.forEach((c) => out.push(row(avatar(c.peer, 46), name(c.peer), c.last_ts, c.last_text, c.unread, kind === "dm" && id === c.peer.feed, () => S.go("/messages/dm/" + enc(c.peer.feed)))));
    } else {
      if (!groups.length) out.push(emptyState("No groups yet", "Make one with the + button."));
      groups.forEach((g) => out.push(row(groupFace(46), g.name, g.last_ts, g.last_text || g.members.map(firstName).join(", "), g.unread, kind === "group" && id === g.id, () => S.go("/messages/group/" + enc(g.id)))));
    }
    return out;
  };
  const reloadNow = async () => {
    const [c, g] = await Promise.all([hop("conversations").catch(() => null), hop("groups").catch(() => null)]);
    if (c) convos = c;
    if (g) groups = g;
    S.badges.messages = convos.reduce((n, x) => n + x.unread, 0) + groups.reduce((n, x) => n + x.unread, 0);
    S.refreshNav();
    drawList();
  };
  // Many events in a row (a syncing account sends hundreds) become one quiet update.
  const reload = debounce(reloadNow, 350);
  async function newChat() {
    const [p] = await pickPeople({ title: "New message" });
    if (p) S.go("/messages/dm/" + enc(p.feed));
  }
  async function newGroup() {
    const members = await pickPeople({ title: "Choose people for the group", multi: true, action: "Next" });
    if (!members.length) return;
    const input = h("input", { type: "text", placeholder: "Group name", maxlength: "40" });
    const close = modal(
      h("div", { class: "pad" },
        h("h2", {}, "Name the group"),
        input,
        h("div", { class: "row end gap", style: { marginTop: "16px" } },
          h("button", { class: "btn", on: { click: () => close() } }, "Cancel"),
          h("button", {
            class: "btn primary",
            on: {
              click: async () => {
                const g = await attempt(() => hop("create_group", { name: input.value.trim(), members: members.map((m) => m.feed) }));
                if (g) { close(); tab = "groups"; await reload(); S.go("/messages/group/" + enc(g.id)); }
              },
            },
          }, "Create"))),
    );
    setTimeout(() => input.focus(), 30);
  }

  reloadNow();
  if (kind === "dm") stopChat = dmChat(pane, id, reload);
  else if (kind === "group") stopChat = groupChat(pane, id, reload);
  else pane.append(emptyState("Pick a conversation", "Messages between phones are sealed end to end; phones in between carry them but can't read them."));
  const stop = onEvent((e) => { if (e.MessagesChanged || e.GroupsChanged) reload(); });
  return () => { stop(); stopChat(); };
}

function sendBar(onSend, placeholder = "Message") {
  const ta = h("textarea", { rows: "1", placeholder });
  const btn = h("button", { class: "icon-btn", title: "Send (Enter)", style: { background: "var(--accent)", color: "var(--on-accent)" } }, icon("Send", 20));
  const fit = () => { ta.style.height = "auto"; ta.style.height = Math.min(ta.scrollHeight, 140) + "px"; };
  const send = async () => {
    const text = ta.value.trim();
    if (!text) return;
    ta.value = "";
    fit();
    try { await onSend(text); } catch (e) { toast(String(e)); ta.value = text; fit(); }
  };
  btn.onclick = send;
  ta.addEventListener("input", fit);
  ta.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); send(); } });
  return { el: h("div", { class: "sendbar" }, ta, btn), focus: () => ta.focus(), ta };
}

function stamps(items, build) {
  const out = [];
  let last = 0;
  items.forEach((m) => {
    if (m.ts - last > 30 * 60_000) out.push(h("div", { class: "stamp" }, new Date(m.ts).toLocaleString(undefined, { weekday: "short", hour: "numeric", minute: "2-digit" })));
    last = m.ts;
    out.push(build(m));
  });
  return out;
}

/** Fills a chat only if its messages changed, and keeps the view where the reader left it. */
function paintChat(chat, state, sig, build, mineLast) {
  const near = chat.scrollHeight - chat.scrollTop - chat.clientHeight < 140;
  const changed = paint(chat, sig, build);
  if (changed && (!state.shown || near || mineLast)) chat.scrollTop = chat.scrollHeight;
  if (changed) state.shown = true;
  return changed;
}

function dmChat(pane, feed, reloadList) {
  const head = h("div", { class: "chat-head" }, spinner());
  const chat = h("div", { class: "chat" });
  const bar = sendBar((text) => hop("send_message", { to_feed: feed, text }).then(load));
  pane.append(head, chat, bar.el);
  let peer;
  const state = { shown: false };
  async function load() {
    const got = await hop("messages", { with_feed: feed, limit: 200 }).catch(() => null);
    if (!got) return;
    const msgs = got.sort((a, b) => a.ts - b.ts);
    const sig = (peer ? "p" : "n") + JSON.stringify(msgs.map((m) => [m.id, m.text, m.from_me]));
    const changed = paintChat(chat, state, sig, () => [
      !msgs.length && peer && emptyState("Say hello", "Only you and " + firstName(peer) + " can read this."),
      ...stamps(msgs, (m) => h("div", { class: "bubble" + (m.from_me ? " me" : ""), title: clock(m.ts) }, m.text)),
    ], msgs.at(-1)?.from_me);
    if (changed) reloadList();
  }
  hop("profile", { feed }).then((p) => {
    peer = p;
    clear(head).append(
      h("a", { href: "#", on: { click: (e) => { e.preventDefault(); S.go("/profile/" + enc(feed)); } } }, avatar(p, 40)),
      h("div", { class: "grow" }, h("b", {}, name(p)), h("div", { class: "muted small" }, "@" + p.handle)),
      p.hop != null && p.hop <= 2 && h("button", { class: "icon-btn", title: "Voice call", on: { click: () => S.startCall(p) } }, icon("Phone", 22)));
    if (!(p.hop != null && p.hop <= 2 && !p.blocked)) {
      bar.ta.disabled = true;
      bar.ta.placeholder = "Out of reach: messages go to people within two hops";
    }
    load();
    bar.focus();
  }).catch((e) => clear(head).append(h("span", {}, String(e))));
  const again = debounce(load, 300);
  return onEvent((e) => { if (e.MessagesChanged?.with_feed === feed) again(); });
}

function groupChat(pane, gid, reloadList) {
  const head = h("div", { class: "chat-head" }, spinner());
  const chat = h("div", { class: "chat" });
  const bar = sendBar((text) => hop("send_group_message", { group_id: gid, text }).then(load), "Message the group");
  pane.append(head, chat, bar.el);
  let group;
  const state = { shown: false };
  async function load() {
    const [got, groups] = await Promise.all([hop("group_messages", { group_id: gid, limit: 300 }).catch(() => null), hop("groups").catch(() => null)]);
    if (!got || !groups) return;
    group = groups.find((g) => g.id === gid) || group;
    if (!group) return;
    paint(head, JSON.stringify([group.name, group.i_am_member, group.members.map((m) => [m.feed, m.is_me, name(m)])]), () => [
      groupFace(40),
      h("div", { class: "grow", style: { cursor: "pointer" }, on: { click: info } },
        h("b", {}, group.name),
        h("div", { class: "muted small" }, group.members.map((m) => (m.is_me ? "You" : firstName(m))).join(", "))),
      h("button", { class: "icon-btn", title: "Group info", on: { click: info } }, icon("Info", 22)),
    ]);
    bar.ta.disabled = !group.i_am_member;
    if (!group.i_am_member) bar.ta.placeholder = "You left this group";
    const msgs = got.sort((a, b) => a.ts - b.ts);
    const sig = JSON.stringify(msgs.map((m) => [m.id, m.text, m.event]));
    const changed = paintChat(chat, state, sig, () => {
      let prev = null;
      return stamps(msgs, (m) => {
        if (m.event) { prev = null; return h("div", { class: "system" }, m.event); }
        const showName = !m.from_me && prev !== m.author.feed;
        prev = m.author.feed;
        const b = h("div", { class: "bubble" + (m.from_me ? " me" : ""), title: clock(m.ts) }, m.text);
        return showName ? h("div", { style: { display: "contents" } }, h("div", { class: "sender" }, name(m.author)), b) : b;
      });
    }, msgs.at(-1)?.from_me);
    if (changed) reloadList();
  }
  function info() {
    const isAdmin = group.admin === S.me.feed;
    const nameBox = h("input", { type: "text", value: group.name, maxlength: "40", disabled: !isAdmin });
    const members = h("div", { style: { margin: "8px -20px" } });
    const draw = () => {
      clear(members);
      group.members.forEach((m) =>
        members.append(
          h("div", { class: "person", on: { click: () => { close(); S.go("/profile/" + enc(m.feed)); } } },
            avatar(m, 38),
            h("div", { class: "grow" }, h("b", {}, m.is_me ? "You" : name(m)), h("div", { class: "muted small" }, m.feed === group.admin ? "Admin" : "@" + m.handle)),
            isAdmin && !m.is_me && h("button", {
              class: "btn small",
              on: {
                click: async (e) => {
                  e.stopPropagation();
                  if ((await attempt(() => hop("group_remove", { group_id: gid, members: [m.feed] }))) !== undefined) { await load(); draw(); }
                },
              },
            }, "Remove"))));
    };
    draw();
    const close = modal(
      h("div", { class: "pad" },
        h("h2", {}, "Group info"),
        h("label", { class: "field" }, "Name"),
        nameBox,
        h("div", { class: "section", style: { padding: "14px 0 0" } }, group.members.length + " people"),
        members,
        h("div", { class: "row gap", style: { flexWrap: "wrap" } },
          isAdmin && h("button", { class: "btn", on: { click: async () => { if ((await attempt(() => hop("group_rename", { group_id: gid, name: nameBox.value.trim() }))) !== undefined) { await load(); toast("Renamed"); } } } }, "Save name"),
          isAdmin && h("button", {
            class: "btn",
            on: {
              click: async () => {
                const picked = await pickPeople({ title: "Add people", multi: true, exclude: group.members.map((m) => m.feed), action: "Add" });
                if (picked.length && (await attempt(() => hop("group_add", { group_id: gid, members: picked.map((p) => p.feed) }))) !== undefined) { await load(); draw(); }
              },
            },
          }, "Add people"),
          group.i_am_member && h("button", {
            class: "btn danger",
            on: {
              click: async () => {
                if (await confirmDialog("Leave " + group.name + "?", "You'll stop receiving its messages.", "Leave", true)) {
                  await attempt(() => hop("leave_group", { group_id: gid }));
                  close();
                  S.go("/messages");
                }
              },
            },
          }, "Leave group"))),
    );
  }
  load();
  bar.focus();
  const again = debounce(load, 300);
  return onEvent((e) => { if (e.GroupsChanged?.group_id === gid) again(); });
}

// ---- invites -----------------------------------------------------------------------------------------------------------------
export function invite(root) {
  const mine = h("div", { class: "code" }, "Making your code…");
  const paste = h("textarea", { rows: "3", placeholder: "Paste a friend's invite code here" });
  root.append(
    pageHead("Invite"),
    h("div", { class: "card" },
      h("h3", {}, "Your invite code"),
      h("p", { class: "muted" }, "Send this to a friend who has Hop. When they accept it, you follow each other."),
      mine,
      h("div", { class: "row gap", style: { marginTop: "12px" } },
        h("button", { class: "btn primary", on: { click: () => navigator.clipboard.writeText(mine.textContent).then(() => toast("Copied")) } }, icon("Copy", 18), "Copy"))),
    h("div", { class: "card" },
      h("h3", {}, "Add a friend"),
      h("p", { class: "muted" }, "Got a code from someone? Paste it here."),
      paste,
      h("div", { class: "row end", style: { marginTop: "12px" } },
        h("button", {
          class: "btn primary",
          on: {
            click: async () => {
              const p = await attempt(() => hop("accept_invite", { code: paste.value.trim() }));
              if (p) { paste.value = ""; toast("You and " + firstName(p) + " now follow each other"); S.go("/profile/" + enc(p.feed)); }
            },
          },
        }, "Accept invite"))),
  );
  hop("create_invite").then((c) => { mine.textContent = c; }).catch((e) => { mine.textContent = String(e); });
}

// ---- settings -----------------------------------------------------------------------------------------------------------------

/** Settings, Pubs: the pubs in use (Default, Auto or Added by you), adding one by invite code, removing one. */
function pubsCard(pubs, auto) {
  const list = h("div", {});
  const input = h("input", { type: "text", placeholder: "Paste a pub's invite (hop1.…) or its node id (@…)" });
  const draw = (rows) => {
    clear(list);
    rows.forEach((p) =>
      list.append(
        h("div", { class: "kv" },
          h("span", {}, p.name || p.feed.slice(0, 14) + "…", h("span", { class: "pill", style: { marginLeft: "8px" } }, p.label)),
          h("span", { class: "row gap" },
            h("span", { class: "muted small" }, p.connected ? "Connected" : "Not connected"),
            h("button", { class: "btn small", on: { click: async () => { if ((await attempt(() => hop("remove_pub", { feed: p.feed }))) !== undefined) reload(); } } }, "Remove")))));
    if (!rows.length) list.append(h("p", { class: "muted small" }, "No pubs in use."));
  };
  const reload = () => hop("pubs_info").then(draw).catch(() => {});
  draw(pubs);
  return h("div", { class: "card" },
    h("h3", {}, "Pubs"),
    h("p", { class: "muted" }, "A pub is an always-on Hop peer anyone can run. It keeps posts moving while your friends' devices are off. Pubs see what your friends can see, nothing private."),
    list,
    h("div", { class: "row gap", style: { marginTop: "12px" } }, input,
      h("button", {
        class: "btn primary",
        on: {
          click: async () => {
            const r = await attempt(() => hop("add_pub", { text: input.value }));
            if (r) { input.value = ""; toast(r.message); setTimeout(reload, 1500); }
          },
        },
      }, "Add")),
    h("label", { class: "row gap", style: { marginTop: "12px", cursor: "pointer" } },
      h("input", { type: "checkbox", checked: auto, style: { width: "auto" }, on: { change: (e) => attempt(() => hop("set_auto_pubs", { on: e.target.checked })) } }),
      "Use community pubs automatically"));
}

/** Settings, Calls and sound: which devices Hop found, a test beep, and a microphone check. */
function soundCard() {
  const devs = h("div", {}, h("span", { class: "muted small" }, "Looking for your sound devices…"));
  const result = h("div", { class: "muted small", style: { marginTop: "8px", minHeight: "18px" } });
  const row = (label, d) => h("div", { class: "kv" }, h("span", { class: "muted" }, label), h("span", { style: { textAlign: "right" } }, !d ? "None found" : d.error ? d.name + " (" + d.error + ")" : d.name + " · " + d.rate + " Hz"));
  hop("audio_info").then((i) => clear(devs).append(row("Microphone", i.input), row("Speakers", i.output))).catch((e) => { devs.textContent = String(e); });
  const busy = (btn, text, fn) => async () => {
    btn.disabled = true;
    result.textContent = text;
    try { result.textContent = await fn(); } catch (e) { result.textContent = String(e); }
    btn.disabled = false;
  };
  const tone = h("button", { class: "btn small" }, "Play a test sound");
  const mic = h("button", { class: "btn small" }, "Test the microphone");
  tone.onclick = busy(tone, "Playing…", async () => { await hop("audio_test_tone"); return "Did you hear a beep? If not, check the speakers or headphones in Windows."; });
  mic.onclick = busy(mic, "Listening… say something", async () => {
    const level = await hop("audio_mic_level");
    const pct = Math.round(level * 100);
    return pct < 2 ? "Heard nothing. Check that the right microphone is selected in Windows, and that desktop apps may use it (Settings, Privacy, Microphone)." : pct < 8 ? "Heard you, but very quietly (" + pct + "%). Speak up or raise the microphone level in Windows." : "Heard you well (" + pct + "%).";
  });
  return h("div", { class: "card" },
    h("h3", {}, "Calls and sound"),
    h("p", { class: "muted" }, "Voice calls use your computer's default microphone and speakers. Use headphones: there is no echo cancellation, so on speakers the other person hears themselves."),
    devs,
    h("div", { class: "row gap", style: { marginTop: "12px" } }, tone, mic),
    result);
}

const mb = (n) => (n / 1e6).toFixed(n > 1e7 ? 0 : 1) + " MB";
const kv = (k, v) => h("div", { class: "kv" }, h("span", { class: "muted" }, k), h("span", {}, v));

export function settings(root) {
  const body = h("div", { class: "cards" }, spinner());
  root.append(pageHead("Settings"), body);
  (async () => {
    const [me, status, usage, pubs, auto] = await Promise.all([
      hop("me"), hop("status"), hop("storage_usage").catch(() => null), hop("pubs_info").catch(() => []), hop("auto_pubs_enabled").catch(() => true),
    ]);
    S.me = me;
    const nameIn = h("input", { type: "text", value: me.display_name || "", placeholder: me.generated_name, maxlength: "40" });
    const bio = h("textarea", { rows: "3", maxlength: "160", placeholder: "A line about you" }, me.bio || "");
    const photo = h("input", { type: "file", accept: "image/*", class: "hidden" });
    const face = h("div", {}, avatar(me, 84));
    photo.onchange = async () => {
      if (!photo.files[0]) return;
      const b = await attempt(() => prepareAvatar(photo.files[0]));
      if (b && (await attempt(() => hop("set_avatar", { image: b }))) !== undefined) {
        S.me = await hop("me");
        clear(face).append(avatar(S.me, 84));
        S.refreshNav();
        toast("Photo updated");
      }
      photo.value = "";
    };
    const words = h("div", {});
    const showWords = async () => {
      if (!(await confirmDialog("Show your recovery words?", "Anyone who sees these can take over your account. Make sure nobody is looking.", "Show"))) return;
      const w = (await hop("export_mnemonic")).split(/\s+/);
      clear(words).append(
        h("div", { class: "words" }, w.map((x) => h("span", {}, x))),
        h("p", { class: "muted small" }, "Write them down, in order, and keep them somewhere safe. They are the only way to move your account to another device."));
    };
    clear(body).append(
      h("div", { class: "col" },
      h("div", { class: "card" },
        h("h3", {}, "Your profile"),
        h("div", { class: "row gap", style: { margin: "12px 0" } },
          face,
          h("div", {}, h("button", { class: "btn small", on: { click: () => photo.click() } }, "Change photo"), photo, h("div", { class: "muted small", style: { marginTop: "6px" } }, "@" + me.handle))),
        h("label", { class: "field" }, "Name"), nameIn,
        h("label", { class: "field" }, "Bio"), bio,
        h("div", { class: "row end", style: { marginTop: "12px" } },
          h("button", {
            class: "btn primary",
            on: {
              click: async () => {
                if ((await attempt(() => hop("set_profile", { display_name: nameIn.value.trim() || null, bio: bio.value.trim() || null }))) !== undefined) {
                  S.me = await hop("me");
                  S.refreshNav();
                  toast("Saved");
                }
              },
            },
          }, "Save"))),
      h("div", { class: "card" },
        h("h3", {}, "Back up your account"),
        h("p", { class: "muted" }, "Your account is a key on this computer. Your 24 recovery words are the only way to move it to a phone or another computer."),
        h("button", { class: "btn", on: { click: showWords } }, icon("Key", 18), "Show recovery words"),
        words),
      h("div", { class: "card" },
        h("h3", {}, "This computer"),
        h("p", { class: "muted" }, "An account can be online on only one device at a time: its key is also its network address, so a phone and a computer using the same account keep knocking each other offline. To use both, give this computer its own account and connect the two with an invite."),
        h("button", {
          class: "btn danger",
          on: {
            click: async () => {
              if (await confirmDialog("Sign out of this computer?", "This removes the account, its feeds and its messages from this computer, and Hop restarts. Your phone and other people are not affected, and you can restore the account any time with its 24 recovery words.", "Sign out", true)) {
                const done = await attempt(async () => { await invoke("sign_out"); return true; });
                if (done) location.replace(location.pathname); // back to the welcome screen
              }
            },
          },
        }, "Sign out of this computer")),
      ),
      h("div", { class: "col" },
      h("div", { class: "card" },
        h("h3", {}, "Network"),
        kv("Status", status.online ? "Online" : "Offline"),
        kv("Connected peers", String(status.peers)),
        kv("Feeds on this computer", String(status.feeds)),
        kv("Messages held", String(status.messages))),
      pubsCard(pubs, auto),
      soundCard(),
      usage && h("div", { class: "card" },
        h("h3", {}, "Storage"),
        kv("Feeds", mb(usage.feeds_bytes)),
        kv("Images", mb(usage.images_bytes)),
        kv("Image cache limit", mb(usage.limit_bytes))),
      ),
      h("p", { class: "muted small", style: { padding: "4px 20px 28px" } }, "Hop for Windows " + (S.version || "")),
    );
  })().catch((e) => clear(body).append(emptyState("Couldn't load settings", String(e))));
}
