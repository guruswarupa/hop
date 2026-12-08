#!/usr/bin/env python3
"""End-to-end test of the Hop 0.2 release APK on two emulators, driven through the UI.

  A and B are two emulators (default emulator-5560 / emulator-5562) that reach
  each other through iroh's public relays, like two phones on different networks.
  CLI nodes (`hop run --control`) and a private `hop-pub` play extra people.

Usage:
  scripts/e2e/v02.py --apk android/app/build/outputs/apk/release/app-release.apk \
      --shots brand/screenshots/e2e-v02 [--only onboarding,avatar,...]

Phases (in order): onboarding avatar images folding notifications groups
voice video regression. Each step prints PASS/FAIL with its duration. A failing
step saves screenshots and logcats to $HOP_E2E_SHOTS and the run continues with
the next phase when it can.
"""
import argparse
import hashlib
import os
import re
import subprocess
import sys
import time
import traceback

sys.path.insert(0, os.path.dirname(__file__))
from hopui import Device  # noqa: E402
import two_phones as tp  # noqa: E402
from two_phones import CliNode, PubNode, wait_text, post_id_with_text, tab  # noqa: E402

ROOT = tp.ROOT
RESULTS = tp.RESULTS
SHOTS = None
PUB_PORT = 7790


def shot(dev, name):
    if SHOTS:
        dev.screenshot(name, SHOTS)


step = tp.step


# --------------------------------------------------------------------- helpers

def onboard(dev, accept_code=None, invite_instead=False):
    """0.2 onboarding: welcome → name reveal → guidelines (4 beats) → invite."""
    dev.launch()
    dev.tap(tag="create-identity", timeout=60)
    dev.wait(tag="reveal-name", timeout=30)
    time.sleep(2.5)
    name = dev.find(tag="reveal-name").get("text").replace(" |", "").strip()
    dev.tap(tag="reveal-continue")
    dev.wait(tag="guidelines", timeout=30)
    pages = 0
    while dev.find(tag="guidelines-done") is None:
        dev.tap(tag="guidelines-next")
        pages += 1
        time.sleep(0.8)
        assert pages < 10, "guidelines never ended"
    shot(dev, f"00-{dev.name.lower()}-guidelines-last")
    dev.tap(tag="guidelines-done")
    dev.wait(tag="skip-invite", timeout=30)
    if accept_code:
        dev.type_into("invite-input", accept_code)
        dev.key("KEYCODE_BACK")
        dev.tap(tag="invite-connect")
        dev.wait(tag="compose-fab", timeout=60)
    elif invite_instead:
        dev.tap(tag="invite-instead")
    else:
        dev.tap(tag="skip-invite")
    return name, pages + 1


def go_home(dev):
    tab(dev, "home")


def compose_post(dev, text, images=0):
    go_home(dev)
    dev.tap(tag="compose-fab")
    dev.tap(tag="compose-field")
    dev.type(text)
    if images:
        dev.key("KEYCODE_BACK")  # keyboard away so the toolbar is reachable
        if dev.find(tag="compose-field") is None:  # BACK closed the composer
            raise RuntimeError("compose closed on BACK")
        dev.tap(tag="add-images")
        pick_photos(dev, images)
        dev.wait(tag="attachment", timeout=30)
        end = time.time() + 30
        while len(dev.find_all(tag="attachment")) < images and time.time() < end:
            time.sleep(1)
        assert len(dev.find_all(tag="attachment")) == images, "attachments missing"
    dev.tap(tag="send-post")
    dev.wait(tag="compose-fab", timeout=60)


def pick_photos(dev, n):
    """Drives the system photo picker: taps the first n photos, then Add/Done."""
    end = time.time() + 30
    items = []
    while time.time() < end:
        root = dev.dump()
        items = [x for x in root.iter("node") if re.match(r"(Photo|Image) taken", x.get("content-desc", "") or "")]
        if len(items) >= n:
            break
        time.sleep(1)
    assert len(items) >= n, f"photo picker shows {len(items)} photos"
    if n == 1:
        dev.tap_xy(*dev.center(items[0]))
        return
    for it in items[:n]:
        dev.tap_xy(*dev.center(it))
        time.sleep(0.5)
    for label in ("Add", "Done", "Add (2)", "Add (3)"):
        b = dev.find(text=label) or dev.find(contains=f"Add ({n})")
        if b is not None:
            dev.tap_xy(*dev.center(b))
            return
    raise RuntimeError("no Add button in the photo picker")


