const el = (id) => document.getElementById(id);
const number = new Intl.NumberFormat("es-PA");
const timestamp = new Intl.DateTimeFormat("es-PA", {
  day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit",
  timeZone: "UTC", hourCycle: "h23",
});
const dayLabel = new Intl.DateTimeFormat("es-PA", {
  day: "numeric", month: "short", timeZone: "UTC",
});
const kinds = {
  "agent.session.started": "Inicio de sesión",
  "agent.session.completed": "Fin de sesión",
  "agent.usage.reported": "Consumo reportado",
  "agent.tool.completed": "Herramienta completada",
};
const metrics = {
  input_tokens: "tokens de entrada", output_tokens: "tokens de salida",
  cached_tokens: "tokens en caché", reasoning_tokens: "tokens de razonamiento",
  duration: "ms", cost: "USD", requests: "solicitudes", retry_count: "reintentos",
};

let token = location.hash.slice(1);
if (/^[a-f0-9]{64}$/.test(token)) {
  sessionStorage.setItem("observer-key", token);
  history.replaceState(null, "", location.pathname);
} else {
  token = sessionStorage.getItem("observer-key") || "";
}

let selection = null;
let sessions = [];
let sessionBefore = null;
let events = [];
let nextBefore = null;
let activeSequence = null;
let eventRequest;
let sessionRequest;
let eventTimer;
let sessionTimer;

function text(tag, value, className) {
  const node = document.createElement(tag);
  node.textContent = value;
  if (className) node.className = className;
  return node;
}

function stableAmount(value) {
  if (value === null || value === undefined) return "—";
  return number.format(/^\d+$/.test(value) ? BigInt(value) : Number(value));
}

function measure(record) {
  const value = record.measurement_value;
  const metric = record.event.measurement.metric;
  return value === null ? "—" : `${stableAmount(value)} ${metrics[metric] || record.event.measurement.unit}`;
}

function notice(message = "", error = false) {
  const status = el("status");
  status.hidden = !message;
  status.textContent = message;
  status.classList.toggle("error", error);
}

async function get(path, params, signal) {
  if (!token) throw new Error("Abre el enlace que muestra adk ui en la terminal.");
  const response = await fetch(`${path}?${params}`, {
    headers: { Authorization: `Bearer ${token}` }, signal,
  });
  if (response.status === 401) throw new Error("Abre el enlace de la sesión actual de adk ui.");
  if (response.status === 400) throw new Error("Revisa el tipo de evento o la fecha del filtro.");
  if (!response.ok) throw new Error("No se pudo leer el almacén. Pulsa Actualizar para reintentar.");
  return response.json();
}

function currentFilters() {
  return { q: el("query").value.trim(), kind: el("kind").value, day: el("day").value };
}

function renderSessions() {
  const list = el("session-list");
  const focused = document.activeElement?.dataset.sessionKey;
  el("all-sessions").classList.toggle("active", !selection);
  el("all-sessions").setAttribute("aria-pressed", String(!selection));
  list.replaceChildren();
  for (const item of sessions) {
    const selected = selection?.id === item.id && selection.adapter === item.adapter;
    const button = text("button", "", `session${selected ? " active" : ""}`);
    button.type = "button";
    button.dataset.sessionKey = JSON.stringify([item.id, item.adapter]);
    button.setAttribute("aria-pressed", String(selected));
    button.append(text("span", item.id, "session-name"),
      text("span", `${item.adapter} · ${number.format(item.events)} eventos`, "session-meta"));
    button.addEventListener("click", () => selectSession(item));
    list.append(button);
    if (focused === button.dataset.sessionKey) button.focus();
  }
  if (!sessions.length) {
    list.append(text("p", el("session-search").value ? "Sin sesiones coincidentes." : "Aún no hay sesiones.", "side-note"));
  }
  el("more-sessions").hidden = !sessionBefore;
}

async function loadSessions(append = false) {
  clearTimeout(sessionTimer);
  sessionRequest?.abort();
  const request = new AbortController();
  sessionRequest = request;
  const params = new URLSearchParams();
  const query = el("session-search").value.trim();
  if (query) params.set("q", query);
  if (append && sessionBefore) params.set("before", sessionBefore);
  el("more-sessions").disabled = true;
  try {
    const page = await get("/api/sessions", params, request.signal);
    if (request.signal.aborted) return;
    sessions = append ? [...sessions, ...page.sessions] : page.sessions;
    sessionBefore = page.next_before;
    renderSessions();
  } catch (error) {
    if (!request.signal.aborted) {
      sessions = [];
      sessionBefore = null;
      el("more-sessions").hidden = true;
      el("session-list").replaceChildren(text("p", "No se pudo cargar la lista de sesiones.", "side-note"));
    }
  } finally {
    if (sessionRequest === request) el("more-sessions").disabled = false;
  }
}

