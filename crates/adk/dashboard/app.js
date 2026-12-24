const el = (id) => document.getElementById(id);
let number;
let timestamp;
let dayLabel;

function localeFormats() {
  number = new Intl.NumberFormat(intlLocale);
  timestamp = new Intl.DateTimeFormat(intlLocale, {
    day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit",
    timeZone: "UTC", hourCycle: "h23",
  });
  dayLabel = new Intl.DateTimeFormat(intlLocale, { day: "numeric", month: "short", timeZone: "UTC" });
}

localeFormats();
const kinds = {
  "agent.session.started": "Inicio de sesión",
  "agent.session.observed": "Sesión observada",
  "agent.session.completed": "Fin de sesión",
  "agent.session.failed": "Sesión fallida",
  "agent.session.interrupted": "Sesión interrumpida",
  "agent.usage.reported": "Consumo reportado",
  "agent.tool.completed": "Herramienta completada",
};
const metrics = {
  input_tokens: "Tokens de entrada", output_tokens: "Tokens de salida",
  cached_tokens: "Tokens en caché", reasoning_tokens: "Tokens de razonamiento",
  cache_creation_tokens: "Tokens de creación de caché", cache_read_tokens: "Tokens de lectura de caché",
  duration: "Duración", cost: "Coste", requests: "Solicitudes", retry_count: "Reintentos",
};
const pages = {
  overview: ["overview-page", "Resumen", ""],
  planning: ["planning-page", "Planificación", ""],
  tasks: ["tasks-page", "Tareas", ""],
  task: ["task-page", "Detalle de tarea", ""],
  development: ["development-page", "Desarrollo", ""],
  quality: ["quality-page", "Calidad", ""],
  improvements: ["improvements-page", "Mejoras", ""],
  sessions: ["sessions-page", "Sesiones", ""],
  session: ["session-page", "Sesión", ""],
  activity: ["register", "Actividad", ""],
  usage: ["usage-page", "Consumo", ""],
  agents: ["agents-page", "Agentes", ""],
  projects: ["projects-page", "Proyectos", ""],
  settings: ["settings-page", "Ajustes", ""],
  "not-found": ["error-page", "Página no encontrada", ""],
};
const pageIcons = {
  overview: "overview", planning: "calendar", tasks: "tasks", task: "tasks", development: "code",
  quality: "shield", improvements: "improve", sessions: "sessions", session: "sessions", activity: "activity",
  usage: "usage", agents: "agents", projects: "folder", settings: "settings", "not-found": "alert",
};
// Spanish addresses from earlier versions keep working: they are rewritten in place.
const legacyViews = {
  resumen: "overview", planificacion: "planning", tareas: "tasks", desarrollo: "development", calidad: "quality",
  mejoras: "improvements", sesiones: "sessions", actividad: "activity", consumo: "usage", agentes: "agents", ajustes: "settings", proyectos: "projects",
};
const legacyTabs = {
  resumen: "summary", ejecucion: "execution", evidencias: "evidence", consumo: "usage", historial: "history", actividad: "activity",
};
const errorPages = {
  "not-found": {
    code: "404", eyebrow: "Ruta desconocida", symbol: "search", title: "Página no encontrada",
    description: (path) => t("La dirección «#{path}» no corresponde a ninguna vista de Observer. Puede que el enlace esté incompleto o que la página haya cambiado de nombre.", { path }),
  },
  session: {
    code: "401", eyebrow: "Acceso", symbol: "shield", title: "Sesión no válida", hint: true,
    description: () => "Este enlace no incluye una clave válida o la sesión de Observer ya terminó.",
  },
  offline: {
    code: "503", eyebrow: "Conexión", symbol: "alert", title: "Sin conexión con Observer", hint: true, retry: true,
    description: () => "El servidor local no responde. En cuanto vuelva a estar disponible, la vista se recupera sola.",
  },
  failed: {
    code: "500", eyebrow: "Lectura de datos", symbol: "alert", title: "No se pudo leer el almacén", retry: true,
    description: () => "Observer encontró un error al consultar los datos. Vuelve a intentarlo en unos segundos.",
  },
};
const labels = { UNKNOWN: "Desconocido", COMPLETED: "Completada", FAILED: "Fallida", INTERRUPTED: "Interrumpida" };
const activityFilters = ["query", "kind", "day", "source", "outcome", "trace", "event-task"];
const telemetryViews = ["overview", "activity", "sessions", "session", "usage", "development", "agents"];
const savedViewFields = ["project", "period", "session-search", "session-order", "task-search", "task-phase", "task-layout"];

let token = location.hash.slice(1);
if (/^[a-f0-9]{64}$/.test(token)) {
  sessionStorage.setItem("observer-key", token);
  history.replaceState(null, "", location.pathname + location.search);
} else {
  token = sessionStorage.getItem("observer-key") || "";
}

let currentView;
let navigationKey;
let returnTarget;
let request;
let requestedRevision;
let revision;
let statusTimer;
let filterTimer;
let statusRequest;
let runtime;
let context;
let project = "";
let period = "";
let selection;
let usageSelection;
let usageActivity = [];
let overviewActivity;
let overviewSeries = "events";
let sessionDetail;
let taskDetail;
let paused = false;
let stale = false;
let failed = false;
let currentEvent;
let records = [];
let eventsNext;
let eventCursors = [];
let sessionsNext;
let sessionCursors = [];
let lastFilterFocus;

function text(tag, value, className) {
  const node = document.createElement(tag);
  node.textContent = value;
  if (className) node.className = className;
  return node;
}

const svgNamespace = "http://www.w3.org/2000/svg";

function icon(name, className) {
  const svg = document.createElementNS(svgNamespace, "svg");
  const use = document.createElementNS(svgNamespace, "use");
  use.setAttribute("href", "#i-" + name);
  svg.setAttribute("aria-hidden", "true");
  if (className) svg.setAttribute("class", className);
  svg.append(use);
  return svg;
}

function sectionHeading(title, symbol, description = "") {
  const heading = text("div", "", "section-heading");
  const labels = text("div", "");
  labels.append(text("h2", title));
  if (description) labels.append(text("p", description));
  if (symbol) heading.append(icon(symbol, "section-icon"));
  heading.append(labels);
  return heading;
}

function metricParts(label, value, note = "", symbol, tone = "accent") {
  const parts = [];
  if (symbol) {
    const badge = text("span", "", "metric-icon");
    badge.dataset.tone = tone;
    badge.setAttribute("aria-hidden", "true");
    badge.append(icon(symbol));
    parts.push(badge);
  }
  const body = text("span", "", "metric-body");
  const small = text("small", note);
  body.append(text("span", label, "metric-label"), text("strong", value), small);
  parts.push(body);
  return { parts, note: small };
}

// A smoothed line and a faint area for a short daily series. Fewer than two points draw nothing,
// because a single value has no trend to show.
function sparkline(target, values) {
  const host = el(target);
  host.replaceChildren();
  const series = values.map(Number).filter(Number.isFinite);
  if (series.length < 2) return;
  const low = Math.min(...series);
  const range = Math.max(...series) - low;
  const points = series.map((value, index) => [
    (index / (series.length - 1)) * 100,
    range ? 29 - ((value - low) / range) * 25 : 24,
  ]);
  let line = "M" + points[0].join(" ");
  for (let index = 1; index < points.length; index += 1) {
    const [x0, y0] = points[index - 1];
    const [x1, y1] = points[index];
    const middle = (x0 + x1) / 2;
    line += ` C${middle} ${y0} ${middle} ${y1} ${x1} ${y1}`;
  }
  const svg = document.createElementNS(svgNamespace, "svg");
  svg.setAttribute("viewBox", "0 0 100 32");
  svg.setAttribute("preserveAspectRatio", "none");
  for (const [className, shape] of [["spark-area", line + " L100 32 L0 32 Z"], ["spark-line", line]]) {
    const path = document.createElementNS(svgNamespace, "path");
    path.setAttribute("d", shape);
    path.setAttribute("class", className);
    path.setAttribute("vector-effect", "non-scaling-stroke");
    svg.append(path);
  }
  host.append(svg);
}

function button(label, action, className = "button") {
  const control = text("button", label, className);
  control.type = "button";
  control.addEventListener("click", action);
  return control;
}

function statusTag(label, tone = "neutral") {
  const tag = text("span", "", "status-tag");
  tag.dataset.tone = tone;
  const dot = text("i", "", "status-dot");
  dot.setAttribute("aria-hidden", "true");
  tag.append(dot, label);
  return tag;
}

function sessionStatus(status) {
  const tones = { COMPLETED: "positive", FAILED: "error", INTERRUPTED: "warning" };
  return statusTag(labels[status] || labels.UNKNOWN, tones[status]);
}

function stableAmount(value) {
  if (value === null || value === undefined) return "—";
  return number.format(/^\d+$/.test(value) ? BigInt(value) : Number(value));
}

function timeLabel(value) {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : timestamp.format(date);
}

function size(value) {
  return value === undefined ? "—" : new Intl.NumberFormat(intlLocale, {
    style: "unit", unit: "megabyte", maximumFractionDigits: 2,
  }).format(value / 1_048_576);
}

function measure(record) {
  const value = record.measurement_value;
  const metric = record.event.measurement.metric;
  if (value === null) return "—";
  if (metric === "duration") return stableAmount(value) + " ms";
  if (metric === "cost") return stableAmount(value) + " USD";
  return stableAmount(value) + " " + tr(metrics[metric] || record.event.measurement.unit).toLowerCase();
}

function notice(message = "", error = false, retry = error, { loading = false } = {}) {
  const status = el("status");
  status.hidden = !message;
  status.dataset.kind = error ? "error" : loading ? "loading" : "info";
  el("status-message").textContent = message;
  el("retry").hidden = !message || !retry;
  status.classList.toggle("error", error);
}

function readProblem(message, retry = true, kind = "failed") {
  return Object.assign(new Error(message), { retry, kind });
}

