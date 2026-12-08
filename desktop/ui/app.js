// Starts Hop: onboarding or the shell, with a tiny hash router.
import { hop, invoke, h, clear, icon, name, toast, emptyState, spinner, onEvent, debounce, paint } from "./core.js";
import { avatar } from "./avatar.js";
import { S, enc, dec } from "./state.js";
import { home, thread, profile, follows, search, personRow } from "./feed.js";
import { notifications, messages, invite, settings } from "./social.js";
import { initCalls } from "./call.js";

const app = document.getElementById("app");

// ---- first run ----------------------------------------------------------------------------------------------
function welcome() {
  const words = h("textarea", { rows: "4", placeholder: "word1 word2 word3 …  (24 words)" });
  const restore = h("div", { class: "stack hidden" },
    words,
    h("p", { class: "muted small", style: { margin: 0 } },
      "Heads up: an account can only be online on one device at a time. If this account is also open on your phone, the phone and this computer will keep knocking each other offline. Close Hop on the phone while you use the computer, or create a separate account here and connect the two with an invite."),
    h("button", {
      class: "btn primary block",
      on: {
        click: async () => {
          if (!words.value.trim()) return;
          try {
            await invoke("restore_identity", { words: words.value });
            await begin();
          } catch (e) {
            toast(String(e));
          }
        },
      },
    }, "Restore my account"),
  );
  clear(app).append(
    h("div", { class: "welcome" },
      h("div", { class: "panel" },
        h("img", { class: "logo", src: "logo.png", alt: "" }),
        h("h1", {}, "Hop"),
        h("p", { class: "muted" }, "A social network with no servers. Your account is a key on this computer, and your posts travel friend to friend."),
        h("div", { class: "stack" },
          h("button", {
            class: "btn primary block",
            on: {
              click: async (e) => {
                e.target.disabled = true;
                try {
                  await invoke("start_app");
                  await begin();
                } catch (err) {
                  toast(String(err));
                  e.target.disabled = false;
                }
              },
            },
          }, "Create my account"),
          h("button", { class: "btn block", on: { click: () => restore.classList.toggle("hidden") } }, "I already have an account (24 words)"),
          restore))),
  );
}

// ---- the shell ------------------------------------------------------------------------------------------------------------
const NAV = [
  ["/home", "Home", "Home", "HomeFilled"],
  ["/search", "Discover", "Discover", "DiscoverFilled"],
  ["/notifications", "Notifications", "Bell", "BellFilled", "notifications"],
  ["/messages", "Messages", "Messages", "MessagesFilled", "messages"],
  ["/invite", "Invite", "PersonAdd", "PersonAdd"],
  ["/settings", "Settings", "Settings", "Settings"],
];

let main, nav, side, shellEl;
let stop = () => {};