function selectSession(session) {
  selection = session;
  el("title").textContent = session?.id || "Actividad";
  el("breadcrumb").textContent = session ? `Observer / ${session.adapter}` : "Observer";
  closeDetail(false);
  renderSessions();
  loadEvents();
}

function renderChart(activity) {
  const chart = el("chart");
  const activeDay = el("day").value;
  const focusedDay = document.activeElement?.dataset.date;
  chart.replaceChildren();
  el("chart-empty").hidden = activity.length > 0;
  const max = Math.max(1, ...activity.map(({events: count}) => count));
  for (const day of activity) {
    const label = dayLabel.format(new Date(`${day.date}T00:00:00Z`));
    const description = `${label}, ${day.events} ${day.events === 1 ? "evento" : "eventos"}`;
    const button = text("button", "", "chart-day");
    button.type = "button";
    button.dataset.date = day.date;
    button.dataset.level = String(Math.ceil(day.events * 10 / max));
    button.title = description;
    button.setAttribute("aria-label", description);
    button.setAttribute("aria-pressed", String(activeDay === day.date));
    const bar = text("span", "", "chart-bar");
    bar.append(document.createElement("i"));
    button.append(bar, text("span", label));
    button.addEventListener("click", () => {
      el("day").value = el("day").value === day.date ? "" : day.date;
      loadEvents();
    });
    chart.append(button);
    if (focusedDay === day.date) button.focus();
  }
}

function updateKinds(available) {
  const select = el("kind");
  const selected = select.value;
  select.replaceChildren(new Option("Todos los tipos", ""));
  const options = new Set(available);
  if (selected) options.add(selected);
  for (const type of options) select.add(new Option(kinds[type] || type, type));
  select.value = selected;
}

function renderRows(total) {
  const body = el("events");
  body.replaceChildren();
  for (const record of events) {
    const event = record.event;
    const row = document.createElement("tr");
    row.dataset.sequence = String(record.sequence);
    const chosen = record.sequence === activeSequence;
    row.classList.toggle("selected", chosen);
    const name = document.createElement("td");
    const label = text("button", kinds[event.event_type] || event.event_type, "event-button");
    label.type = "button";
    label.setAttribute("aria-pressed", String(chosen));
    label.addEventListener("click", () => showDetails(record.sequence));
    name.append(label, text("span", event.event_id, "event-meta"));

    const source = text("td", event.session_id || "Sin sesión");
    source.append(text("span", event.source.adapter, "event-meta"));
    const time = new Date(event.timestamp);
    row.append(name, source, text("td", measure(record), "measure"),
      text("td", Number.isNaN(time.getTime()) ? event.timestamp : timestamp.format(time)));
    body.append(row);
  }
  el("result-count").textContent = `${number.format(events.length)} de ${number.format(total)}`;
  el("records").hidden = !events.length;
  el("empty").hidden = events.length > 0;
  const filtered = Boolean(selection || Object.values(currentFilters()).some(Boolean));
  el("empty-title").textContent = filtered ? "Sin coincidencias" : "Tu registro está vacío";
  el("empty-description").textContent = filtered
    ? "Ajusta los filtros o elige otra sesión."
    : "Para cargar un archivo JSONL, ejecuta adk observe --input archivo.jsonl y pulsa Actualizar.";
}

function showDetails(sequence, focus = true) {
  const index = events.findIndex((row) => row.sequence === sequence);
  if (index < 0) {
    closeDetail(false);
    return;
  }
  activeSequence = sequence;
  const record = events[index];
  const event = record.event;
  el("detail-title").textContent = kinds[event.event_type] || event.event_type;
  const properties = [
    ["ID", event.event_id], ["Tipo", event.event_type], ["Hora UTC o con zona", event.timestamp],
    ["Incorporación", event.received_at], ["Sesión", event.session_id], ["Proyecto", event.project_id],
    ["Adaptador", `${event.source.adapter} ${event.source.adapter_version}`],
    ["Medición", measure(record)], ["Procedencia", event.measurement.provenance],
    ["Método", event.measurement.method], ["Cobertura", event.measurement.coverage],
  ];
  const fields = el("detail-fields");
  fields.replaceChildren();
  for (const [name, value] of properties) {
    if (value !== undefined && value !== null) fields.append(text("dt", name), text("dd", value));
  }
  el("detail-prev").disabled = index === 0;
  el("detail-next").disabled = index === events.length - 1;
  el("details").hidden = false;
  el("record-layout").classList.add("has-detail");
  markActiveRow();
  if (focus) el("details").focus({ preventScroll: true });
}