async function response(endpoint, options, signal) {
  if (!token) throw readProblem("Abre el enlace que muestra adk ui en la terminal.", false, "session");
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(options)) {
    if (value !== "" && value !== undefined && value !== null) params.set(key, value);
  }
  let result;
  try {
    result = await fetch("/api/v1/" + endpoint + (params.size ? "?" + params : ""), {
      headers: { Authorization: "Bearer " + token }, signal,
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw readProblem("Se perdió la conexión con Observer. Comprueba que adk ui siga abierto.", true, "offline");
  }
  if (result.status === 401) throw readProblem("Abre el enlace de la sesión actual de adk ui.", false, "session");
  if (result.status === 400) throw readProblem("Revisa el periodo o los filtros de la selección.", false, "filters");
  if (!result.ok) throw readProblem("Observer no pudo completar la lectura.");
  return result;
}

async function get(endpoint, options, signal) {
  return (await response(endpoint, options, signal)).json();
}

let headingIds = 0;

// A table is named by the heading of the section that holds it, or by `label`
// when it stands outside one, so screen readers announce what each table lists.
function nameTable(table, container, label) {
  if (label) {
    table.setAttribute("aria-label", label);
    return;
  }
  const heading = container.closest("section")?.querySelector("h2");
  if (!heading) return;
  if (!heading.id) heading.id = "table-heading-" + (headingIds += 1);
  table.setAttribute("aria-labelledby", heading.id);
}

function table(target, columns, rows, emptyMessage, { numeric = [], label } = {}) {
  const container = el(target);
  if (!rows.length) {
    const empty = text("div", "", "empty-state");
    const mark = text("span", "", "empty-mark");
    mark.append(icon("search"));
    empty.append(mark, text("p", emptyMessage));
    container.replaceChildren(empty);
    return;
  }
  const wrapper = document.createElement("div");
  wrapper.className = "table-scroll";
  const table = document.createElement("table");
  nameTable(table, container, label);
  const header = table.createTHead().insertRow();
  for (const [index, column] of columns.entries()) {
    const cell = text("th", column);
    cell.scope = "col";
    if (numeric.includes(index)) cell.className = "numeric";
    header.append(cell);
  }
  const body = table.createTBody();
  for (const cells of rows) {
    const row = body.insertRow();
    for (const [index, value] of cells.entries()) {
      const cell = row.insertCell();
      if (numeric.includes(index)) cell.className = "numeric";
      cell.append(value);
    }
  }
  wrapper.append(table);
  container.replaceChildren(wrapper);
}

function sessionTable(target, rows, { duration = false } = {}) {
  const tagged = showsProjectTags();
  const columns = ["Identificador", ...(tagged ? ["Proyecto"] : []), "Adaptador", "Eventos", "Estado",
    ...(duration ? ["Duración"] : []), "Última señal UTC"];
  table(target, columns,
    rows.map((item) => {
      const open = button(item.id, () => openSession(item), "session-button session-id mono");
      open.dataset.sessionId = item.id;
      open.dataset.adapter = item.adapter;
      return [open, ...(tagged ? [projectTag(item.project)] : []), item.adapter, number.format(item.events), sessionStatus(item.status),
        ...(duration ? [text("span", durationLabel(item.first_signal, item.last_signal), "nowrap")] : []),
        text("span", timeLabel(item.last_signal), "mono nowrap")];
    }), "Sin sesiones observadas para esta selección.", { numeric: [tagged ? 3 : 2], icon: "sessions" });
}

function renderSessionSummary(sessions) {
  const sources = context?.sources || [];
  const totalSessions = sources.reduce((sum, item) => sum + item.sessions, 0);
  const totalEvents = sources.reduce((sum, item) => sum + item.events, 0);
  const completed = sessions.filter((item) => item.status === "COMPLETED").length;
  const spans = sessions.map((item) => new Date(item.last_signal) - new Date(item.first_signal)).filter(Number.isFinite);
  const average = spans.length ? spans.reduce((sum, value) => sum + value, 0) / spans.length : null;
  el("sessions-summary").replaceChildren(
    projectMetric("Sesiones", number.format(totalSessions || sessions.length), "En el almacén", { symbol: "sessions" }),
    projectMetric("Completadas", sessions.length ? Math.round((completed / sessions.length) * 100) + " %" : "—",
      t("{count} de {total} en esta página", { count: number.format(completed), total: number.format(sessions.length) }), { tone: "positive", symbol: "check" }),
    projectMetric("Eventos", number.format(totalEvents), "De todas las sesiones", { href: "#activity", symbol: "activity" }),
    projectMetric("Duración media", average === null ? "—" : durationLabel(0, average), "Primera a última señal", { symbol: "calendar" }),
  );
}

function renderSessions(page) {
  sessionsNext = page.next_before;
  sessionTable("session-list", page.sessions, { duration: true });
  renderSessionSummary(page.sessions);
  el("session-clear").hidden = !el("session-search").value.trim();
  el("session-page-number").textContent = t("Página {n}", { n: sessionCursors.length + 1 });
  el("session-pager").hidden = !sessionsNext && !sessionCursors.length;
  el("previous-sessions").disabled = !sessionCursors.length;
  el("more-sessions").disabled = !sessionsNext;
}

function renderSession(page, analysis) {
  const session = page.session;
  el("session-state").replaceChildren(...(session ? [sessionStatus(session.status)] : []));
  el("session-hero").replaceChildren();
  if (session) {
    const identity = text("div", "", "session-hero-identity");
    identity.append(text("span", session.adapter, "phase-chip"), text("h2", session.id, "mono"));
    const span = text("div", "", "session-span");
    span.append(
      text("span", timeLabel(session.first_signal), "mono"),
      text("span", "", "session-span-line"),
      text("span", timeLabel(session.last_signal), "mono"),
      text("strong", durationLabel(session.first_signal, session.last_signal), "session-span-total"),
    );
    const stats = text("div", "", "session-stats");
    // Cache and reasoning are subsets of the token totals: shown only when the source reported them.
    const subsets = ["cached_tokens", "reasoning_tokens"].filter((metric) => page.totals.usage[metric])
      .map((metric) => [metrics[metric], stableAmount(page.totals.usage[metric].value)]);
    for (const [label, value, tone] of [
      ["Eventos", number.format(session.events)],
      ["Eventos con error", number.format(page.totals.errors), page.totals.errors ? "error" : ""],
      ["Tokens de entrada", stableAmount(page.totals.input_tokens)],
      ["Tokens de salida", stableAmount(page.totals.output_tokens)],
      ...subsets,
    ]) {
      const stat = text("div", "", "session-stat");
      if (tone) stat.dataset.tone = tone;
      stat.append(text("span", label), text("strong", value, "numeric"));
      stats.append(stat);
    }
    el("session-hero").append(identity, span, stats);
  }
  const properties = session ? [
    ["Identificador", session.id], ["Adaptador", session.adapter],
    ["Proyecto", session.project || "Sin proyecto"],
    ["Estado", labels[session.status] || labels.UNKNOWN],
    ["Primera señal UTC", timeLabel(session.first_signal)], ["Última señal UTC", timeLabel(session.last_signal)],
    ["Tipos de evento", page.kinds.map((kind) => tr(kinds[kind] || kind)).join(", ") || "—"],
  ] : [["Estado", "Esta sesión no está en el almacén del proyecto seleccionado."]];
  el("session-info").replaceChildren(...properties.flatMap(([key, value]) => [
    text("dt", key), text("dd", value, value === session?.id ? "mono" : ""),
  ]));
  renderSessionEvents(session, session ? page.events.slice(0, 8) : []);
  renderSessionAnalysis(session && analysis?.session ? analysis : null);
}

const healthStates = {
  clear: ["Sin salvedades", "positive"],
  qualified: ["Con salvedades", "warning"],
  attention: ["Requiere atención", "error"],
};

// What each health finding means, in words; `limit` is the number of events an analysis reads.
const findingTexts = {
  failed: () => "La sesión terminó con un fallo.",
  errors: (n) => tn(n, "{n} evento con error.", "{n} eventos con error."),
  decreases: (n) => tn(n, "{n} lectura de contador contradice su serie y queda fuera.",
    "{n} lecturas de contador contradicen su serie y quedan fuera."),
  ambiguous: (n) => tn(n, "{n} lectura simultánea a otra: su reparto es ambiguo.",
    "{n} lecturas simultáneas a otras: su reparto es ambiguo."),
  interrupted: () => "La sesión se interrumpió.",
  resets: (n) => tn(n, "{n} reinicio de contador: el consumo previo al reinicio es desconocido.",
    "{n} reinicios de contador: el consumo previo a cada reinicio es desconocido."),
  missing_baselines: (n) => tn(n, "{n} serie sin línea base: lo anterior a su primera lectura es desconocido.",
    "{n} series sin línea base: lo anterior a su primera lectura es desconocido."),
  excluded_readings: (n) => tn(n, "{n} lectura de consumo no suma al total.", "{n} lecturas de consumo no suman al total."),
  partial_coverage: (n) => tn(n, "{n} lectura con cobertura parcial.", "{n} lecturas con cobertura parcial."),
  model_unreported: (n) => tn(n, "{n} lectura de consumo no indica el modelo.", "{n} lecturas de consumo no indican el modelo."),
  lifecycle_unknown: () => "La fuente no informa de cómo terminó la sesión.",
  truncated: (n, limit) => tn(n, "{n} evento sin analizar: se leyeron los {limit} más antiguos.",
    "{n} eventos sin analizar: se leyeron los {limit} más antiguos.", { limit: number.format(limit) }),
};

// A length of time in milliseconds: milliseconds and seconds below a minute, then minutes, hours or days.
function elapsedLabel(milliseconds) {
  if (milliseconds === null || milliseconds === undefined) return "—";
  if (milliseconds < 1000) return new Intl.NumberFormat(intlLocale, { style: "unit", unit: "millisecond", unitDisplay: "short" }).format(milliseconds);
  if (milliseconds < 60000) {
    return new Intl.NumberFormat(intlLocale, { style: "unit", unit: "second", unitDisplay: "short", maximumFractionDigits: 1 })
      .format(milliseconds / 1000);
  }
  return durationLabel(0, milliseconds);
}

// Time, resources and health of the open session, as /api/v1/sessions/analysis reports them.
function renderSessionAnalysis(analysis) {
  el("session-analysis-panel").hidden = !analysis;
  if (!analysis) return;
  const { time, resources, health } = analysis;
  const [stateLabel, tone] = healthStates[health.state] || healthStates.qualified;
  el("session-health").replaceChildren(statusTag(stateLabel, tone));

  const durations = time.durations.filter((item) => item.counted);
  const facts = [
    ["Intervalo observado", elapsedLabel(time.span_milliseconds), "De la primera a la última señal; no es tiempo de trabajo."],
    ["Instantes con señal", number.format(time.signal_instants)],
    ["Informes de consumo", time.usage_instants
      ? t("{n} entre {from} y {to}", { n: number.format(time.usage_instants), from: timeLabel(time.first_usage), to: timeLabel(time.last_usage) })
      : "Ninguno"],
    ["Tiempo activo", "Desconocido", "La fuente no informa de cuándo empiezan y terminan los turnos o las herramientas."],
    ["Duraciones medidas", durations.length
      ? durations.map((item) => t("{kind}: {total} en {n} eventos, la mayor {longest}", {
        kind: tr(kinds[item.kind] || item.kind), total: elapsedLabel(item.total_milliseconds),
        n: number.format(item.counted), longest: elapsedLabel(item.longest_milliseconds),
      })).join(" · ")
      : "Ninguna informada"],
  ];
  el("analysis-time").replaceChildren(...facts.flatMap(([key, value, note]) => {
    const detail = text("dd", value);
    if (note) detail.append(text("small", note, "analysis-note"));
    return [text("dt", key), detail];
  }));
  table("analysis-gaps", ["Silencio desde UTC", "Hasta UTC", "Duración"], time.longest_gaps.map((gap) => [
    text("span", timeLabel(gap.from), "mono nowrap"), text("span", timeLabel(gap.to), "mono nowrap"),
    text("span", elapsedLabel(gap.milliseconds), "nowrap"),
  ]), "Sin silencios entre señales.", { numeric: [2], label: "Silencios más largos entre señales" });

  const shown = Object.keys(metrics).filter((metric) => resources.totals[metric]);
  const amount = (usage) => {
    if (!usage) return text("span", "—");
    const cell = text("span", stableAmount(usage.value), "nowrap");
    if (usage.partial) cell.append(" ", statusTag("Parcial", "warning"));
    return cell;
  };
  const rows = resources.models.map((entry) => [
    text("span", entry.model ?? "Sin modelo informado", entry.model ? "mono" : ""),
    ...shown.map((metric) => amount(entry.usage[metric])),
  ]);
  if (rows.length > 1) rows.push([text("strong", "Total"), ...shown.map((metric) => amount(resources.totals[metric]))]);
  table("analysis-resources", ["Modelo", ...shown.map((metric) => metrics[metric])], rows,
    "Sin consumo informado en esta sesión.", { numeric: shown.map((_, index) => index + 1), label: "Consumo por modelo" });

  const findings = health.findings.map((finding) => {
    const item = text("li", findingTexts[finding.code]?.(finding.count, analysis.limit) ?? finding.code);
    item.dataset.code = finding.code;
    return item;
  });
  el("analysis-findings").replaceChildren(...(findings.length ? findings
    : [text("li", "Los eventos de la sesión no muestran errores, contadores incompletos ni datos sin atribuir.")]));
}

// The latest events of the session, each one opening the timeline filtered to it.
function renderSessionEvents(session, recent) {
  el("session-events-panel").hidden = !session;
  if (!session) return;
  el("session-events-link").href = "#" + sessionPath(session, "activity");
  table("session-events", ["Evento", "Medición", "Hora UTC"], recent.map((record) => {
    const event = record.event;
    const open = button(kinds[event.event_type] || event.event_type,
      () => jumpToActivity({ session, query: event.event_id }), "event-button");
    open.dataset.eventId = event.event_id;
    const identity = text("span", "", "record-identity");
    const meta = text("span", "#" + record.sequence + " · " + event.event_id, "event-meta");
    meta.translate = false;
    identity.append(open, meta);
    if (event.attributes.status === "error") identity.dataset.error = "true";
    return [identity, text("span", measure(record), "measure"), text("span", timeLabel(event.timestamp), "mono nowrap")];
  }), "Sin eventos observados para esta sesión.", { numeric: [1] });
}

function renderChart(points, id, open, unit) {
  const chart = el(id);
  const scale = el(id + "-scale");
  const focusedDay = document.activeElement?.dataset.date;
  const peak = points.reduce((highest, point) => {
    const count = BigInt(point.value);
    return count > highest ? count : highest;
  }, 0n);
  const rawStep = (peak + 3n) / 4n || 1n;
  const scaleUnit = 10n ** BigInt(rawStep.toString().length - 1);
  const step = [1n, 2n, 5n, 10n].map((factor) => factor * scaleUnit).find((tick) => tick >= rawStep);
  const max = step * 4n;
  chart.dataset.points = String(points.length);
  chart.replaceChildren();
  scale.replaceChildren();
  el(id + "-empty").hidden = points.length > 0;
  if (points.length) {
    for (const tick of [max, step * 3n, step * 2n, step, 0n]) {
      const label = text("span", stableAmount(tick));
      scale.append(label);
    }
  }
  for (const day of points) {
    const label = dayLabel.format(new Date(day.date + "T00:00:00Z"));
    const description = label + ", " + stableAmount(day.value) + " " + tr(unit) + (day.partial ? ", " + tr("cobertura parcial") : "");
    const control = button("", () => open(day.date), "chart-day");
    control.dataset.date = day.date;
    control.dataset.partial = String(Boolean(day.partial));
    control.title = description;
    control.setAttribute("aria-label", description);
    const bar = text("span", "", "chart-bar");
    const meter = document.createElement("meter");
    meter.max = Number(max) || 1;
    meter.value = Number(day.value);
    meter.setAttribute("aria-hidden", "true");
    bar.append(meter);
    const tooltip = text("span", day.partial ? t("{value} · parcial", { value: stableAmount(day.value) }) : stableAmount(day.value), "chart-value");
    tooltip.setAttribute("aria-hidden", "true");
    control.append(bar, text("span", label), tooltip);
    chart.append(control);
    if (focusedDay === day.date) control.focus({ preventScroll: true });
  }
}

function metricNote(usage) {
  if (!usage) return "Sin mediciones";
  if (usage.value === null) return "Sin total verificable";
  return usage.partial ? "Cobertura parcial" : "";
}

function renderOverview(page, latest) {
  const totals = page.totals;
  el("event-total").textContent = number.format(totals.events);
  el("errors-total").textContent = number.format(totals.errors);
  el("errors-link").dataset.hasErrors = String(totals.errors > 0);
  for (const direction of ["input", "output"]) {
    const usage = totals.usage[direction + "_tokens"];
    el(direction + "-total").textContent = stableAmount(usage?.value);
    el(direction + "-note").textContent = metricNote(usage);
    el(direction + "-note").dataset.coverage = usage?.partial ? "partial" : "";
  }
  el("storage-total").textContent = size(context?.bytes_used);
  el("storage-limit").textContent = context?.byte_limit ? t("SQLite · límite {size}", { size: size(context.byte_limit) }) : "SQLite local";
  overviewActivity = { events: page.activity, usage: page.usage_activity };
  sparkline("events-spark", page.activity.map((day) => day.events));
  sparkline("input-spark", dailyUsagePoints(page.usage_activity, "input_tokens").map((day) => day.value));
  sparkline("output-spark", dailyUsagePoints(page.usage_activity, "output_tokens").map((day) => day.value));
  // The API has no daily error series. A zero total is zero on every day; any other total has no trend to draw.
  sparkline("errors-spark", totals.errors === 0 ? page.activity.map(() => 0) : []);
  el("errors-spark").dataset.tone = totals.errors ? "error" : "neutral";
  renderOverviewChart();
  sessionTable("recent-sessions", latest.sessions.slice(0, 6));
  const sources = (context?.sources || []).slice(0, 5);
  const list = el("overview-sources");
  list.replaceChildren();
  for (const item of sources) {
    const entry = document.createElement("li");
    const link = document.createElement("a");
    link.href = "#activity";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      jumpToActivity({ source: item.id });
    });
    const identity = document.createElement("span");
    identity.append(text("strong", item.id), text("small", timeLabel(item.last_signal) + " UTC"));
    link.append(identity, text("span", number.format(item.events), "numeric"));
    entry.append(link);
    list.append(entry);
  }
  if (!sources.length) list.append(text("li", "Sin adaptadores observados.", "plain-empty"));
}

