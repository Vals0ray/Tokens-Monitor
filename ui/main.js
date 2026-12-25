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
const updated = document.getElementById("updated");

let state = { snapshot: null, error: null };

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

function render() {
  const now = new Date();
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
    updated.textContent = error ? `Outdated, last updated at ${time}` : `Updated at ${time}`;
  } else {
    updated.textContent = error ? "No data yet" : "Loading…";
  }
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

signInButton.addEventListener("click", async () => {
  signInButton.disabled = true;
  signInButton.textContent = "Finish in the browser…";
  const signedIn = await invoke("sign_in");
  signInButton.disabled = false;
  signInButton.textContent = signedIn ? "Sign in with browser" : "Sign-in failed. Try again";
});

listen("state", (event) => show(event.payload)).then(async () => show(await invoke("get_state")));
setInterval(render, 30000);