function drawNav() {
  const path = location.hash.slice(1) || "/home";
  const sig = [path, S.badges.notifications, S.badges.messages, S.me ? S.me.feed + "|" + name(S.me) + "|" + (S.me.avatar_image || "").length : ""].join("~");
  paint(nav, sig, () => [
    h("div", { class: "brand" }, h("img", { src: "logo.png", alt: "" }), h("span", {}, "Hop")),
    ...NAV.map(([to, label, ic, icOn, badge]) => {
      const on = path === to || path.startsWith(to + "/");
      const n = badge ? S.badges[badge] : 0;
      return h("a", { class: "item" + (on ? " on" : ""), href: "#" + to, "aria-label": label },
        icon(on ? icOn : ic, 24),
        h("span", { class: "label" }, label),
        n > 0 && h("span", { class: "badge" }, n > 99 ? "99+" : n));
    }),
    h("button", { class: "btn primary post", on: { click: () => S.openCompose() } }, icon("Pen", 20), h("span", { class: "label" }, "Post")),
    h("div", { class: "spacer" }),
    S.me && h("div", { class: "me-card", on: { click: () => S.go("/profile/" + enc(S.me.feed)) } },
      avatar(S.me, 40),
      h("div", { class: "grow" },
        h("div", { style: { fontWeight: 700, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" } }, name(S.me)),
        h("div", { class: "muted small" }, "@" + S.me.handle))),
  ]);
}
S.refreshNav = drawNav;

async function drawSide() {
  // Read everything first, then swap it in at once, and only if it changed: no blink, no empty gap.
  const [list, st] = await Promise.all([hop("suggestions", { limit: 5 }).catch(() => null), hop("status").catch(() => null)]);
  const sig = JSON.stringify([list && list.map((p) => [p.feed, p.i_follow]), st && [st.online, st.peers, st.feeds]]);
  paint(side, sig, () => {
    const out = [h("h3", { style: { margin: "4px 0 8px" } }, "Who to follow")];
    if (list) {
      if (!list.length) out.push(h("p", { class: "muted small" }, "Suggestions are friends of friends. They appear as the people you follow get followers of their own."));
      const box = h("div", { class: "suggest" });
      list.forEach((p) => box.append(personRow(p)));
      out.push(box);
    }
    if (st) {
      out.push(
        h("div", { class: "card", style: { margin: "18px 0 0" } },
          h("div", { class: "row gap" },
            h("span", { style: { width: "9px", height: "9px", borderRadius: "50%", background: st.online ? "#2e9b57" : "var(--tertiary)" } }),
            h("b", {}, st.online ? "Online" : "Offline")),
          h("div", { class: "muted small", style: { marginTop: "6px" } }, st.peers + (st.peers === 1 ? " peer" : " peers") + " · " + st.feeds + " feeds on this computer")));
    }
    return out;
  });
}

function route() {
  stop();
  stop = () => {};
  clear(main);
  main.scrollTop = 0;
  const [, a, b, c] = ("/" + (location.hash.slice(1) || "/home")).replace(/\/+/g, "/").split("/");
  const arg = (x) => (x ? dec(x) : x);
  let out;
  switch (a) {
    case "home":
    case "":
      out = home(main);
      break;
    case "thread": out = thread(main, arg(b)); break;
    case "profile": out = profile(main, arg(b)); break;
    case "follows": out = follows(main, arg(b), c); break;
    case "search": out = search(main, arg(b) || ""); break;
    case "notifications": out = notifications(main); break;
    case "messages": out = messages(main, b, arg(c)); break;
    case "invite": out = invite(main); break;
    case "settings": out = settings(main); break;
    default: main.append(emptyState("Not found", null));
  }
  if (typeof out === "function") stop = out;
  // Two-pane screens use the whole window: no side panel, no width limit.
  shellEl?.classList.toggle("wide", a === "messages");
  drawNav();
}

async function refreshBadges() {
  try {
    const [n, convos, groups] = await Promise.all([hop("notifications", { limit: 80 }), hop("conversations"), hop("groups")]);
    S.badges.notifications = n.filter((g) => !g.read).length;
    S.badges.messages = convos.reduce((x, c) => x + c.unread, 0) + groups.reduce((x, g) => x + g.unread, 0);
    drawNav();
  } catch {
    /* the node may still be starting */
  }
}

let begun = false;
async function begin() {
  if (begun) return;
  begun = true;
  clear(app).append(h("div", { class: "welcome" }, spinner()));
  S.me = await hop("me");
  S.version = (await invoke("app_status")).version;
  const shell = h("div", { class: "shell" });
  nav = h("nav", { class: "nav", "aria-label": "Main" });
  main = h("main", { class: "main" });
  side = h("aside", { class: "side" });
  shell.append(nav, main, side);
  shellEl = shell;
  clear(app).append(shell);
  initCalls();
  window.addEventListener("hashchange", route);
  if (!location.hash) location.hash = "#/home";
  route();
  drawSide();
  refreshBadges();
  const badges = debounce(refreshBadges, 800);
  const sideAgain = debounce(drawSide, 2500);
  const meAgain = debounce(() => hop("me").then((m) => { S.me = m; drawNav(); }).catch(() => {}), 800);
  onEvent((e) => {
    if (e === "NotificationsChanged" || e.MessagesChanged || e.GroupsChanged) badges();
    if (e === "StatusChanged") sideAgain();
    if (e.ProfilesChanged?.feeds.includes(S.me.feed)) meAgain();
  });
  setInterval(drawSide, 60_000);
}

(async function boot() {
  try {
    const st = await invoke("app_status");
    if (st.has_identity) {
      await invoke("start_app");
      await begin();
    } else {
      welcome();
    }
  } catch (e) {
    clear(app).append(emptyState("Hop couldn't start", String(e)));
  }
})();
