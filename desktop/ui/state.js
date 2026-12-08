// What every screen needs to know: who I am, where we are, and how to move.
export const S = {
  me: null,
  badges: { notifications: 0, messages: 0 },
  /** Go to a route: `go("/profile/" + enc(feed))`. */
  go(path) { location.hash = "#" + path; },
  refreshNav: () => {},
  startCall: () => {},
  openCompose: () => {},
};
export const enc = encodeURIComponent;
export const dec = decodeURIComponent;
