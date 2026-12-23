const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const NAMES = {
  session: "Сесія, 5 годин",
  weekly_all: "Тиждень, усі моделі",
  weekly_scoped: "Тиждень",
};

const ERRORS = {
  not_installed: "Claude Code не знайдено. Встановіть його та увійдіть в акаунт.",
  not_signed_in: "Увійдіть в акаунт: виконайте claude auth login у терміналі.",
  no_plan_data:
    "Claude Code не повернув лімітів. Потрібні вхід із підпискою та свіжа версія Claude Code.",
  unavailable: "Ліміти тимчасово недоступні. Спробую ще раз автоматично.",
  timed_out: "Claude Code не відповів вчасно. Спробую ще раз автоматично.",
};

const refreshButton = document.getElementById("refresh");
const notice = document.getElementById("notice");
const list = document.getElementById("limits");
const updated = document.getElementById("updated");

let state = { snapshot: null, error: null };

function duration(ms) {
  const minutes = Math.ceil(ms / 60000);
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  if (days > 0) return `${days} д ${hours} год`;
  if (hours > 0) return `${hours} год ${minutes % 60} хв`;
  return `${minutes} хв`;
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
    const text = expired ? "Ліміт скинуто, чекаю нових даних" : `Скидання через ${duration(left)}`;
    item.append(element("div", "reset", text));
  }
  return item;
}

function render() {
  const now = new Date();
  const { snapshot, error } = state;

  notice.hidden = !error;
  notice.textContent = error ? ERRORS[error] : "";
  list.replaceChildren(...(snapshot?.limits ?? []).map((limit) => limitItem(limit, now)));

  if (snapshot) {
    const time = new Date(snapshot.fetched_at).toLocaleTimeString("uk", {
      hour: "2-digit",
      minute: "2-digit",
    });
    updated.textContent = error ? `Дані застаріли, отримано о ${time}` : `Оновлено о ${time}`;
  } else {
    updated.textContent = error ? "Даних ще немає" : "Завантаження…";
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

listen("state", (event) => show(event.payload)).then(async () => show(await invoke("get_state")));
setInterval(render, 30000);