function dailyUsagePoints(days, series) {
  return days.filter((day) => day[series] !== null).map((day) => ({
    date: day.date, value: day[series], partial: day.partial,
  }));
}

function renderOverviewChart() {
  if (!overviewActivity) return;
  const events = overviewSeries === "events";
  const points = events ? overviewActivity.events.map((day) => ({ date: day.date, value: day.events }))
    : dailyUsagePoints(overviewActivity.usage, overviewSeries);
  el("chart").dataset.series = overviewSeries;
  el("chart-empty-message").textContent = events ? "Sin eventos para el periodo seleccionado."
    : "Sin incrementos observables para esta serie.";
  renderChart(points, "chart", (day) => jumpToActivity({ day, query: events ? "" : overviewSeries }),
    events ? "eventos" : "tokens");
}

function renderUsage(page) {
  usageActivity = page.usage_activity;
  renderUsageChart();
  renderSourceUsage(page.usage_by_source);
  const summary = ["input_tokens", "output_tokens", "cached_tokens", "reasoning_tokens"].map((metric) => {
    const measurement = page.totals.usage[metric];
    const card = measurement
      ? button("", () => jumpToActivity({ session: usageSelection, query: metric }), "metric")
      : text("div", "", "metric");
    const symbols = { input_tokens: "input", output_tokens: "output", cached_tokens: "cache", reasoning_tokens: "reasoning" };
    const tones = { input_tokens: "positive", output_tokens: "accent", cached_tokens: "neutral", reasoning_tokens: "neutral" };
    const { parts, note } = metricParts(metrics[metric], stableAmount(measurement?.value), metricNote(measurement),
      symbols[metric], tones[metric]);
    if (measurement?.partial) note.dataset.coverage = "partial";
    card.append(...parts);
    return card;
  });
  el("usage-metrics").replaceChildren(...summary);
  const rows = Object.keys(metrics).filter((metric) => page.totals.usage[metric]).map((metric) => {
    const usage = page.totals.usage[metric];
    const open = button(metrics[metric], () => jumpToActivity({
      session: usageSelection, query: metric,
    }), "event-button");
    const provenance = [
      ["Medido", usage.measured], ["Reportado", usage.reported],
      ["Estimado", usage.estimated], ["Inferido", usage.inferred],
    ].filter(([, count]) => count).map(([label, count]) => tr(label) + " (" + number.format(count) + ")").join(" · ");
    return [
      open, text("span", stableAmount(usage.value), "mono nowrap"), provenance || "Desconocida",
      statusTag(usage.partial ? "Parcial" : "Completa en las observaciones", usage.partial ? "warning" : "positive"),
      number.format(usage.excluded),
    ];
  });
  table("usage-table", ["Medición", "Total observado", "Procedencia", "Cobertura", "Muestras excluidas"],
    rows, "No hay mediciones de consumo para esta selección.", { numeric: [1, 4], icon: "usage" });
}

