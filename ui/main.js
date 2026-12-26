const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const NAMES = {
  session: "Session, 5 hours",
  weekly_all: "Week, all models",
  weekly_scoped: "Week",
};

const HOUR = 60 * 60 * 1000;
const WINDOWS = {
  session: 5 * HOUR,
  weekly_all: 7 * 24 * HOUR,
  weekly_scoped: 7 * 24 * HOUR,
};

// The offer is not in Claude Code's data, so its published dates are here:
// https://support.claude.com/en/articles/19096155-holiday-2026-usage-promotion
const PROMO = {
  start: new Date("2026-12-21T11:00:00-08:00"),
  end: new Date("2027-01-03T16:00:00-08:00"),
};

const ERRORS = {
  not_installed: "Claude Desktop or Claude Code was not found. One of them is required.",
  not_signed_in: "To see your limits, sign in to Claude once on Anthropic's site.",
  no_plan_data:
    "Claude returned no limits. A subscription sign-in and a recent version of Claude are required.",
  unavailable: "Limits are temporarily unavailable. Will retry automatically.",
  timed_out: "Claude did not respond in time. Will retry automatically.",
};

const refreshButton = document.getElementById("refresh");
const signInButton = document.getElementById("sign-in");
const notice = document.getElementById("notice");
const list = document.getElementById("limits");
const promo = document.getElementById("promo");
const sessions = document.getElementById("sessions");
const sessionList = document.getElementById("session-list");
const updated = document.getElementById("updated");

let state = { snapshot: null, error: null, sessions: [] };
let fittedHeight = 0;

function duration(ms) {
  const minutes = Math.ceil(ms / 60000);
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${minutes % 60}m`;
  return `${minutes}m`;
}

// Usage expected by now if the limit were spent evenly and hit 100% at reset.
function evenPace(kind, left) {
  const length = WINDOWS[kind];
  if (!length || left === null || left <= 0) return null;
  return Math.max(0, 1 - left / length) * 100;
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function limitItem(limit, now) {
  const left = limit.resets_at ? new Date(limit.resets_at) - now : null;
  const expired = left !== null && left <= 0;
  const base = NAMES[limit.kind] ?? limit.kind;
  const name = limit.scope ? `${base}: ${limit.scope}` : base;

  const item = element("li", limit.severity);
  const row = element("div", "row");
  row.append(
    element("span", "name", name),
    element("span", "percent", expired ? "—" : `${Math.round(limit.percent)}%`),
  );
  const bar = element("progress");
  bar.max = 100;
  bar.value = expired ? 0 : limit.percent;
  bar.setAttribute("aria-label", name);
  const scale = element("div", "scale");
  scale.append(bar);
  item.append(row, scale);

  const pace = evenPace(limit.kind, left);
  if (pace !== null) {
    const marker = element("div", "pace");
    marker.style.left = `${pace}%`;
    scale.append(marker);
  }
  if (left !== null) {
    const text = expired ? "Limit reset, waiting for new data" : `Resets in ${duration(left)}`;
    const details = element("div", "row reset");
    details.append(element("span", "", text));
    if (pace !== null) details.append(element("span", "", `Even pace: ${Math.round(pace)}%`));
    item.append(details);
  }
  return item;
}

function sessionItem({ title, percent }) {
  const name = title ?? "Untitled session";
  const item = element("li", "row");
  const label = element("span", "name", name);
  label.title = name;
  const share = percent < 1 ? "<1%" : `${Math.round(percent)}%`;
  item.append(label, element("span", "percent", share));
  return item;
}

function renderPromo(now) {
  promo.hidden = now < PROMO.start || now >= PROMO.end;
  const end = PROMO.end.toLocaleString([], {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  promo.textContent = `Holiday offer: 2x limits until ${end}`;
}

function fitWindow() {
  const height = Math.ceil(document.body.getBoundingClientRect().height);
  if (height !== fittedHeight) {
    fittedHeight = height;
    invoke("fit_popup", { height });
  }
}

function render() {
  const now = new Date();
  renderPromo(now);
  sessions.hidden = state.sessions.length === 0;
  sessionList.replaceChildren(...state.sessions.map(sessionItem));
  const { snapshot, error } = state;

  notice.hidden = !error;
  notice.textContent = error ? ERRORS[error] : "";
  signInButton.hidden = error !== "not_signed_in";
  list.replaceChildren(...(snapshot?.limits ?? []).map((limit) => limitItem(limit, now)));

  if (snapshot) {
    const time = new Date(snapshot.fetched_at).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
    });
    updated.textContent = error ? `Last update at ${time}` : `Updated at ${time}`;
  } else {
    updated.textContent = error ? "No data yet" : "Loading…";
  }
  fitWindow();
}

function show(next) {
  state = next;
  refreshButton.disabled = false;
  render();
}

refreshButton.addEventListener("click", () => {
  refreshButton.disabled = true;
  invoke("refresh");
});

document.getElementById("resets").addEventListener("click", () => invoke("open_usage_page"));

signInButton.addEventListener("click", async () => {
  signInButton.disabled = true;
  signInButton.textContent = "Finish in the browser…";
  const signedIn = await invoke("sign_in");
  signInButton.disabled = false;
  signInButton.textContent = signedIn ? "Sign in with browser" : "Sign-in failed. Try again";
});

listen("state", (event) => show(event.payload)).then(async () => show(await invoke("get_state")));
setInterval(render, 30000);