function markActiveRow() {
  for (const row of el("events").rows) {
    const active = Number(row.dataset.sequence) === activeSequence;
    row.classList.toggle("selected", active);
    row.querySelector(".event-button").setAttribute("aria-pressed", String(active));
  }
}

function closeDetail(restoreFocus = true) {
  const previous = activeSequence;
  activeSequence = null;
  el("details").hidden = true;
  el("record-layout").classList.remove("has-detail");
  markActiveRow();
  if (restoreFocus && previous !== null) {
    el("events").querySelector(`[data-sequence="${previous}"] .event-button`)?.focus({ preventScroll: true });
  }
}

function stepDetail(offset) {
  const index = events.findIndex((row) => row.sequence === activeSequence);
  if (events[index + offset]) showDetails(events[index + offset].sequence, false);
}

async function loadEvents(append = false) {
  clearTimeout(eventTimer);
  eventRequest?.abort();
  const request = new AbortController();
  eventRequest = request;
  const current = currentFilters();
  const filters = new URLSearchParams({include_sessions: "false"});
  for (const [key, value] of Object.entries(current)) {
    if (value) filters.set(key, value);
  }
  if (selection) {
    filters.set("adapter", selection.adapter);
    filters.set("session", selection.id);
  }
  if (append && nextBefore) filters.set("before", nextBefore);
  el("clear").disabled = !Object.values(current).some(Boolean);
  el("refresh").disabled = true;
  el("load-more").disabled = true;
  el("register").setAttribute("aria-busy", "true");
  if (!append) notice("Cargando eventos…");
  try {
    const page = await get("/api/dashboard", filters, request.signal);
    if (request.signal.aborted) return;
    events = append ? [...events, ...page.events] : page.events;
    nextBefore = page.next_before;
    el("demo-label").hidden = !page.demo;
    el("event-total").textContent = number.format(page.totals.events);
    for (const direction of ["input", "output"]) {
      const total = page.totals[`${direction}_tokens`];
      el(`${direction}-total`).textContent = stableAmount(total);
      el(`${direction}-note`).textContent = total === null ? "Sin mediciones" : "Valores registrados";
    }
    updateKinds(page.kinds);
    renderChart(page.activity);
    renderRows(page.totals.events);
    if (activeSequence !== null) showDetails(activeSequence, false);
    el("pager").hidden = !nextBefore;
    notice();
  } catch (error) {
    if (!request.signal.aborted) {
      if (!append) {
        events = [];
        nextBefore = null;
        closeDetail(false);
        el("events").replaceChildren();
        el("records").hidden = true;
        el("empty").hidden = true;
        el("pager").hidden = true;
        el("result-count").textContent = "";
        for (const id of ["event-total", "input-total", "output-total"]) el(id).textContent = "—";
        renderChart([]);
      }
      notice(error.message, true);
    }
  } finally {
    if (eventRequest === request) {
      el("refresh").disabled = false;
      el("load-more").disabled = false;
      el("register").setAttribute("aria-busy", "false");
    }
  }
}

el("all-sessions").addEventListener("click", () => selectSession(null));
el("session-search").addEventListener("input", () => {
  sessionRequest?.abort();
  el("more-sessions").disabled = true;
  clearTimeout(sessionTimer);
  sessionTimer = setTimeout(loadSessions, 180);
});
el("query").addEventListener("input", () => {
  eventRequest?.abort();
  el("load-more").disabled = true;
  el("clear").disabled = !Object.values(currentFilters()).some(Boolean);
  clearTimeout(eventTimer);
  eventTimer = setTimeout(loadEvents, 180);
});
for (const id of ["kind", "day"]) el(id).addEventListener("change", () => loadEvents());
el("filters").addEventListener("submit", (event) => { event.preventDefault(); loadEvents(); });
el("clear").addEventListener("click", () => {
  for (const id of ["query", "kind", "day"]) el(id).value = "";
  el("query").focus();
  loadEvents();
});
el("refresh").addEventListener("click", () => { loadSessions(); loadEvents(); });
el("load-more").addEventListener("click", () => loadEvents(true));
el("more-sessions").addEventListener("click", () => loadSessions(true));
el("close-detail").addEventListener("click", () => closeDetail());
el("detail-prev").addEventListener("click", () => stepDetail(-1));
el("detail-next").addEventListener("click", () => stepDetail(1));
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && activeSequence !== null && el("details").contains(document.activeElement)) {
    closeDetail();
  }
});
loadSessions();
loadEvents();