function renderSourceUsage(sources) {
  const entries = sources.map((source) => ({
    ...source, value: source.input_tokens === null && source.output_tokens === null ? null
      : BigInt(source.input_tokens || 0) + BigInt(source.output_tokens || 0),
  })).sort((a, b) => a.value === b.value ? a.adapter.localeCompare(b.adapter)
    : (a.value ?? -1n) > (b.value ?? -1n) ? -1 : 1);
  const list = text("ul", "", "source-usage-list");
  const maximum = entries[0]?.value;
  const grand = entries.reduce((sum, item) => sum + (item.value ?? 0n), 0n);
  for (const item of entries.slice(0, 12)) {
    const row = document.createElement("li");
    const top = text("div", "", "source-usage-label");
    const link = button(item.adapter, () => jumpToActivity({ session: usageSelection, source: item.adapter }), "event-button");
    const amount = text("span", "", "source-usage-amount");
    amount.append(text("strong", stableAmount(item.value), "numeric"));
    if (item.value !== null && grand > 0n) amount.append(text("span", Math.round(Number(item.value * 1000n / grand) / 10) + " %", "source-usage-share"));
    top.append(link, amount);
    row.append(top);
    if (item.value !== null) {
      const meter = document.createElement("meter");
      meter.max = Number(maximum) || 1;
      meter.value = Number(item.value);
      meter.setAttribute("aria-label", t("Tokens observados por {adapter}", { adapter: item.adapter }));
      row.append(meter);
      const split = text("div", "", "usage-split");
      for (const [key, label] of [["input_tokens", "Entrada"], ["output_tokens", "Salida"]]) {
        const part = text("span", "", "usage-split-item");
        part.dataset.series = key;
        const dot = text("i", "", "usage-split-dot");
        dot.setAttribute("aria-hidden", "true");
        part.append(dot, label + " ", text("strong", stableAmount(item[key]), "numeric"));
        split.append(part);
      }
      row.append(split);
    }
    if (item.partial || item.input_tokens === null || item.output_tokens === null) {
      row.append(text("small", "Cobertura parcial"));
    }
    list.append(row);
  }
  const panel = el("source-usage");
  panel.replaceChildren(entries.length ? list : text("p", "Sin mediciones atribuidas a adaptadores.", "plain-empty"));
  if (entries.length > 12) panel.append(text("p", "12 adaptadores con mayor consumo observado.", "plain-empty"));
}

function renderUsageChart() {
  const series = el("usage-series").value;
  const points = dailyUsagePoints(usageActivity, series);
  el("usage-chart").dataset.series = series;
  renderChart(points, "usage-chart", (day) => jumpToActivity({ session: usageSelection, day, query: series }), "tokens");
}

function renderAgents() {
  const sources = context?.sources || [];
  el("agent-count").textContent = number.format(sources.length) + (context?.sources_truncated ? "+" : "");
  if (!sources.length) {
    const empty = text("div", "", "empty-state");
    empty.append(text("p", "Todavía no hay telemetría de adaptadores en este almacén."));
    el("agents-table").replaceChildren(empty);
  } else {
    const peak = Math.max(1, ...sources.map((item) => item.events));
    const grid = text("div", "", "agent-cards");
    for (const item of sources) {
      const card = text("article", "", "agent-card");
      const top = text("div", "", "agent-card-top");
      const badge = text("span", "", "metric-icon");
      badge.dataset.tone = "accent";
      badge.append(icon("agents"));
      const name = text("div", "", "agent-card-name");
      name.append(text("h3", item.id), text("span", t("Última señal {time}", { time: timeLabel(item.last_signal) }), "mono"));
      top.append(badge, name, statusTag("Histórica"));
      const stats = text("dl", "", "agent-stats");
      for (const [label, value] of [["Versiones", item.observed_versions], ["Sesiones", item.sessions], ["Eventos", item.events]]) {
        const stat = text("div", "");
        stat.append(text("dt", label), text("dd", number.format(value), "numeric"));
        stats.append(stat);
      }
      const share = text("span", "", "session-load");
      const fill = text("span", "", "session-load-fill");
      fill.style.setProperty("--w", (item.events / peak) * 100 + "%");
      share.append(fill);
      const actions = text("div", "", "agent-card-actions");
      actions.append(
        button("Ver eventos", () => jumpToActivity({ source: item.id }), "button"),
      );
      card.append(top, stats, share, actions);
      grid.append(card);
    }
    el("agents-table").replaceChildren(grid);
  }
  if (context?.sources_truncated) notice("Se muestran los 100 adaptadores incorporados más recientemente.");
}

function renderSettings() {
  const about = [
    ["Versión", runtime?.version],
    ["Plataforma", [runtime?.platform, runtime?.architecture].filter(Boolean).join(" · ")],
    ["Fuente de datos", runtime?.demo === true ? "Demostración aislada" : runtime ? "Almacén local" : null],
    ["Base de datos", "SQLite"],
    ["Espacio usado", size(context?.bytes_used)],
    ["Límite del almacén", size(context?.byte_limit)],
    ["Zona horaria de los datos", "UTC"],
  ];
  el("runtime-info").replaceChildren(...about.flatMap(([key, value]) => [text("dt", key), text("dd", value || "—")]));
  const start = el("start-project");
  const chosen = localStorage.getItem("observer-start-project") || "@last";
  start.replaceChildren(new Option("Último usado", "@last"), new Option("Todos los proyectos", "@all"),
    ...knownProjects().map((id) => new Option(id, id)));
  if (![...start.options].some((option) => option.value === chosen)) start.add(new Option(chosen, chosen));
  start.value = chosen;
  const { pinned, hidden } = projectPreferences();
  const count = knownProjects().length;
  el("settings-projects-note").textContent = tn(count, "{n} proyecto", "{n} proyectos", { n: number.format(count) })
    + " · " + t("{pinned} fijados, {hidden} ocultos", { pinned: number.format(pinned.length), hidden: number.format(hidden.length) });
}

function applyMotion(value) {
  const chosen = ["full", "reduced"].includes(value) ? value : "system";
  el("motion").value = chosen;
  if (chosen === "system") delete document.documentElement.dataset.motion;
  else document.documentElement.dataset.motion = chosen;
}

// A new browser session starts from the project and period chosen in Settings.
function applyStartDefaults() {
  const startProject = localStorage.getItem("observer-start-project") || "@last";
  const linked = startProject === "@last" ? localStorage.getItem("observer-last-project") || ""
    : startProject === "@all" ? "" : startProject;
  if (linked === "" || /^[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}$/.test(linked)) fieldValue("project", linked);
  const startPeriod = localStorage.getItem("observer-start-period") ?? "@last";
  const range = startPeriod === "@last" ? localStorage.getItem("observer-last-period") || "" : startPeriod;
  if (["", "7", "30"].includes(range)) fieldValue("period", range);
}

function confirmReset(control) {
  const label = control.textContent;
  control.textContent = "Restablecido";
  control.disabled = true;
  setTimeout(() => {
    control.textContent = label;
    control.disabled = false;
  }, 1600);
}

function populateSelect(select, items) {
  const selected = select.value;
  const initial = select.options[0].textContent;
  select.replaceChildren(new Option(initial, ""));
  const options = new Map(items);
  if (selected && !options.has(selected)) options.set(selected, selected);
  for (const [value, label] of options) select.add(new Option(label, value));
  select.value = selected;
}

function renderContext(data) {
  context = data;
  populateSelect(el("project"), data.projects.map((id) => [id, id]));
  populateSelect(el("source"), data.sources.map((source) => [source.id, source.id]));
  renderProjectSwitcher();
  if (!projectCatalog) readProject().then(renderProjectSwitcher, () => {});
  el("project").title = data.projects_truncated ? "Se muestran hasta 100 proyectos con telemetría" : "Proyecto";
}

function markActiveRow() {
  for (const row of el("events").rows) {
    const active = row.dataset.sequence === String(currentEvent);
    row.classList.toggle("selected", active);
    row.querySelector(".event-button").setAttribute("aria-pressed", String(active));
  }
}

function closeDetail(restoreFocus = true) {
  const previous = currentEvent;
  currentEvent = undefined;
  el("details").hidden = true;
  el("record-layout").classList.remove("has-detail");
  markActiveRow();
  if (restoreFocus && previous !== undefined) {
    el("events").querySelector('[data-sequence="' + previous + '"] .event-button')?.focus();
  }
}

function showDetails(sequence, focus = true) {
  const index = records.findIndex((row) => row.sequence === sequence);
  if (index < 0) return closeDetail(false);
  currentEvent = sequence;
  const record = records[index];
  const event = record.event;
  el("detail-title").textContent = kinds[event.event_type] || event.event_type;
  el("detail-status").textContent = "";
  const groups = [
    ["Identidad", [
      ["Event ID", event.event_id], ["Secuencia", sequence], ["Esquema", event.schema_version],
      ["Tipo", event.event_type], ["Estado", event.attributes.status],
    ]],
    ["Origen", [
      ["Hora de origen", event.timestamp], ["Hora de recepción", event.received_at],
      ["Adaptador", event.source.adapter], ["Versión", event.source.adapter_version],
      ["Proveedor", event.attributes.provider], ["Modelo", event.attributes.model],
    ]],
    ["Vínculos", [
      ["Sesión", event.session_id], ["Proyecto", event.project_id], ["Agente", event.agent_id],
      ["Tarea", event.task_id], ["Trace ID", event.trace_id], ["Span ID", event.span_id],
      ["Span padre", event.parent_span_id],
    ]],
    ["Medición", [
      ["Valor", measure(record)], ["Unidad", event.measurement.unit],
      ["Procedencia", event.measurement.provenance], ["Método", event.measurement.method],
      ["Cobertura", event.measurement.coverage], ["Semántica", event.measurement.semantics],
      ["Serie", event.measurement.counter_id],
    ]],
  ];
  const sections = document.createDocumentFragment();
  for (const [title, properties] of groups) {
    const rows = properties.filter(([, value]) => value !== undefined && value !== null);
    if (!rows.length) continue;
    const section = text("section", "", "detail-group");
    const list = document.createElement("dl");
    for (const [name, value] of rows) list.append(text("dt", name), text("dd", value));
    section.append(text("h4", title), list);
    sections.append(section);
  }
  el("detail-fields").replaceChildren(sections);
  el("detail-prev").disabled = index === 0;
  el("detail-next").disabled = index === records.length - 1;
  el("detail-position").textContent = t("{count} de {total}", { count: index + 1, total: records.length });
  el("open-trace").hidden = !event.trace_id;
  el("details").hidden = false;
  el("record-layout").classList.add("has-detail");
  markActiveRow();
  if (focus) el("details").focus();
}

