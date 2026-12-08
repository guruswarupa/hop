// Voice calls: the ringing card, the call bar, and a ringtone. The core does the calling; the Rust side
// opens the microphone and speakers when a call goes live.
import { hop, h, clear, icon, name, firstName, toast, attempt, onEvent, onTauri, duration } from "./core.js";
import { avatar } from "./avatar.js";
import { S } from "./state.js";

const host = () => document.getElementById("call");
let current = null; // { id, peer, state, since, muted, outgoing }
let tick = null;
let ring = null;

const REASON = {
  declined: "Declined",
  busy: "Busy right now",
  "no answer": "No answer",
  missed: "Missed call",
  unreachable: "Couldn't reach them. They may be offline. If this account is also open on a phone, the phone and this computer knock each other off the network: close Hop on one of them, or use a separate account on this computer.",
  refused: "Calls are for people within two hops",
  "connection lost": "Connection lost",
  hangup: "Call ended",
  ended: "Call ended",
};

function ringtone(on) {
  if (!on) {
    if (ring) {
      clearInterval(ring.t);
      ring.ctx.close().catch(() => {});
      ring = null;
    }
    return;
  }
  if (ring) return;
  try {
    const ctx = new AudioContext();
    const beep = (f, at, len) => {
      const o = ctx.createOscillator();
      const g = ctx.createGain();
      o.frequency.value = f;
      o.connect(g);
      g.connect(ctx.destination);
      g.gain.setValueAtTime(0.0001, ctx.currentTime + at);
      g.gain.exponentialRampToValueAtTime(0.12, ctx.currentTime + at + 0.02);
      g.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + at + len);
      o.start(ctx.currentTime + at);
      o.stop(ctx.currentTime + at + len + 0.05);
    };
    const play = () => {
      beep(784, 0, 0.35);
      beep(988, 0.4, 0.35);
    };
    ctx.resume().then(play);
    ring = { ctx, t: setInterval(play, 2200) };
  } catch {
    /* no sound is fine */
  }
}

function paint() {
  const root = clear(host());
  clearInterval(tick);
  if (!current) return ringtone(false);
  const c = current;
  if (c.state === "Incoming") {
    ringtone(true);
    root.append(
      h("div", { class: "ring-card", role: "alertdialog", "aria-label": "Incoming call" },
        h("div", { class: "who" },
          avatar(c.peer, 54),
          h("div", { class: "grow" },
            h("div", { style: { fontWeight: 700, fontSize: "17px" } }, name(c.peer)),
            h("div", { style: { opacity: 0.7 } }, "Incoming voice call"))),
        h("div", { class: "btns" },
          h("button", { class: "btn wide-btn", style: { background: "var(--danger)", color: "#fff" }, on: { click: () => attempt(() => hop("call_decline", { call_id: c.id })) } }, icon("PhoneDown", 20), "Decline"),
          h("button", { class: "btn wide-btn", style: { background: "#2e9b57", color: "#fff" }, on: { click: () => attempt(() => hop("call_accept", { call_id: c.id })) } }, icon("Phone", 20), "Accept"))),
    );
    return;
  }
  ringtone(false);
  const status = h("span", { class: "t" });
  const mute = h("button", {
    class: "round" + (c.muted ? " on" : ""),
    title: c.muted ? "Unmute" : "Mute",
    on: {
      click: async () => {
        const m = !c.muted;
        if ((await attempt(() => hop("call_set_muted", { call_id: c.id, muted: m }))) !== undefined) {
          c.muted = m;
          paint();
        }
      },
    },
  }, icon(c.muted ? "MicOff" : "Mic", 22));
  root.append(
    h("div", { class: "call-bar", role: "status" },
      avatar(c.peer, 36),
      h("div", {}, h("div", { style: { fontWeight: 700, fontSize: "14px", lineHeight: 1.1 } }, firstName(c.peer)), status),
      c.state === "Active" && mute,
      h("button", { class: "round end", title: "End call", on: { click: () => attempt(() => hop("call_end", { call_id: c.id })) } }, icon("PhoneDown", 22))),
  );
  const draw = () => {
    status.textContent =
      c.state === "Active"
        ? duration(Date.now() - c.since) + (c.muted ? " · muted" : "")
        : c.state === "Outgoing" ? "Calling…" : c.state === "Ringing" ? "Ringing…" : "Connecting…";
  };
  draw();
  if (c.state === "Active") tick = setInterval(draw, 1000);
}

async function onCall(e) {
  const ev = e.CallState;
  if (!ev) return;
  const state = typeof ev.state === "string" ? ev.state : "Ended";
  if (current && current.id !== ev.call_id) return; // one call at a time: the core refuses a second
  if (state === "Ended") {
    if (current) {
      const reason = ev.state.Ended?.reason || "ended";
      const mine = current;
      current = null;
      paint();
      if (!(reason === "hangup" && !mine.outgoing && mine.state === "Incoming")) toast(REASON[reason] || "Call ended", reason === "unreachable" ? 10000 : 3200);
    }
    return;
  }
  if (!current) {
    const peer = await hop("profile", { feed: ev.peer }).catch(() => null);
    if (!peer) return;
    current = { id: ev.call_id, peer, state, outgoing: state === "Outgoing", muted: false, since: Date.now() };
  } else {
    if (state === "Active" && current.state !== "Active") current.since = Date.now();
    current.state = state;
  }
  paint();
}

export function initCalls() {
  onEvent(onCall);
  // The microphone or speakers could not be opened for this call: say so, with what to do.
  onTauri("hop-audio-error", (msg) => toast(msg, 9000));
  S.startCall = async (peer) => {
    if (current) return toast("You're already in a call.");
    await attempt(() => hop("call_start", { feed: peer.feed }));
  };
}