def has_in_subtree(node, **kw):
    return any(Device._match(c, **kw) for c in node.iter("node"))


def post_node(dev, text, root=None):
    root = root if root is not None else dev.dump()
    for n in root.iter("node"):
        if n.get("resource-id", "").startswith("post-") and any(text in (c.get("text") or "") for c in n.iter("node")):
            return n
    return None


def scroll_up(dev):
    dev.shell("input swipe 540 900 540 1900 200")
    time.sleep(0.8)


def double_tap(dev, x, y):
    # Two `input` processes ~120 ms apart: back-to-back calls are too slow for a double tap.
    dev.shell(f"input tap {x} {y} & sleep 0.12; input tap {x} {y}; wait")


def net_speed(dev, preset):
    """Emulator link speed (gsm, gprs, edge, umts, hsdpa, lte, full)."""
    dev.adb("emu", "network", "speed", preset, check=False)


def png_hash(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


# ------------------------------------------------------------------- scenario

class V02:
    def __init__(self, a, b, apk, workdir):
        self.a, self.b, self.apk, self.workdir = a, b, apk, workdir
        self.marker = str(int(time.time()))[-5:]
        self.c = self.d = self.pub = None
        self.state_file = os.path.join(workdir, "state.json")
        if os.path.exists(self.state_file):
            import json
            for k, v in json.load(open(self.state_file)).items():
                setattr(self, k, v)

    def save(self):
        import json
        keys = ("name_a", "name_b", "first_post", "img_post", "code")
        json.dump({k: getattr(self, k) for k in keys if hasattr(self, k)}, open(self.state_file, "w"))

    # ---------------------------------------------------------- 1 onboarding
    @step("1a install release APK on both emulators")
    def install(self):
        for d in (self.a, self.b):
            d.uninstall()
            d.install(self.apk)
            d.airplane(False)
            d.logcat_clear()
        v = self.a.shell("dumpsys package social.hop | grep versionName").strip()
        return v

    @step("1b A onboards (incl. guidelines) and makes an invite")
    def a_onboards(self):
        self.name_a, pages = onboard(self.a, invite_instead=True)
        code = self.a.wait(tag="invite-code", timeout=60).get("text")
        assert code.startswith("hop1."), code
        self.code = code
        shot(self.a, "01-a-invite")
        return f"{self.name_a}; {pages} guideline pages; invite {len(code)} chars"

    @step("1c B onboards and accepts A's invite")
    def b_accepts(self):
        self.name_b, _ = onboard(self.b, accept_code=self.code)
        return self.name_b

    @step("1d both follow each other")
    def mutual(self):
        t0 = time.time()
        for me, other in ((self.a, self.name_b), (self.b, self.name_a)):
            def refresh(me=me):
                tab(me, "home")
                tab(me, "me")
            if me.find(tag="tab-me") is None:
                me.back()
            tab(me, "me")
            wait_text(me, "1 Following", timeout=120, refresh=refresh)
            wait_text(me, "1 Follower", timeout=120, refresh=refresh)
        shot(self.b, "02-b-profile-follows")
        return f"{time.time() - t0:.1f}s"

    # ------------------------------------------------------------ 2 avatar
    @step("2 A sets a profile photo; B sees it on A's post and profile")
    def avatar(self):
        self.first_post = f"First post from A {self.marker}"
        compose_post(self.a, self.first_post)
        go_home(self.b)
        wait_text(self.b, self.first_post, timeout=90)
        tab(self.a, "me")
        self.a.tap(tag="edit-profile")
        self.a.tap(tag="choose-photo")
        pick_photos(self.a, 1)
        self.a.wait(tag="crop-use", timeout=30)
        shot(self.a, "03-a-avatar-crop")
        self.a.tap(tag="crop-use")
        self.a.wait(tag="avatar-photo", timeout=30)
        self.a.tap(tag="save-profile")
        t0 = time.time()
        # B: no navigation, the home row must update live.
        end = time.time() + 120
        while time.time() < end:
            n = post_node(self.b, self.first_post)
            if n is not None and has_in_subtree(n, tag="avatar-photo"):
                break
            time.sleep(1)
        else:
            raise TimeoutError("A's photo never showed on B's home row")
        dt = time.time() - t0
        shot(self.b, "04-b-sees-a-photo-on-post")
        # Profile page.
        n = post_node(self.b, self.first_post)
        av = [c for c in n.iter("node") if Device._match(c, tag="avatar-photo")][0]
        self.b.tap_xy(*self.b.center(av))
        self.b.wait(tag="avatar-photo", timeout=20)
        self.b.wait(tag="follow-button", timeout=20)
        shot(self.b, "05-b-a-profile-with-photo")
        self.b.back()
        return f"photo on B's home row {dt:.1f}s after save"

    # ------------------------------------------------------------ 3 images
    def wait_images(self, dev, text, n, timeout, full=True):
        """Waits until the post with `text` shows n image tiles (and n full images if `full`).
        Returns (t_tiles, t_full, saw_preview_first)."""
        t0 = time.time()
        t_tiles = None
        saw_preview = False
        end = time.time() + timeout
        while time.time() < end:
            root = dev.dump()
            node = post_node(dev, text, root)
            if node is not None:
                tiles = [c for c in node.iter("node") if re.fullmatch(r"image-[0-9a-f]{64}", c.get("resource-id", "").split("/")[-1])]
                fulls = [c for c in node.iter("node") if c.get("resource-id", "").split("/")[-1].startswith("image-full-")]
                if len(tiles) >= n and t_tiles is None:
                    t_tiles = time.time() - t0
                if tiles and len(fulls) < len(tiles):
                    if not saw_preview:
                        shot(dev, f"06a-{dev.name.lower()}-image-preview")
                    saw_preview = True
                if len(tiles) >= n and (not full or len(fulls) >= n):
                    return t_tiles, time.time() - t0, saw_preview
            time.sleep(0.5)
        raise TimeoutError(f"{dev.name}: images of '{text}' not ready in {timeout}s")

    @step("3a A posts text + 2 images; B sees blurred previews, then full images")
    def images_live(self):
        self.img_post = f"Two pictures from A {self.marker}"
        go_home(self.b)
        # B on an EDGE-speed link, so the blurred preview is on screen long enough to see.
        net_speed(self.b, "edge")
        try:
            compose_post(self.a, self.img_post, images=2)
            t0 = time.time()
            wait_text(self.b, self.img_post, timeout=90)
            t_text = time.time() - t0
            t_tiles, t_full, saw_preview = self.wait_images(self.b, self.img_post, 2, timeout=180)
        finally:
            net_speed(self.b, "full")
        shot(self.b, "06-b-post-with-images")
        assert saw_preview, "never saw the blurred preview before the full image"
        return f"B on EDGE: post {t_text:.1f}s, tiles +{t_tiles:.1f}s, both full images +{t_full:.1f}s; blurred preview shown first"

    @step("3b image viewer opens and double-tap zooms")
    def viewer(self):
        node = post_node(self.b, self.img_post)
        tile = [c for c in node.iter("node") if re.fullmatch(r"image-[0-9a-f]{64}", c.get("resource-id", "").split("/")[-1])][0]
        self.b.tap_xy(*self.b.center(tile))
        self.b.wait(tag="image-viewer", timeout=15)
        time.sleep(1.5)
        p1 = self.b.screenshot("07-b-viewer", SHOTS)
        double_tap(self.b, 540, 1200)
        time.sleep(1.5)
        p2 = self.b.screenshot("08-b-viewer-zoomed", SHOTS)
        changed = png_hash(p1) != png_hash(p2)
        double_tap(self.b, 540, 1200)
        time.sleep(1)
        self.b.tap(tag="viewer-close")
        assert changed, "double tap did not change the picture (zoom)"
        return "zoom changes the frame"

    @step("3c offline delivery via pub: B offline, A posts 2 images, A offline, B online")
    def images_via_pub(self):
        self.ensure_pub()
        self.b.airplane(True)
        time.sleep(3)
        text = f"Pictures while B was away {self.marker}"
        m0, b0 = self.pub_messages(), self.pub_blob_count()
        compose_post(self.a, text, images=2)
        # Let the pub take the post and both blobs, then take A away.
        t_up = time.time()
        if not self.wait_pub(m0, b0, 2, 120):
            raise TimeoutError(f"pub never got A's post and images (messages {m0}->{self.pub_messages()}, blobs {b0}->{self.pub_blob_count()})")
        t_up = time.time() - t_up
        self.a.airplane(True)
        time.sleep(3)
        self.b.airplane(False)
        t0 = time.time()
        go_home(self.b)
        wait_text(self.b, text, timeout=240)
        t_text = time.time() - t0
        _, t_full, _ = self.wait_images(self.b, text, 2, timeout=240)
        shot(self.b, "09-b-images-via-pub")
        self.a.airplane(False)
        return f"pub had post+images {t_up:.1f}s after send; B got post {t_text:.1f}s, full images {t_full:.1f}s after coming back (A offline)"

    # ----------------------------------------------------------- pub / CLI
    def ensure_pub(self):
        if self.pub is not None:
            return
        pubdir = os.path.join(self.workdir, "pub")
        subprocess.run(["rm", "-rf", pubdir, pubdir + ".log"])
        self.pub = PubNode(pubdir, port=PUB_PORT, status_every=3)
        for dev in (self.a, self.b):
            self.accept_on(dev, self.pub.invite)
        time.sleep(15)

    def pub_blob_count(self):
        d = os.path.join(self.workdir, "pub", "blobs")
        return sum(len(f) for _, _, f in os.walk(d)) if os.path.isdir(d) else 0

    def pub_messages(self):
        with open(self.pub.log.name) as f:
            found = re.findall(r"messages=(\d+)", f.read())
        return int(found[-1]) if found else 0

    def wait_pub(self, msgs_before, blobs_before, blobs, timeout):
        """Waits until the pub holds a new message and `blobs` more image blobs."""
        end = time.time() + timeout
        while time.time() < end:
            if self.pub_messages() > msgs_before and self.pub_blob_count() >= blobs_before + blobs:
                return True
            time.sleep(2)
        return False

    def accept_on(self, dev, code):
        tab(dev, "home")
        dev.tap(desc="Invite a friend")
        dev.type_into("invite-input", code)
        dev.key("KEYCODE_BACK")
        dev.tap(tag="invite-connect")
        dev.wait(tag="follow-button", timeout=90)
        dev.back()

    def cli(self, name, display):
        node = CliNode(name, os.path.join(self.workdir, name.lower()))
        node.cmd(f"name {display}", "ok name")
        return node

    # ----------------------------------------------------------- 4 folding
    @step("4 B replies; on A the reply shows expanded, then folds after ~6 s")
    def folding(self):
        go_home(self.a)
        # Bring A's first post to the top of the feed area.
        for _ in range(6):
            scroll_up(self.a)
        go_home(self.b)
        pid = None
        end = time.time() + 30
        while pid is None and time.time() < end:
            pid = post_id_with_text(self.b, self.img_post) or post_id_with_text(self.b, self.first_post)
            if pid is None:
                scroll_up(self.b)
        assert pid, "A's post not found on B"
        self.fold_parent = pid
        self.reply_text = f"Lovely, from B {self.marker}"
        self.b.tap(tag=f"reply-{pid}")
        self.b.tap(tag="compose-field")
        self.b.type(self.reply_text)
        self.b.tap(tag="send-post")
        self.b.wait(tag="compose-fab", timeout=30)
        t0 = time.time()
        # Expanded: the reply row is visible under the parent.
        t_exp = None
        while time.time() - t0 < 90:
            root = self.a.dump()
            rows = [n for n in root.iter("node") if n.get("resource-id", "").split("/")[-1].startswith("reply-row-")]
            if any(any(self.reply_text in (c.get("text") or "") for c in r.iter("node")) for r in rows):
                t_exp = time.time() - t0
                shot(self.a, "10-a-reply-expanded")
                break
            time.sleep(0.4)
        assert t_exp is not None, "reply never appeared expanded on A"
        t_shown = time.time()
        while time.time() - t_shown < 20:
            root = self.a.dump()
            still = any(self.reply_text in (n.get("text") or "") for n in root.iter("node"))
            fold = [n for n in root.iter("node") if n.get("resource-id", "").split("/")[-1] == f"fold-{pid}"]
            if not still and fold:
                t_fold = time.time() - t_shown
                time.sleep(1)
                shot(self.a, "11-a-reply-folded")
                txt = self.a.find(tag="fold-text")
                return (f"reply on A {t_exp:.1f}s after send; folded {t_fold:.1f}s after it appeared; "
                        f"summary '{txt.get('text') if txt is not None else '?'}'")
            time.sleep(0.4)
        raise TimeoutError("reply never folded")

    # ------------------------------------------------------ 5 notifications
    @step("5 notifications: reply/mention cards, grouped likes from CLI nodes")
    def notifications(self):
        # C and D join A's network through invites, then like, reply and mention.
        self.c = self.c or self.cli("C", "Cli Carol")
        self.d = self.d or self.cli("D", "Cli Dave")
        for node in (self.c, self.d):
            tab(self.a, "home")
            self.a.tap(desc="Invite a friend")
            code = self.a.wait(tag="invite-code", timeout=60).get("text")
            node.cmd(f"accept {code}", "accepted", timeout=90)
            self.a.back()
        handle = self.a_handle()
        # Wait until C and D hold A's first post.
        pid = self.wait_cli_post(self.c, self.first_post, 120)
        self.wait_cli_post(self.d, self.first_post, 120)
        self.c.cmd(f"like {pid}", "ok like")
        self.d.cmd(f"like {pid}", "ok like")
        self.c.cmd(f"reply {pid} Carol replying from the CLI {self.marker}", "posted")
        self.d.cmd(f"post Hey @{handle} look at this {self.marker}", "posted")
        t0 = time.time()
        tab(self.a, "notifications")
        refresh = lambda: (tab(self.a, "home"), tab(self.a, "notifications"))
        wait_text(self.a, "Carol replying from the CLI", timeout=120, refresh=refresh)
        wait_text(self.a, "look at this", timeout=120, refresh=refresh)
        wait_text(self.a, "Cli Dave", timeout=120, refresh=refresh)
        dt = time.time() - t0
        root = self.a.dump()
        tags = sorted({n.get("resource-id", "").split("/")[-1] for n in root.iter("node") if "notification-" in n.get("resource-id", "") or "section-" in n.get("resource-id", "")})
        shot(self.a, "12-a-notifications")
        like_text = " ".join((n.get("text") or "") for n in root.iter("node") if "liked" in (n.get("text") or ""))
        assert any(t.startswith("notification-card-Reply") for t in tags), f"no reply card: {tags}"
        assert any(t.startswith("notification-card-Mention") for t in tags), f"no mention card: {tags}"
        return f"all in {dt:.1f}s; tags {tags}; likes: '{like_text[:80]}'"

    def a_handle(self):
        tab(self.a, "me")
        root = self.a.dump()
        for n in root.iter("node"):
            t = n.get("text") or ""
            if re.fullmatch(r"@[\w.-]+", t):
                return t[1:]
        raise RuntimeError("A's handle not on the profile")

    def wait_cli_post(self, node, text, timeout):
        end = time.time() + timeout
        while time.time() < end:
            for l in node.query("network", "end network") + node.query("timeline", "end timeline"):
                if l.startswith("post ") and text in l:
                    return l.split()[1]
            time.sleep(3)
        raise TimeoutError(f"{node.name} never got '{text}'")

    # ------------------------------------------------------------ 6 groups
    def open_group(self, dev, name, timeout=120):
        tab(dev, "messages")
        refresh = lambda: (tab(dev, "home"), tab(dev, "messages"))
        wait_text(dev, name, timeout=timeout, refresh=refresh)
        dev.tap(tag=f"group-row-{name}")
        dev.wait(tag="group-chat", timeout=20)

    def group_send(self, dev, text):
        dev.tap(tag="chat-field")
        dev.type(text)
        dev.tap(tag="chat-send")

    def cli_group(self, node, name, timeout=120):
        end = time.time() + timeout
        while time.time() < end:
            for l in node.query("groups", "end groups"):
                if l.startswith("group ") and l.endswith(" " + name):
                    return l.split()[1]
            time.sleep(3)
        raise TimeoutError(f"{node.name} never saw group {name}")

    def cli_wait_gmsg(self, node, gid, text, timeout=120):
        end = time.time() + timeout
        while time.time() < end:
            if any(text in l for l in node.query(f"gmsgs {gid}", "end gmsgs")):
                return True
            time.sleep(3)
        return False

    @step("6 group chat: A creates with B and CLI C; messages all ways; rename; remove C")
    def groups(self):
        self.c = self.c or self.cli("C", "Cli Carol")
        gname = f"Trio {self.marker}"
        tab(self.a, "messages")
        self.a.tap(tag="new-group")
        self.a.wait(tag="new-group-screen")
        self.a.tap(contains=self.name_b, timeout=60)
        self.a.tap(contains="Cli Carol", timeout=60)
        self.a.tap(tag="group-next")
        self.a.type_into("group-name", gname)
        self.a.tap(tag="group-create")
        self.a.wait(tag="group-chat", timeout=60)
        t0 = time.time()
        m1 = f"Hello trio from A {self.marker}"
        self.group_send(self.a, m1)
        self.open_group(self.b, gname)
        wait_text(self.b, m1, timeout=120)
        t_b = time.time() - t0
        gid = self.cli_group(self.c, gname)
        assert self.cli_wait_gmsg(self.c, gid, m1), "C never got A's group message"
        t_c = time.time() - t0
        m2 = f"B says hi to the trio {self.marker}"
        t1 = time.time()
        self.group_send(self.b, m2)
        wait_text(self.a, m2, timeout=120)
        t_ba = time.time() - t1
        m3 = f"Carol from the CLI in the group {self.marker}"
        t1 = time.time()
        self.c.cmd(f"gsend {gid} {m3}", "sent")
        wait_text(self.a, m3, timeout=120)
        wait_text(self.b, m3, timeout=120)
        t_c_ab = time.time() - t1
        shot(self.a, "13-a-group-chat")
        shot(self.b, "14-b-group-chat")
        # Rename (admin = A).
        new = f"Duo {self.marker}"
        self.a.tap(tag="group-info")
        self.a.wait(tag="group-info-screen")
        self.a.tap(tag="rename-group")
        self.a.tap(tag="rename-field")
        self.a.clear_field()
        self.a.type(new)
        self.a.tap(tag="rename-save")
        t1 = time.time()
        wait_text(self.b, new, timeout=120)
        t_rename = time.time() - t1
        # Remove C.
        carol = [n for n in self.a.find_all() if n.get("resource-id", "").split("/")[-1].startswith("member-")
                 and any("Cli Carol" in (c.get("text") or "") for c in n.iter("node"))]
        assert carol, "C not in the member list"
        handle = carol[0].get("resource-id").split("/")[-1][len("member-"):]
        self.a.tap(tag=f"remove-{handle}")
        confirm = self.a.find(text="Remove")
        if confirm is not None and self.a.find(tag=f"remove-{handle}") is None:
            self.a.tap_xy(*self.a.center(confirm))
        time.sleep(2)
        shot(self.a, "15-a-group-info-after-remove")
        self.a.back()
        m4 = f"After Carol left the room {self.marker}"
        t1 = time.time()
        self.group_send(self.a, m4)
        wait_text(self.b, m4, timeout=120)
        t_after = time.time() - t1
        time.sleep(20)
        leaked = self.cli_wait_gmsg(self.c, gid, m4, timeout=20)
        lines = self.c.query("groups", "end groups")
        assert not leaked, "removed member C can read later messages"
        shot(self.b, "16-b-group-after-remove")
        return (f"A->B {t_b:.1f}s, A->C {t_c:.1f}s, B->A {t_ba:.1f}s, C->A+B {t_c_ab:.1f}s, rename on B {t_rename:.1f}s, "
                f"post-removal msg on B {t_after:.1f}s, C cannot read it; C sees: {[l for l in lines if gid in l]}")


PHASES = ["onboarding", "avatar", "images", "folding", "notifications", "groups", "voice", "video", "regression"]


def run_phase(s, name):
    fns = {
        "onboarding": [s.install, s.a_onboards, s.b_accepts, s.mutual],
        "avatar": [s.avatar],
        "images": [s.images_live, s.viewer, s.images_via_pub],
        "folding": [s.folding],
        "notifications": [s.notifications],
        "groups": [s.groups],
        "voice": [getattr(s, "voice_call", None)],
        "video": [getattr(s, "video_call", None), getattr(s, "call_paths", None)],
        "regression": [getattr(s, "regression", None)],
    }[name]
    for f in fns:
        if f is not None:
            f()


def dump_failure(devs, tagname):
    out = os.environ["HOP_E2E_SHOTS"]
    for d in devs:
        try:
            d.screenshot(f"fail-{tagname}-{d.name}", out)
            with open(os.path.join(out, f"logcat-{tagname}-{d.name}.txt"), "w") as f:
                f.write(d.logcat("hop:V HopCall:V AndroidRuntime:E *:S"))
        except Exception:
            pass


def main():
    global SHOTS
    ap = argparse.ArgumentParser()
    ap.add_argument("--apk", default=os.path.join(ROOT, "android/app/build/outputs/apk/release/app-release.apk"))
    ap.add_argument("--a", default="emulator-5560")
    ap.add_argument("--b", default="emulator-5562")
    ap.add_argument("--shots", default=None)
    ap.add_argument("--only", default=",".join(PHASES))
    ap.add_argument("--workdir", default="/tmp/hop-e2e-v02")
    ap.add_argument("--keep-going", action="store_true")
    args = ap.parse_args()
    SHOTS = args.shots
    tp.SHOTS = args.shots
    os.environ.setdefault("HOP_E2E_SHOTS", os.path.join(args.workdir, "shots"))
    os.makedirs(args.workdir, exist_ok=True)
    for sub in ("c", "d", "e", "pub"):
        subprocess.run(["rm", "-rf", os.path.join(args.workdir, sub), os.path.join(args.workdir, sub + ".log")])
    a, b = Device(args.a, "A"), Device(args.b, "B")
    for d in (a, b):
        d.wait_boot()
    if args.only.split(",")[0] == "onboarding":
        subprocess.run(["rm", "-f", os.path.join(args.workdir, "state.json")])
    s = V02(a, b, args.apk, args.workdir)
    t0 = time.time()
    ok = True
    try:
        for ph in args.only.split(","):
            try:
                run_phase(s, ph)
                s.save()
            except Exception:
                traceback.print_exc()
                dump_failure((a, b), ph)
                ok = False
                if not args.keep_going or ph == "onboarding":
                    break
    finally:
        for node in (s.c, s.d):
            if node is not None:
                try:
                    node.stop()
                except Exception:
                    pass
        for p in tp.PROCS:
            if p.poll() is None:
                p.kill()
    print("\n==== summary ====")
    for name, res, dt, note in RESULTS:
        print(f"{res}  {dt:6.1f}s  {name}  {note}")
    print(f"total {time.time() - t0:.0f}s")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