function stepDetail(offset) {
  const index = records.findIndex((row) => row.sequence === currentEvent);
  if (records[index + offset]) showDetails(records[index + offset].sequence, false);
}

function renderRows(page) {
  const focused = document.activeElement?.closest("[data-sequence]")?.dataset.sequence;
  records = page.events;
  eventsNext = page.next_before;
  const body = el("events");
  body.replaceChildren();
  for (const record of records) {
    const event = record.event;
    const row = body.insertRow();
    row.dataset.sequence = String(record.sequence);
    const name = row.insertCell();
    const label = button(kinds[event.event_type] || event.event_type, () => showDetails(record.sequence), "event-button");
    label.setAttribute("aria-pressed", "false");
    const identity = text("span", "", "record-identity");
    identity.append(label, text("span", "#" + record.sequence + " · " + event.event_id, "event-meta"));
    if (event.attributes.status === "error") row.dataset.error = "true";
    name.append(identity);
    const source = row.insertCell();
    source.append(event.session_id || "Sin sesión", text("span", event.source.adapter, "event-meta"));
    if (showsProjectTags() && event.project_id) source.append(projectTag(event.project_id));
    const measurement = row.insertCell();
    measurement.append(text("span", measure(record), "measure"));
    if (record.measurement_value !== null) measurement.append(text("span", event.measurement.provenance, "event-meta"));
    row.insertCell().append(text("span", timeLabel(event.timestamp), "mono nowrap"));
    if (focused === row.dataset.sequence) label.focus({ preventScroll: true });
  }
  el("result-count").textContent = tn(page.totals.events, "{n} evento", "{n} eventos", { n: number.format(page.totals.events) })
    + " · " + t("Página {n}", { n: eventCursors.length + 1 });
  el("records").hidden = !records.length;
  el("records").parentElement.hidden = !records.length;
  el("empty").hidden = records.length > 0;
  const filtered = Boolean(selection || activityFilters.some((id) => el(id).value));
  el("empty-title").textContent = filtered ? "Sin coincidencias" : "Sin eventos en esta selección";
  el("empty-description").textContent = filtered || period || project
    ? "Ajusta el periodo o los filtros para ampliar la selección."
    : "Importa un archivo con adk observe --input archivo.jsonl y aparecerá aquí automáticamente.";
  el("empty-reset").hidden = !(filtered || period || project);
  el("previous-events").disabled = !eventCursors.length;
  el("load-more").disabled = !eventsNext;
  if (currentEvent !== undefined) showDetails(currentEvent, false);
}

function dayFromPeriod() {
  if (!period) return "";
  const date = new Date();
  date.setUTCDate(date.getUTCDate() - Number(period) + 1);
  return date.toISOString().slice(0, 10);
}

function timelineOptions(view) {
  const scopes = { activity: selection, usage: usageSelection, session: sessionDetail };
  const scopedSession = scopes[view];
  const options = { include_sessions: false, project, from: view === "session" ? "" : dayFromPeriod() };
  if (scopedSession) Object.assign(options, { adapter: scopedSession.adapter, session: scopedSession.id });
  if (view === "task") Object.assign(options, { task: taskDetail?.id, project: "", from: "" });
  if (view === "activity") Object.assign(options, {
    q: el("query").value.trim(), kind: el("kind").value, day: el("day").value, source: el("source").value,
    trace: el("trace").value.trim(),
    task: el("event-task").value.trim(),
    errors_only: el("outcome").value === "error", before: eventCursors.at(-1),
  });
  return options;
}

function updateHeading() {
  const [, title, subtitle] = pages[currentView];
  const scopedSession = sessionDetail;
  el("title").textContent = title;
  el("page-icon").firstElementChild.setAttribute("href", "#i-" + (pageIcons[currentView] || "overview"));
  el("subtitle").textContent = scopedSession ? t("Sesión {id}", { id: scopedSession.id }) + " · " + scopedSession.adapter : subtitle;
  el("all-sessions").hidden = !selection;
  el("session-actions").hidden = !scopedSession;
  for (const [view, id] of [
    ["session", "session-summary"], ["activity", "session-timeline"], ["usage", "session-consumption"],
  ]) {
    if (scopedSession && currentView === view) el(id).setAttribute("aria-current", "page");
    else el(id).removeAttribute("aria-current");
  }
}

function fieldValue(id, value = "") {
  const control = el(id);
  if (typeof value !== "string") value = "";
  if (value && ["project", "task-phase", "source", "kind"].includes(id)
      && ![...control.options].some((option) => option.value === value)) {
    control.add(new Option(value, value));
  }
  control.value = value;
}

function restoreViewFields() {
  let fields;
  const fresh = sessionStorage.getItem("observer-view") === null;
  try {
    fields = JSON.parse(sessionStorage.getItem("observer-view") || "{}");
  } catch {
    fields = {};
  }
  for (const id of savedViewFields) {
    if (typeof fields?.[id] === "string") fieldValue(id, fields[id]);
  }
  if (fresh) applyStartDefaults();
  project = el("project").value;
  period = el("period").value;
}

function saveViewFields() {
  const fields = Object.fromEntries(savedViewFields.map((id) => [id, el(id).value]));
  sessionStorage.setItem("observer-view", JSON.stringify(fields));
}

function activityFieldValues() {
  return Object.fromEntries(activityFilters.map((id) => [id, el(id).value.trim()]));
}

function activityNavigationKey() {
  return location.hash + "|" + JSON.stringify(history.state?.observerActivity || null);
}

function saveActivity() {
  if (currentView !== "activity") return;
  history.replaceState({
    ...history.state, observerActivity: { fields: activityFieldValues(), cursors: eventCursors },
  }, "");
  navigationKey = activityNavigationKey();
}

function restoreActivity() {
  const previous = history.state?.observerActivity;
  for (const id of activityFilters) fieldValue(id, previous?.fields?.[id]);
  eventCursors = Array.isArray(previous?.cursors)
    ? previous.cursors.filter((item) => Number.isSafeInteger(item) && item > 0) : [];
  updateActivityFilters();
}

function updateActivityFilters() {
  const titles = {
    query: "Búsqueda", kind: "Tipo", day: "Fecha", source: "Adaptador",
    outcome: "Estado", trace: "Traza", "event-task": "Tarea",
  };
  const chips = el("active-event-filters");
  chips.replaceChildren();
  const fields = Object.entries(activityFieldValues()).filter(([, value]) => value);
  el("trace-filter").hidden = !el("trace").value;
  el("task-filter").hidden = !el("event-task").value;
  el("clear").disabled = fields.length === 0;
  chips.hidden = fields.length === 0;
  for (const [id, value] of fields) {
    const control = el(id);
    const label = control.selectedOptions?.[0]?.textContent || value;
    const chip = button("", () => {
      fieldValue(id);
      applyActivityFilters();
      (chips.querySelector("button") || el("query")).focus();
    }, "filter-chip");
    const dismiss = text("span", "×");
    dismiss.setAttribute("aria-hidden", "true");
    chip.setAttribute("aria-label", t("Quitar filtro {name}: {value}", { name: tr(titles[id]), value: tr(label) }));
    chip.append(text("span", tr(titles[id]) + " · " + tr(label)), dismiss);
    chips.append(chip);
  }
}

function focusReturnedItem() {
  const target = returnTarget;
  returnTarget = undefined;
  if (!target || ![el("title"), document.body].includes(document.activeElement)) return;
  const links = target.task ? el("task-list").querySelectorAll("[data-task-id]")
    : el("session-list").querySelectorAll("[data-session-id]");
  const item = [...links].find((link) => target.task ? link.dataset.taskId === target.task
    : link.dataset.sessionId === target.session && link.dataset.adapter === target.adapter);
  (item || el(target.task ? "task-search" : "session-search")).focus();
}

function route() {
  const target = location.hash.slice(1);
  const [view, adapter, id, tab, extra] = target.split("/");
  if (view === "tasks" && adapter && !tab && !extra && (!id || Object.hasOwn(workTabs, id))) {
    try {
      const task = decodeURIComponent(adapter);
      if (/^[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}$/.test(task)) return { view: "task", task: { id: task, tab: id || "summary" } };
    } catch {
      return { view: "tasks" };
    }
  }
  if (view === "sessions" && adapter && id && !extra && (!tab || ["activity", "usage"].includes(tab))) {
    try {
      const identity = { adapter: decodeURIComponent(adapter), id: decodeURIComponent(id) };
      if (Object.values(identity).every((value) => /^[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}$/.test(value))) {
        return { view: tab || "session", identity };
      }
    } catch {
      return { view: "sessions" };
    }
  }
  if (!target) return { view: "overview" };
  if (Object.hasOwn(pages, target) && !["session", "task", "not-found"].includes(target)) return { view: target };
  return { view: "not-found" };
}

function upgradeLegacyRoute() {
  const parts = location.hash.slice(1).split("/");
  const view = legacyViews[parts[0]];
  if (!view) return;
  parts[0] = view;
  const tab = view === "tasks" ? 2 : view === "sessions" ? 3 : 0;
  if (tab && parts[tab]) parts[tab] = legacyTabs[parts[tab]] || parts[tab];
  history.replaceState(history.state, "", "#" + parts.join("/"));
}

let failureShown = false;

