const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const NAMES = {
  session: "Session, 5 hours",
  weekly_all: "Week, all models",
  weekly_scoped: "Week",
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
  item.append(row, bar);
  if (left !== null) {
    const text = expired ? "Limit reset, waiting for new data" : `Resets in ${duration(left)}`;
    item.append(element("div", "reset", text));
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