function showErrorPage(kind) {
  const page = errorPages[kind] || errorPages.failed;
  el("error-code").textContent = page.code;
  el("error-eyebrow").textContent = page.eyebrow;
  el("error-links").hidden = kind !== "not-found";
  el("error-symbol").firstElementChild.setAttribute("href", "#i-" + page.symbol);
  el("error-title").textContent = page.title;
  el("error-description").textContent = page.description(decodeURIComponent(location.hash.slice(1)));
  el("error-hint").hidden = !page.hint;
  el("error-retry").hidden = !page.retry;
  el("error-home").hidden = kind !== "not-found";
  el("error-search").hidden = kind !== "not-found";
  el("error-page").dataset.kind = kind;
}

function showFailure(kind) {
  if (currentView === "not-found") return;
  failureShown = true;
  showErrorPage(kind);
  el(pages[currentView][0]).hidden = true;
  el("error-page").hidden = false;
  notice();
}

function clearFailure() {
  if (!failureShown) return;
  failureShown = false;
  el("error-page").hidden = currentView !== "not-found";
  el(pages[currentView][0]).hidden = false;
}

function navigate() {
  if (location.hash === "#main") return;
  upgradeLegacyRoute();
  const { view: next, identity, task } = route();
  const key = activityNavigationKey();
  if (key === navigationKey) return;
  navigationKey = key;
  const initial = !currentView;
  returnTarget = next === "tasks" && taskDetail ? { task: taskDetail.id }
    : next === "sessions" && sessionDetail ? { session: sessionDetail.id, adapter: sessionDetail.adapter } : undefined;
  sessionDetail = identity;
  taskDetail = task;
  if (next === "activity") {
    selection = identity;
    restoreActivity();
  }
  if (next === "usage") usageSelection = identity;
  currentView = next;
  failureShown = false;
  if (next === "not-found") showErrorPage("not-found");
  for (const [view, [panel]] of Object.entries(pages)) {
    el(panel).hidden = view !== next;
    const link = el("navigation").querySelector('[href="#' + view + '"]');
    if (!link) continue;
    if (view === (identity ? "sessions" : task ? "tasks" : next)) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  closeDetail(false);
  updateHeading();
  el("period-control").hidden = !["overview", "activity", "usage", "development"].includes(currentView);
  el("project-gate").hidden = true;
  for (const node of document.querySelectorAll(".is-gated")) node.classList.remove("is-gated");
  document.title = tr(pages[next][1]) + " · Agentic Discipline";
  setMobileMenu(false);
  if (!initial) {
    window.scrollTo(0, 0);
    el("title").focus({ preventScroll: true });
  }
  refreshView();
}

// `scope` names the project the destination reads; leave it out to keep the current one.
// A task reads its events across projects, so its links pass an empty scope.
function jumpToActivity({ session, query = "", kind = "", day = "", source = "", errors = false, trace = "", task = "", scope } = {}) {
  const destination = session ? sessionPath(session, "activity") : "activity";
  const fields = { query, kind, day, source, outcome: errors ? "error" : "", trace: trace || "", "event-task": task || "" };
  const activity = { fields, cursors: [] };
  const rescoped = scope !== undefined && scope !== project;
  if (rescoped) {
    project = scope;
    fieldValue("project", scope);
    localStorage.setItem("observer-last-project", project);
    renderProjectSwitcher();
    sessionCursors = [];
    eventCursors = [];
  }
  if (!rescoped && location.hash === "#" + destination && JSON.stringify(history.state?.observerActivity) === JSON.stringify(activity)) {
    refreshView();
    return;
  }
  const address = rescoped ? projectAddress(project).split("#")[0] : location.pathname + location.search;
  history.pushState({ observerActivity: activity }, "", address + "#" + destination);
  navigate();
}

function openSession(session) {
  location.hash = sessionPath(session);
}

function sessionPath(session, tab) {
  return "sessions/" + encodeURIComponent(session.adapter) + "/" + encodeURIComponent(session.id)
    + (tab ? "/" + tab : "");
}

let announcedConnection = "pending|";

// Screen readers hear when the link to Observer drops or comes back and when the
// view falls behind the store. The first successful read is not announced.
function announceConnection(state, label) {
  const key = state + "|" + label;
  const previous = announcedConnection;
  if (key === previous) return;
  announcedConnection = key;
  let message = "";
  if (state === "offline") message = "Se perdió la conexión con Observer. Los datos visibles corresponden a la última lectura.";
  else if (state === "ready") message = previous.startsWith("offline|") ? "Conexión restablecida. La vista está al día." : "";
  else if (state === "stale") message = label;
  if (message) el("announcer").textContent = message;
}

function connection(state, label) {
  announceConnection(state, label);
  el("connection").dataset.state = state;
  el("connection-label").textContent = label;
  el("live").dataset.state = state;
  el("live-label").textContent = { ready: "En vivo", offline: "Sin conexión", pending: "Conectando" }[state]
    || (paused && currentView === "activity" ? "En pausa" : "Novedades");
}

let shownEntry;

function liveSnapshot(panel) {
  const values = new Map();
  panel.querySelectorAll(".metric").forEach((tile, index) => {
    const value = tile.querySelector("strong");
    if (value) values.set(index + ":" + (tile.querySelector(".metric-label")?.textContent || ""), value.textContent);
  });
  const rows = new Set([...panel.querySelectorAll("[data-sequence]")].map((row) => row.dataset.sequence));
  return { values, rows };
}

function markLiveChanges(panel, previous) {
  panel.querySelectorAll(".metric").forEach((tile, index) => {
    const value = tile.querySelector("strong");
    const before = previous.values.get(index + ":" + (tile.querySelector(".metric-label")?.textContent || ""));
    if (value && before !== undefined && before !== value.textContent) replay(value, "value-updated", 700);
  });
  if (!previous.rows.size) return;
  for (const row of panel.querySelectorAll("[data-sequence]")) {
    if (!previous.rows.has(row.dataset.sequence)) replay(row, "row-new", 2400);
  }
}

function replay(node, className, duration) {
  node.classList.remove(className);
  void node.offsetWidth;
  node.classList.add(className);
  setTimeout(() => node.classList.remove(className), duration);
}

function switchTheme(next, origin) {
  const apply = () => {
    savePreference("theme", next);
    applyTheme(next);
  };
  if (!document.startViewTransition || reducedMotion()) {
    apply();
    return;
  }
  const box = origin.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const radius = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  const transition = document.startViewTransition(apply);
  transition.ready.then(() => {
    document.documentElement.animate({
      clipPath: ["circle(0px at " + x + "px " + y + "px)", "circle(" + radius + "px at " + x + "px " + y + "px)"],
    }, { duration: 560, easing: "cubic-bezier(.2, .8, .2, 1)", pseudoElement: "::view-transition-new(root)" });
  }).catch(() => {});
}

function freshness() {
  el("newest").hidden = !paused && !eventCursors.length && !stale;
  el("newest").textContent = stale ? "Hay eventos nuevos · Ir al inicio" : "Ir al evento más reciente";
  if (failed) connection("offline", "Lectura interrumpida");
  else if (stale) connection("stale", "Hay eventos nuevos");
  else if (paused && currentView === "activity") connection("stale", "Vista en pausa");
  else if (runtime) connection("ready", "Almacén accesible");
}

async function refreshView({ quiet = false, loadRuntime = false, relabel = false } = {}) {
  clearTimeout(filterTimer);
  filterTimer = undefined;
  request?.abort();
  const controller = new AbortController();
  request = controller;
  const signal = controller.signal;
  const view = currentView;
  requestedRevision = revision;
  const panel = el(pages[view][0]);
  panel.setAttribute("aria-busy", "true");
  if (!quiet) notice(panel.dataset.loaded ? "Actualizando la vista…" : "Consultando el almacén…", false, false, { loading: true });
  try {
    if (loadRuntime || !runtime) {
      const status = await get("status", {}, signal);
      if (signal.aborted) return;
      renderRuntime(status);
      requestedRevision = revision;
    }
    const contextPromise = !context || context.project !== project || context.revision !== requestedRevision
      ? get("context", { project }, signal) : Promise.resolve(null);
    const taskTelemetry = view === "task" && ["execution", "usage"].includes(taskDetail?.tab);
    const timeline = taskTelemetry || ["overview", "activity", "usage", "session", "development"].includes(view)
      ? get("dashboard", timelineOptions(view), signal) : Promise.resolve(null);
    const sessions = ["overview", "sessions", "development"].includes(view)
      ? get("sessions", {
        project, q: view === "sessions" ? el("session-search").value.trim() : "",
        before: view === "sessions" ? sessionCursors.at(-1) : undefined,
        order: view === "sessions" ? el("session-order").value : undefined,
      }, signal) : Promise.resolve(null);
    const portfolio = ["overview", "planning", "tasks", "task", "quality", "improvements", "projects"].includes(view)
      ? readProject() : Promise.resolve(null);
    const analysis = view === "session" && sessionDetail
      ? get("sessions/analysis", { adapter: sessionDetail.adapter, session: sessionDetail.id, project }, signal)
      : Promise.resolve(null);
    const [nextContext, page, latest, catalog, sessionAnalysis] = await Promise.all([
      contextPromise, timeline, sessions, portfolio, analysis]);
    if (signal.aborted) return;
    if (nextContext) renderContext({ ...nextContext, project, revision: requestedRevision });

    notice();
    const previous = quiet && !relabel ? liveSnapshot(panel) : null;
    const gated = planViews.includes(view) && !planInScope();
    setProjectGate(panel, gated);
    if (view === "overview") {
      const projects = !project && !planInScope() ? await readPortfolio(signal) : null;
      if (signal.aborted) return;
      renderOverview(page, latest);
      if (planInScope()) renderProjectSummary(catalog);
      else renderPortfolio(projects);
    }
    // A plan view outside its project shows the project picker instead.
    if (!gated) {
      if (view === "planning") renderPlanning(catalog);
      if (view === "tasks") renderTaskBoard(catalog);
      if (view === "task") renderWorkItem(catalog, taskDetail, page);
      if (view === "quality") renderQuality(catalog);
      if (view === "improvements") renderImprovements(catalog);
    }
    if (view === "projects") {
      const stats = await readProjectStats(knownProjects().slice(0, 50), signal);
      if (signal.aborted) return;
      renderProjectsPage(stats);
    }
    if (view === "development") renderDevelopment(page, latest);
    if (view === "sessions") renderSessions(latest);
    if (view === "session") renderSession(page, sessionAnalysis);
    if (view === "activity") {
      populateSelect(el("kind"), page.kinds.map((kind) => [kind, kinds[kind] || kind]));
      renderRows(page);
    }
    if (view === "usage") renderUsage(page);
    if (view === "agents") renderAgents();
    if (view === "settings") renderSettings();
    clearFailure();
    if (previous) markLiveChanges(panel, previous);
    else if (!relabel && location.hash !== shownEntry) replay(panel, "view-enter", 900);
    shownEntry = location.hash;
    focusReturnedItem();
    if (lastFilterFocus && document.activeElement === document.body) el(lastFilterFocus).focus();
    lastFilterFocus = undefined;
    stale = requestedRevision !== revision;
    failed = false;
    el("freshness").textContent = t("Actualizado {time}", { time: new Intl.DateTimeFormat(intlLocale, {
      hour: "2-digit", minute: "2-digit", second: "2-digit", timeZone: "UTC", hourCycle: "h23",
    }).format(new Date()) });
  } catch (error) {
    if (!signal.aborted) {
      failed = true;
      if (!panel.dataset.loaded && error.kind !== "filters") showFailure(error.kind);
      else notice(tr(error.message) + (panel.dataset.loaded ? " " + tr("Los datos visibles corresponden a la última lectura.") : ""), true, error.retry !== false);
    }
  } finally {
    if (request === controller || view !== currentView) panel.setAttribute("aria-busy", "false");
    if (request === controller) {
      if (!failed) panel.dataset.loaded = "true";
      request = undefined;
      freshness();
    }
  }
}

function renderRuntime(status) {
  runtime = status;
  revision = status.revision;
  el("version").textContent = "v" + status.version;
}

function scheduleStatus() {
  clearTimeout(statusTimer);
  if (!document.hidden && token) statusTimer = setTimeout(pollStatus, failed ? 8_000 : 2_000);
}

async function pollStatus() {
  if (document.hidden || !token || statusRequest) return;
  if (request || filterTimer) return scheduleStatus();
  const controller = new AbortController();
  statusRequest = controller;
  try {
    renderRuntime(await get("status", {}, controller.signal));
    if (requestedRevision !== revision || failed) {
      if ((currentView === "activity" && (paused || eventCursors.length || currentEvent !== undefined))
        || (currentView === "sessions" && sessionCursors.length)) {
        if (requestedRevision !== revision) {
          stale = true;
          failed = false;
          notice("Hay eventos nuevos. Vuelve a la primera página para verlos.");
        }
      } else {
        await refreshView({ quiet: true });
      }
    }
  } catch (error) {
    if (!controller.signal.aborted) {
      failed = true;
      if (failureShown || !el(pages[currentView][0]).dataset.loaded) showFailure(error.kind);
      else notice(error.message, true, error.retry !== false);
    }
  } finally {
    statusRequest = undefined;
    freshness();
    scheduleStatus();
  }
}

const theme = window.matchMedia("(prefers-color-scheme: dark)");
function applyTheme(value) {
  const chosen = ["light", "dark", "system"].includes(value) ? value : "system";
  const actual = chosen === "system" ? (theme.matches ? "dark" : "light") : chosen;
  document.documentElement.dataset.theme = actual;
  el("theme").value = chosen;
  el("theme-toggle").setAttribute("aria-label", actual === "dark" ? "Activar tema claro" : "Activar tema oscuro");
}

function savePreference(name, value) {
  localStorage.setItem("observer-" + name, value);
}

function setCollapsed(collapsed) {
  document.querySelector(".workspace").dataset.collapsed = String(collapsed);
  const control = el("collapse");
  const label = collapsed ? "Expandir navegación" : "Contraer navegación";
  control.setAttribute("aria-expanded", String(!collapsed));
  control.setAttribute("aria-label", label);
  control.title = label;
  el("navigation-mode").value = collapsed ? "collapsed" : "expanded";
}

function setMobileMenu(open) {
  document.querySelector(".workspace").dataset.menuOpen = String(open);
  el("mobile-menu").setAttribute("aria-expanded", String(open));
  const label = open ? "Cerrar menú" : "Menú";
  el("mobile-menu").setAttribute("aria-label", label);
}

let commandOpener;
let commandRequest;
let commandError = false;
const commandDialog = el("command-dialog");

function commandText(value) {
  return value.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

function renderCommands() {
  const query = commandText(el("command-input").value.trim());
  const target = el("command-results");
  const active = target.contains(document.activeElement) ? document.activeElement.dataset.destination : undefined;
  const routes = [...el("navigation").querySelectorAll("a")].map((link) => ({
    label: link.getAttribute("aria-label"), destination: link.hash, type: "Página",
  }));
  const tasks = query ? (projectCatalog?.tasks || []).map((task) => ({
    label: task.objective, keywords: task.id, destination: "#tasks/" + encodeURIComponent(task.id), type: task.id,
  })) : [];
  const matches = [...routes, ...tasks].filter((item) => !query
    || commandText([item.label, item.keywords || ""].join(" ")).includes(query)).slice(0, 12);
  target.replaceChildren();
  for (const item of matches) {
    const control = button("", () => {
      const samePage = item.destination === location.hash;
      commandDialog.close(samePage ? "cancel" : "navigate");
      if (!samePage) location.hash = item.destination;
    }, "command-result");
    control.dataset.destination = item.destination;
    control.append(
      text("span", item.label, "command-label"), text("span", item.type, "command-type"),
    );
    target.append(control);
    if (active === item.destination) control.focus();
  }
  const message = commandError && query ? "Las tareas no están disponibles. Puedes buscar páginas."
    : commandRequest && query ? "Cargando tareas…"
    : matches.length ? tn(matches.length, "{n} resultado", "{n} resultados")
    : "Sin resultados. Prueba con otro nombre o ID.";
  if (!matches.length || commandError && query) target.append(text("p", message, "plain-empty"));
  el("command-status").textContent = message;
  if (active && !target.contains(document.activeElement)) el("command-input").focus();
}

function openCommand() {
  if (commandDialog.open) return;
  commandOpener = document.activeElement;
  el("command-input").value = "";
  commandError = false;
  commandDialog.showModal();
  if (!projectCatalog && token) {
    const pending = readProject();
    commandRequest = pending;
    pending.catch(() => {
      if (commandRequest === pending) commandError = true;
    }).finally(() => {
      if (commandRequest !== pending) return;
      commandRequest = undefined;
      if (commandDialog.open) renderCommands();
    });
  }
  renderCommands();
  el("command-input").focus();
}

el("open-command").addEventListener("click", openCommand);
el("close-command").addEventListener("click", () => commandDialog.close("cancel"));
el("command-input").addEventListener("input", renderCommands);
commandDialog.addEventListener("close", () => {
  commandRequest = undefined;
  if (commandDialog.returnValue !== "navigate" && commandOpener?.isConnected
      && !commandOpener.closest("[hidden]")) commandOpener.focus({ preventScroll: true });
});
commandDialog.addEventListener("cancel", () => { commandDialog.returnValue = "cancel"; });
commandDialog.addEventListener("click", (event) => {
  if (event.target !== commandDialog) return;
  const { left, right, top, bottom } = commandDialog.getBoundingClientRect();
  if (event.clientX < left || event.clientX > right || event.clientY < top || event.clientY > bottom) {
    commandDialog.close("cancel");
  }
});
commandDialog.addEventListener("keydown", (event) => {
  const results = [...el("command-results").querySelectorAll("button")];
  if (!results.length) return;
  const index = results.indexOf(document.activeElement);
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const next = event.key === "ArrowDown" ? index + 1 : (index < 0 ? results.length - 1 : index - 1);
    (results[next] || el("command-input")).focus();
  } else if (event.key === "Enter" && event.target === el("command-input") && !event.isComposing) {
    event.preventDefault();
    results[0].click();
  }
});

el("mobile-menu").addEventListener("click", () => {
  const open = el("mobile-menu").getAttribute("aria-expanded") === "false";
  setMobileMenu(open);
  const menu = el("navigation");
  if (open) (menu.querySelector('[aria-current="page"]') || menu.querySelector("a"))?.focus();
});

el("command-hint").textContent = /^Mac/.test(navigator.platform) ? "⌘ K" : "Ctrl K";
restoreViewFields();
{
  const linked = new URLSearchParams(location.search).get("project");
  if (linked !== null && (linked === "" || /^[a-zA-Z0-9][a-zA-Z0-9._:-]{0,127}$/.test(linked))) {
    fieldValue("project", linked);
    project = linked;
    saveViewFields();
  } else {
    history.replaceState(history.state, "", projectAddress(project));
  }
}
renderProjectSwitcher();
wireProjectSwitcher();
for (const id of savedViewFields) {
  el(id).addEventListener(el(id).tagName === "SELECT" ? "change" : "input", saveViewFields);
}

applyTheme(localStorage.getItem("observer-theme"));
setCollapsed(localStorage.getItem("observer-navigation") === "collapsed");
el("density").value = localStorage.getItem("observer-density") === "compact" ? "compact" : "comfortable";
document.documentElement.dataset.density = el("density").value;
el("theme").addEventListener("change", () => {
  savePreference("theme", el("theme").value);
  applyTheme(el("theme").value);
});
theme.addEventListener("change", () => applyTheme(el("theme").value));
el("theme-toggle").addEventListener("click", () => {
  switchTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark", el("theme-toggle"));
});
el("density").addEventListener("change", () => {
  savePreference("density", el("density").value);
  document.documentElement.dataset.density = el("density").value;
});
// The Settings index scrolls to a section and marks the one being read.
function wireSettingsNav() {
  const buttons = [...el("settings-nav").querySelectorAll("button")];
  const mark = (id) => {
    const nav = el("settings-nav");
    for (const control of buttons) {
      const active = control.dataset.section === id;
      control.setAttribute("aria-current", String(active));
      // On narrow screens the index is a scrolling row: keep the active tab in it.
      if (active && nav.scrollWidth > nav.clientWidth) {
        nav.scrollLeft = control.offsetLeft - (nav.clientWidth - control.offsetWidth) / 2;
      }
    }
  };
  for (const control of buttons) {
    control.addEventListener("click", () => {
      el(control.dataset.section).scrollIntoView({ behavior: reducedMotion() ? "auto" : "smooth", block: "start" });
      mark(control.dataset.section);
    });
  }
  const spy = new IntersectionObserver((entries) => {
    const visible = entries.filter((entry) => entry.isIntersecting)
      .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
    if (visible) mark(visible.target.id);
  }, { rootMargin: "-110px 0px -55% 0px" });
  for (const control of buttons) spy.observe(el(control.dataset.section));
}

wireSettingsNav();
applyMotion(localStorage.getItem("observer-motion"));
el("motion").addEventListener("change", () => {
  savePreference("motion", el("motion").value);
  applyMotion(el("motion").value);
});
el("navigation-mode").addEventListener("change", () => {
  setCollapsed(el("navigation-mode").value === "collapsed");
  savePreference("navigation", el("navigation-mode").value);
});
el("start-project").addEventListener("change", () => savePreference("start-project", el("start-project").value));
el("start-period").value = localStorage.getItem("observer-start-period") ?? "@last";
el("start-period").addEventListener("change", () => savePreference("start-period", el("start-period").value));
el("reset-projects").addEventListener("click", () => {
  localStorage.removeItem("observer-projects");
  renderProjectSwitcher();
  renderSettings();
  confirmReset(el("reset-projects"));
});
el("reset-preferences").addEventListener("click", () => {
  if (!confirm(tr("¿Restablecer todas las preferencias de este navegador? El tema, el idioma, los proyectos y las vistas guardadas vuelven a su valor inicial."))) return;
  for (const key of Object.keys(localStorage)) if (key.startsWith("observer-")) localStorage.removeItem(key);
  sessionStorage.removeItem("observer-view");
  location.replace(location.pathname + location.hash);
});
el("collapse").addEventListener("click", () => {
  const collapse = el("collapse").getAttribute("aria-expanded") === "true";
  setCollapsed(collapse);
  savePreference("navigation", collapse ? "collapsed" : "expanded");
});

// The project is part of the address, so a shared link opens the same project.
function projectAddress(value) {
  const url = new URL(location.href);
  url.searchParams.delete("r");
  if (value) url.searchParams.set("project", value);
  else url.searchParams.delete("project");
  return url.pathname + url.search + url.hash;
}

el("project").addEventListener("change", () => {
  project = el("project").value;
  localStorage.setItem("observer-last-project", project);
  renderProjectSwitcher();
  if ((new URLSearchParams(location.search).get("project") || "") !== project) {
    history.pushState(history.state, "", projectAddress(project));
  }
  el("source").value = "";
  updateHeading();
  sessionCursors = [];
  eventCursors = [];
  closeDetail(false);
  if (currentView === "activity") {
    saveActivity();
    updateActivityFilters();
  }
  refreshView();
});
el("period").addEventListener("change", () => {
  period = el("period").value;
  localStorage.setItem("observer-last-period", period);
  eventCursors = [];
  closeDetail(false);
  if (currentView === "activity") saveActivity();
  refreshView();
});
el("retry").addEventListener("click", async () => {
  const view = currentView;
  await refreshView({ loadRuntime: true });
  if (view === currentView && document.activeElement === document.body) {
    (el("retry").hidden ? el("title") : el("retry")).focus({ preventScroll: true });
  }
});
el("error-retry").addEventListener("click", () => refreshView({ loadRuntime: true }));
el("error-search").addEventListener("click", () => el("open-command").click());
el("skip-link").addEventListener("click", (event) => {
  event.preventDefault();
  el("main").focus();
});
el("events-link").addEventListener("click", (event) => {
  event.preventDefault();
  jumpToActivity();
});
for (const link of document.querySelectorAll(".usage-link")) {
  link.addEventListener("click", () => { el("usage-series").value = link.dataset.series; });
}
el("errors-link").addEventListener("click", (event) => {
  event.preventDefault();
  jumpToActivity({ errors: true });
});
el("usage-back").addEventListener("click", (event) => {
  event.preventDefault();
  jumpToActivity({ session: usageSelection });
});
el("usage-series").addEventListener("change", renderUsageChart);
for (const control of el("overview-series").querySelectorAll("button")) {
  control.addEventListener("click", () => {
    overviewSeries = control.value;
    for (const option of control.parentElement.querySelectorAll("button")) {
      option.setAttribute("aria-pressed", String(option === control));
    }
    renderOverviewChart();
  });
}
el("session-summary").addEventListener("click", () => {
  if (sessionDetail) openSession(sessionDetail);
});
el("session-timeline").addEventListener("click", () => {
  if (sessionDetail && currentView !== "activity") jumpToActivity({ session: sessionDetail });
});
el("session-consumption").addEventListener("click", () => {
  if (sessionDetail) location.hash = sessionPath(sessionDetail, "usage");
});
el("all-sessions").addEventListener("click", () => {
  const fields = activityFieldValues();
  jumpToActivity({ ...fields, errors: fields.outcome === "error", task: fields["event-task"] });
});

function applyActivityFilters() {
  eventCursors = [];
  closeDetail(false);
  saveActivity();
  updateActivityFilters();
  refreshView();
}
function debounce(action) {
  clearTimeout(filterTimer);
  filterTimer = setTimeout(action, 180);
}
el("query").addEventListener("input", () => {
  eventCursors = [];
  saveActivity();
  updateActivityFilters();
  debounce(applyActivityFilters);
});
for (const id of activityFilters.slice(1)) el(id).addEventListener("change", applyActivityFilters);
el("filters").addEventListener("submit", (event) => {
  event.preventDefault();
  applyActivityFilters();
});
el("clear").addEventListener("click", () => {
  for (const id of activityFilters) fieldValue(id);
  el("query").focus();
  applyActivityFilters();
});
el("empty-reset").addEventListener("click", () => {
  project = "";
  period = "";
  fieldValue("project");
  fieldValue("period");
  saveViewFields();
  jumpToActivity();
});
el("session-clear").addEventListener("click", () => {
  fieldValue("session-search");
  el("session-search").focus();
  sessionCursors = [];
  saveViewFields();
  refreshView();
});
el("session-search").addEventListener("input", () => debounce(() => {
  sessionCursors = [];
  refreshView();
}));
el("session-order").addEventListener("change", () => {
  sessionCursors = [];
  refreshView();
});
for (const [previous, next, cursors, value] of [
  ["previous-events", "load-more", () => eventCursors, () => eventsNext],
  ["previous-sessions", "more-sessions", () => sessionCursors, () => sessionsNext],
]) {
  el(previous).addEventListener("click", () => {
    cursors().pop();
    if (currentView === "activity") saveActivity();
    lastFilterFocus = next;
    closeDetail(false);
    refreshView();
  });
  el(next).addEventListener("click", () => {
    if (!value()) return;
    cursors().push(value());
    if (currentView === "activity") saveActivity();
    lastFilterFocus = previous;
    closeDetail(false);
    refreshView();
  });
}
el("pause-live").addEventListener("click", () => {
  paused = !paused;
  el("pause-live").setAttribute("aria-pressed", String(paused));
  el("pause-live").textContent = paused ? "Reanudar" : "Pausar";
  freshness();
  if (!paused && stale && !eventCursors.length) refreshView({ loadRuntime: true });
});
el("newest").addEventListener("click", () => {
  eventCursors = [];
  saveActivity();
  closeDetail(false);
  refreshView({ loadRuntime: true });
});

el("close-detail").addEventListener("click", () => closeDetail());
el("detail-prev").addEventListener("click", () => stepDetail(-1));
el("detail-next").addEventListener("click", () => stepDetail(1));
el("open-trace").addEventListener("click", () => {
  const trace = records.find((row) => row.sequence === currentEvent)?.event.trace_id;
  if (trace) jumpToActivity({ trace });
});
el("copy-event").addEventListener("click", async () => {
  const record = records.find((row) => row.sequence === currentEvent);
  if (!record) return;
  try {
    await navigator.clipboard.writeText(record.event.event_id);
    el("detail-status").textContent = "ID copiado.";
  } catch {
    el("detail-status").textContent = "No se pudo acceder al portapapeles.";
  }
});
el("export-event").addEventListener("click", async () => {
  const sequence = currentEvent;
  try {
    const data = await response("events/" + sequence + "/export", {});
    const url = URL.createObjectURL(await data.blob());
    const link = document.createElement("a");
    link.href = url;
    link.download = "adk-event-" + sequence + ".jsonl";
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    if (currentEvent === sequence) el("detail-status").textContent = "Archivo JSONL preparado.";
  } catch (error) {
    if (currentEvent === sequence) el("detail-status").textContent = error.message;
  }
});
document.addEventListener("keydown", (event) => {
  if (event.defaultPrevented || event.isComposing) return;
  if (event.key.toLowerCase() === "k" && (event.ctrlKey || event.metaKey) && !event.altKey) {
    event.preventDefault();
    if (commandDialog.open) commandDialog.close("cancel");
    else openCommand();
    return;
  }
  if (commandDialog.open) return;
  if (event.key === "Escape" && el("mobile-menu").getAttribute("aria-expanded") === "true") {
    setMobileMenu(false);
    el("mobile-menu").focus();
    return;
  }
  if (event.key === "Escape" && currentEvent !== undefined && el("details").contains(document.activeElement)) closeDetail();
  if (event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey
      && !event.target.closest?.("input, textarea, select, [contenteditable]")) {
    const field = { activity: "query", tasks: "task-search", sessions: "session-search" }[currentView];
    if (!field) return;
    event.preventDefault();
    el(field).focus();
  }
});
// A language change keeps the page: the current view is drawn again with the
// new language and the text built from values follows it.
window.addEventListener("observer-language", ({ detail }) => {
  localeFormats();
  if (!currentView) return;
  document.title = tr(pages[currentView][1]) + " · Agentic Discipline";
  if (context) renderContext(context);
  if (currentView === "not-found") showErrorPage("not-found");
  if (el("command-dialog").open) renderCommands();
  detail.wait(refreshView({ quiet: true, relabel: true }));
});
window.addEventListener("hashchange", navigate);
window.addEventListener("popstate", () => {
  const linked = new URLSearchParams(location.search).get("project") || "";
  if (linked !== project) chooseProject(linked);
});
window.addEventListener("popstate", navigate);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    clearTimeout(statusTimer);
    statusRequest?.abort();
  } else {
    pollStatus();
  }
});
wireProject();
navigate();
scheduleStatus();
