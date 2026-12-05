const phaseNames = ["Auditoría", "Observer", "Assurance", "Conocimiento y skills", "Eficiencia", "Gobernanza"];
const taskStates = {
  PLANNED: "Planificada", EXPERIMENTAL: "Experimental", IMPLEMENTED: "Implementada",
  TESTED: "Con pruebas", VERIFIED: "Verificada", COMPLETED: "Completada", BLOCKED: "Bloqueada",
  IN_PROGRESS: "En curso",
};
const workTabs = {
  resumen: "Resumen", ejecucion: "Ejecución", evidencias: "Evidencias",
  consumo: "Consumo", historial: "Historial",
};
let projectCatalog;
let projectRead;
let planningView = "list";
let improvementsView = "actions";
const qualityExpanded = new Set();
const openPhases = new Set();
const expandedColumns = new Set();

function readProject() {
  if (projectCatalog) return Promise.resolve(projectCatalog);
  if (!projectRead) {
    projectRead = get("project", {}).then((snapshot) => {
      projectCatalog = snapshot;
      return snapshot;
    }).finally(() => { projectRead = undefined; });
  }
  return projectRead;
}

function projectPanel(title, content, description = "", symbol) {
  const panel = text("section", "", "panel");
  const header = text("header", "", "section-head");
  const labels = text("div", "");
  labels.append(text("h2", title));
  if (description) labels.append(text("p", description));
  if (symbol) {
    header.classList.add("heading-with-icon");
    header.append(glyph(symbol));
  }
  header.append(labels);
  panel.append(header, content);
  return panel;
}

function projectMetric(label, value, note, { href, symbol = "activity", tone } = {}) {
  const tile = text(href ? "a" : "div", "", "metric");
  if (href) tile.href = href;
  if (tone) tile.dataset.tone = tone;
  tile.append(text("span", label), text("strong", value), text("small", note), icon(symbol));
  return tile;
}

function phaseLabel(phase) {
  return "Fase " + phase + " · " + (phaseNames[phase] || "Proyecto");
}

function taskLink(id, label = id, tab = "resumen") {
  const link = text("a", label, "text-link");
  link.href = "#tareas/" + encodeURIComponent(id) + (tab === "resumen" ? "" : "/" + tab);
  link.dataset.taskId = id;
  return link;
}

function taskBadge(task) {
  const tone = task.status === "BLOCKED" ? "error" : ["TESTED", "VERIFIED", "COMPLETED"].includes(task.status)
    ? "positive" : task.status === "EXPERIMENTAL" ? "warning" : "neutral";
  return statusTag(taskStates[task.status] || task.status, tone);
}

function groupTasks(catalog) {
  const phases = new Map();
  for (const task of catalog.tasks) {
    if (!phases.has(task.phase)) phases.set(task.phase, []);
    phases.get(task.phase).push(task);
  }
  return [...phases.entries()].sort(([a], [b]) => a - b);
}

function phaseProgress(tasks) {
  const tested = tasks.filter((item) => ["TESTED", "VERIFIED", "COMPLETED"].includes(item.status)).length;
  const progress = text("span", "", "phase-progress");
  const meter = text("meter", "");
  meter.max = tasks.length;
  meter.value = tested;
  meter.setAttribute("aria-label", "Tareas con pruebas o completadas");
  progress.append(meter, text("span", tested + " / " + tasks.length, "numeric"));
  return progress;
}

function renderProjectSummary(catalog) {
  const phases = text("div", "", "project-list");
  for (const [phase, tasks] of groupTasks(catalog)) {
    const line = text("div", "", "project-list-row");
    const link = text("a", phaseLabel(phase), "text-link");
    link.href = "#planificacion";
    link.addEventListener("click", () => setPlanningView("list"));
    line.append(link, phaseProgress(tasks));
    phases.append(line);
  }
  const attention = text("div", "", "project-list");
  const blockers = catalog.tasks.filter((task) => task.blockers.length);
  const states = text("div", "", "summary-states");
  for (const [key, label] of taskColumns) {
    const count = catalog.tasks.filter((task) => taskColumn(task) === key).length;
    const state = text("div", "", "summary-state");
    const dot = text("i", "", "status-dot");
    dot.dataset.column = key;
    dot.setAttribute("aria-hidden", "true");
    state.append(dot, text("span", label), text("strong", number.format(count), "numeric"));
    states.append(state);
  }
  if (blockers.length) {
    attention.append(text("h3", "Requiere atención", "attention-heading"));
    for (const task of blockers.slice(0, 2)) {
      const line = text("div", "", "attention-row");
      line.append(taskLink(task.id), text("span", task.blockers[0] || ""));
      attention.append(line);
    }
    const more = text("a", "Ver impedimentos", "text-link");
    more.href = "#mejoras";
    more.addEventListener("click", () => setImprovementsView("risks"));
    const row = text("div", "", "attention-row");
    row.append(more);
    attention.append(row);
  } else {
    attention.append(text("p", "Sin impedimentos registrados en el plan.", "plain-empty"));
  }
  const status = text("div", "");
  status.append(states, attention);
  const columns = text("div", "", "project-columns");
  columns.append(
    projectPanel("Avance por fase", phases, "Tareas con pruebas o completadas", "calendar"),
    projectPanel("Estado de tareas", status, number.format(catalog.tasks.length) + " en la hoja de ruta", "tasks"),
  );
  el("project-summary").replaceChildren(columns);
}

function setPlanningView(view) {
  planningView = view;
  updateGroup("plan-options", view);
  if (projectCatalog) renderPlanning(projectCatalog);
}

function dependencyDepths(tasks) {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  const depths = new Map();
  const inProgress = new Set();
  function depth(id) {
    if (depths.has(id)) return depths.get(id);
    if (inProgress.has(id) || !byId.has(id)) return null;
    inProgress.add(id);
    const predecessors = byId.get(id).dependencies.map(depth);
    inProgress.delete(id);
    const result = predecessors.includes(null) ? null : 1 + Math.max(0, ...predecessors);
    depths.set(id, result);
    return result;
  }
  for (const task of tasks) depth(task.id);
  return depths;
}

function renderPlanning(catalog) {
  if (planningView === "dependencies") {
    const rows = catalog.tasks.map((task) => {
      const links = text("div", "", "dependency-links");
      for (const id of task.dependencies) links.append(taskLink(id));
      return [taskLink(task.id), task.objective, task.dependencies.length ? links : "Sin dependencias", taskBadge(task)];
    });
    table("planning-content", ["Tarea", "Objetivo", "Depende de", "Estado"], rows, "Sin tareas en la hoja de ruta.");
    return;
  }
  if (planningView === "gantt") {
    const depths = dependencyDepths(catalog.tasks);
    const steps = Math.max(0, ...[...depths.values()].filter((value) => value !== null));
    const ticks = Array.from({ length: steps }, (_, index) => index + 1);
    const rows = [];
    const focusedPhase = document.activeElement?.dataset.phase;
    for (const [phase, tasks] of groupTasks(catalog)) {
      const expanded = openPhases.has(phase);
      const values = tasks.map((task) => depths.get(task.id)).filter((step) => step !== null);
      const first = Math.min(...values);
      const last = Math.max(...values);
      const toggle = button(phaseLabel(phase), () => {
        if (!openPhases.delete(phase)) openPhases.add(phase);
        renderPlanning(catalog);
      }, "event-button phase-toggle");
      toggle.dataset.phase = String(phase);
      toggle.setAttribute("aria-expanded", String(expanded));
      rows.push([
        toggle, text("span", tasks.length + (tasks.length === 1 ? " tarea" : " tareas"), "section-meta"),
        ...ticks.map((step) => {
          if (step < first || step > last) return "";
          const marker = text("span", "", "step-marker step-range");
          marker.title = "Pasos " + first + "–" + last;
          if (step === first) marker.dataset.edge = "start";
          if (step === last) marker.dataset.edge = "end";
          if (first === last) marker.dataset.edge = "both";
          return marker;
        }),
        ...(!ticks.length ? ["Indeterminado"] : []),
      ]);
      if (expanded) {
        for (const task of tasks) rows.push([
          taskLink(task.id), task.objective,
          ...ticks.map((step) => depths.get(task.id) === step ? text("span", "Paso " + step, "step-marker") : ""),
          ...(!ticks.length ? ["Indeterminado"] : []),
        ]);
      }
    }
    table("planning-content", ["Fase / tarea", "Objetivo", ...ticks.map((step) => "Paso " + step), ...(!ticks.length ? ["Secuencia"] : [])],
      rows, "Sin tareas con dependencias.");
    el("planning-content").querySelector("table")?.classList.add("dependency-timeline");
    if (focusedPhase) el("planning-content").querySelector('[data-phase="' + focusedPhase + '"]')?.focus();
    el("planning-content").prepend(text("p", "Secuencia lógica de dependencias. El plan no registra fechas ni duración de tareas.", "planning-note"));
    if ([...depths.values()].includes(null)) el("planning-content").append(text("p", "Algunas filas no tienen un paso calculable.", "planning-note"));
    return;
  }
  const content = text("div", "", "phase-list");
  for (const [phase, tasks] of groupTasks(catalog)) {
    const group = text("details", "", "phase-group");
    const summary = text("summary", "");
    summary.append(text("strong", phaseLabel(phase)), phaseProgress(tasks));
    group.append(summary);
    for (const task of tasks) {
      const line = text("div", "", "project-list-row");
      const title = text("span", "", "task-step");
      title.append(taskLink(task.id), text("span", task.objective));
      line.append(title, taskBadge(task));
      group.append(line);
    }
    content.append(group);
  }
  if (!catalog.tasks.length) content.append(text("p", "Sin fases en el plan.", "plain-empty"));
  el("planning-content").replaceChildren(content);
}

const taskColumns = [
  ["pending", "Pendientes"], ["working", "En curso"], ["delivered", "Implementadas o con pruebas"], ["blocked", "Con impedimentos"],
];

function taskColumn(task) {
  if (["IMPLEMENTED", "TESTED", "VERIFIED", "COMPLETED"].includes(task.status)) return "delivered";
  if (task.status === "BLOCKED" || task.blockers.length) return "blocked";
  if (["EXPERIMENTAL", "IN_PROGRESS"].includes(task.status)) return "working";
  return "pending";
}

function renderTaskBoard(catalog) {
  populateSelect(el("task-phase"), groupTasks(catalog).map(([phase]) => [phase, phaseLabel(phase)]));
  const phase = el("task-phase").value;
  const query = el("task-search").value.trim().toLowerCase();
  const tasks = catalog.tasks.filter((item) => (!phase || String(item.phase) === phase)
    && (!query || (item.id + " " + item.objective).toLowerCase().includes(query)));
  el("task-clear").hidden = !phase && !query;
  el("task-results").textContent = tasks.length === catalog.tasks.length
    ? number.format(tasks.length) + " tareas"
    : number.format(tasks.length) + " de " + number.format(catalog.tasks.length) + " tareas";
  if (!tasks.length && (phase || query)) {
    const empty = text("div", "", "panel empty-state");
    empty.append(glyph("tasks"), text("p", "Sin tareas que coincidan con los filtros."));
    el("task-list").replaceChildren(empty);
    return;
  }
  if (el("task-layout").value === "list") {
    table("task-list", ["Tarea", "Objetivo", "Fase", "Riesgo", "Estado"], tasks.map((task) => [
      taskLink(task.id), task.objective, phaseLabel(task.phase), riskLabel(task.risk), taskBadge(task),
    ]), "Sin tareas para esta selección.", { icon: "tasks" });
    return;
  }
  const board = text("div", "", "kanban");
  for (const [key, name] of taskColumns) {
    const column = text("section", "", "kanban-column");
    column.dataset.column = key;
    const items = tasks.filter((item) => taskColumn(item) === key);
    const heading = text("header", "", "kanban-title");
    const marker = text("i", "", "kanban-dot");
    marker.setAttribute("aria-hidden", "true");
    heading.append(marker, text("h2", name), text("span", number.format(items.length), "kanban-count numeric"));
    column.append(heading);
    const visibleCount = 4;
    const expanded = expandedColumns.has(key);
    for (const task of expanded ? items : items.slice(0, visibleCount)) {
      const card = taskLink(task.id, "");
      card.className = "kanban-card";
      const meta = text("span", "", "kanban-meta");
      const risk = text("span", riskLabel(task.risk), "risk-label");
      risk.dataset.risk = task.risk;
      meta.append(text("span", task.id, "mono"), risk);
      const footer = text("span", "", "kanban-card-footer");
      footer.append(taskBadge(task), icon("arrow"));
      card.append(meta, text("strong", task.objective), footer);
      column.append(card);
    }
    if (!items.length) column.append(text("p", "Sin tareas", "plain-empty"));
    if (items.length > visibleCount) {
      const more = button(expanded ? "Mostrar menos" : "Ver más (" + (items.length - visibleCount) + ")", () => {
        if (!expandedColumns.delete(key)) expandedColumns.add(key);
        renderTaskBoard(catalog);
        el("task-list").querySelector('[data-column="' + key + '"] .kanban-more')?.focus();
      }, "ghost kanban-more");
      more.setAttribute("aria-expanded", String(expanded));
      column.append(more);
    }
    board.append(column);
  }
  el("task-list").replaceChildren(board);
}

function riskLabel(risk) {
  return ({ LOW: "Bajo", STANDARD: "Estándar", HIGH: "Alto", CRITICAL: "Crítico" })[risk] || risk;
}

function describedList(items, fallback, symbol) {
  if (!items.length) return text("p", fallback, "plain-empty");
  const list = text("ul", "", symbol ? "artifact-list" : "project-bullets");
  for (const entry of items) {
    const row = document.createElement("li");
    if (symbol) row.append(icon(symbol));
    row.append(text(symbol === "document" ? "code" : "span", entry));
    list.append(row);
  }
  return list;
}

function detailValues(properties) {
  const list = text("dl", "", "settings-info task-info");
  for (const [name, value] of properties) list.append(text("dt", name), text("dd", value));
  return list;
}

function renderWorkItem(catalog, selection, data) {
  const task = catalog.tasks.find((value) => value.id === selection.id);
  el("task-tabs").replaceChildren();
  el("task-context").replaceChildren();
  if (!task) {
    el("subtitle").textContent = "Tarea fuera de la hoja de ruta incluida";
    el("task-content").replaceChildren(projectPanel("Tarea no encontrada", text("p", "Comprueba el identificador en Tareas.", "plain-empty")));
    return;
  }
  el("subtitle").textContent = task.id + " · " + phaseLabel(task.phase);
  const identity = text("div", "", "task-identity panel");
  const title = text("div", "", "task-title");
  title.append(text("span", task.id, "mono"), text("h2", task.objective));
  const flags = text("div", "", "task-flags");
  const risk = text("span", "Riesgo " + riskLabel(task.risk).toLowerCase(), "risk-label");
  risk.dataset.risk = task.risk;
  flags.append(taskBadge(task), risk);
  identity.append(glyph("tasks"), title, flags);
  el("task-context").append(identity);
  for (const [tab, name] of Object.entries(workTabs)) {
    const link = taskLink(task.id, name, tab);
    if (tab === selection.tab) link.setAttribute("aria-current", "page");
    el("task-tabs").append(link);
  }
  const panels = [];
  if (selection.tab === "resumen") {
    panels.push(
      projectPanel("Datos de la tarea", detailValues([
        ["Estado registrado", taskStates[task.status] || task.status], ["Riesgo", riskLabel(task.risk)],
        ["Alcance", task.scope], ["Próximo paso", task.next_action],
      ]), "", "tasks"),
      projectPanel("Criterios de aceptación", describedList(task.acceptance, "Sin criterios registrados.", "check"),
        "Definidos en el plan", "shield"),
    );
  }
  if (selection.tab === "ejecucion") {
    const content = text("div", "");
    const dependencies = text("div", "", "dependency-links planning-note");
    for (const id of task.dependencies) dependencies.append(taskLink(id));
    if (task.dependencies.length) content.append(dependencies);
    content.append(describedList(task.blockers, "Sin impedimentos registrados."));
    panels.push(projectPanel("Dependencias e impedimentos", content));
    const events = text("div", "");
    events.id = "work-item-events";
    panels.push(projectPanel("Actividad vinculada", events, "Coincidencia por identificador de tarea"));
  }
  if (selection.tab === "evidencias") {
    panels.push(
      projectPanel("Verificadores declarados", describedList(task.verifiers, "Sin verificadores registrados.", "check"), "", "shield"),
      projectPanel("Fuentes declaradas", describedList(task.evidence, "Sin artefactos vinculados.", "document"),
        "Referencias del plan · no equivalen a aprobación", "document"),
    );
  }
  if (selection.tab === "consumo") {
    const grid = text("div", "", "metrics task-metrics");
    const usage = data?.totals?.usage || {};
    for (const [key, label] of [["input_tokens", "Entrada"], ["output_tokens", "Salida"]]) {
      grid.append(projectMetric(label, stableAmount(usage[key]?.value), metricNote(usage[key]), {
        symbol: key === "input_tokens" ? "in" : "out",
      }));
    }
    grid.append(projectMetric("Eventos", number.format(data?.totals.events || 0), "Con vínculo explícito a la tarea"));
    panels.push(grid);
  }
  if (selection.tab === "historial") {
    const checkpoints = catalog.checkpoints.filter((item) => item.phase === task.phase).slice().reverse();
    const history = text("div", "");
    history.id = "work-item-history";
    panels.push(projectPanel("Puntos de control de la fase", history, phaseLabel(task.phase)));
    el("task-content").replaceChildren(...panels);
    renderCheckpoints(history.id, checkpoints);
    return;
  }
  if (["resumen", "evidencias"].includes(selection.tab)) {
    const columns = text("div", "", "project-columns");
    columns.append(...panels);
    el("task-content").replaceChildren(columns);
  } else {
    el("task-content").replaceChildren(...panels);
  }
  if (selection.tab === "ejecucion") renderWorkEvents("work-item-events", data?.events || []);
}

function renderWorkEvents(target, events) {
  table(target, ["Hora UTC", "Evento", "Adaptador"], events.slice(0, 10).map((record) => {
    const event = record.event;
    const open = button(kinds[event.event_type] || event.event_type, () => jumpToActivity({
      query: event.event_id, task: event.task_id,
    }), "event-button");
    return [text("span", timeLabel(event.timestamp), "mono nowrap"), open, event.source.adapter];
  }), "Sin eventos vinculados en el almacén.", { icon: "activity" });
}

function renderDevelopment(data, latest) {
  const { totals, events } = data;
  const nodes = [
    projectMetric("Eventos observados", number.format(totals.events), "En el periodo seleccionado"),
    projectMetric("Eventos con error", number.format(totals.errors), "Según las señales registradas", {
      symbol: "alert", tone: totals.errors ? "error" : undefined,
    }),
    projectMetric("Sesiones recientes", number.format(latest.sessions.length), "En la página más reciente", {
      href: "#sesiones", symbol: "sessions",
    }),
  ];
  el("development-metrics").replaceChildren(...nodes);
  sessionTable("development-sessions", latest.sessions.slice(0, 8));
  renderWorkEvents("development-events", events);
}

function renderQuality(catalog) {
  const successful = catalog.runs.filter((run) => run.exit_code === 0).length;
  const criteria = catalog.tasks.reduce((sum, item) => sum + item.acceptance.length, 0);
  el("quality-metrics").replaceChildren(
    projectMetric("Ejecuciones registradas", number.format(catalog.runs.length), "Registro de validación incluido", { symbol: "activity" }),
    projectMetric("Código 0", number.format(successful), "Estado de salida reportado", { symbol: "check", tone: "positive" }),
    projectMetric("Otros códigos", number.format(catalog.runs.length - successful), "Consultar el resultado de cada ejecución", { symbol: "alert", tone: "warning" }),
    projectMetric("Criterios declarados", number.format(criteria), "En la hoja de ruta", { symbol: "tasks" }),
  );
  const filter = el("quality-filter").value;
  const runs = catalog.runs.filter((item) => !filter || (item.exit_code === 0) === (filter === "zero")).slice().reverse();
  const visibleRuns = qualityRows("runs", runs);
  const visibleCriteria = qualityRows("criteria", catalog.tasks);
  table("quality-runs", ["Ejecución", "Herramienta", "Código", "Resultado observado", "Fecha UTC"], visibleRuns.map((item) => [
    text("span", item.id, "mono"), item.tool,
    statusTag(String(item.exit_code), item.exit_code === 0 ? "positive" : "warning"),
    item.observed, text("span", item.timestamp ? timeLabel(item.timestamp) : "—", "mono nowrap"),
  ]), "Sin ejecuciones para este filtro.", { numeric: [2], icon: "shield" });
  table("quality-criteria", ["Tarea", "Criterios", "Verificadores", "Estado del plan"], visibleCriteria.map((task) => [
    taskLink(task.id, task.id, "evidencias"), number.format(task.acceptance.length), task.verifiers.join(" · "), taskBadge(task),
  ]), "Sin requisitos de verificación.", { numeric: [1], icon: "shield" });
}

function qualityRows(section, items) {
  const visibleCount = 8;
  const control = el("quality-more-" + section);
  const expanded = qualityExpanded.has(section);
  control.hidden = items.length <= visibleCount;
  control.setAttribute("aria-expanded", String(expanded));
  control.textContent = expanded ? "Mostrar menos" : "Ver todas (" + items.length + ")";
  return expanded ? items : items.slice(0, visibleCount);
}

function renderCheckpoints(target, checkpoints) {
  table(target, ["Punto de control", "Fase", "Fecha", "Resumen", "Estado"],
    checkpoints.map((item) => [text("span", item.id, "mono"), phaseLabel(item.phase),
      item.date || "—", item.summary, taskBadge(item)]), "Sin puntos de control en esta selección.");
}

function updateGroup(id, value) {
  for (const control of el(id).querySelectorAll("button")) {
    control.setAttribute("aria-pressed", String(control.value === value));
  }
}

function setImprovementsView(view) {
  improvementsView = view;
  updateGroup("improvements-options", view);
  if (projectCatalog) renderImprovements(projectCatalog);
}

function renderImprovements(catalog) {
  if (improvementsView === "history") {
    renderCheckpoints("improvements-content", catalog.checkpoints.slice().reverse());
    return;
  }
  const risks = improvementsView === "risks";
  const tasks = catalog.tasks.filter((item) => risks ? item.blockers.length : item.next_action);
  const list = text("div", "", "project-list");
  for (const task of tasks) {
    const line = text("article", "", "improvement-row");
    const body = text("div", "");
    body.append(text("h3", task.objective));
    if (risks) body.append(describedList(task.blockers, ""));
    else body.append(text("p", task.next_action));
    line.append(glyph(risks ? "alert" : "improve"), body, statusTag(riskLabel(task.risk)), taskLink(task.id));
    list.append(line);
  }
  if (!tasks.length) list.append(text("p", "Sin entradas registradas.", "plain-empty"));
  el("improvements-content").replaceChildren(list);
}

function wireProject() {
  for (const control of el("plan-options").querySelectorAll("button")) {
    control.addEventListener("click", () => setPlanningView(control.value));
  }
  for (const control of el("improvements-options").querySelectorAll("button")) {
    control.addEventListener("click", () => setImprovementsView(control.value));
  }
  for (const id of ["task-search", "task-phase", "task-layout"]) {
    el(id).addEventListener(id === "task-search" ? "input" : "change", () => {
      if (projectCatalog) renderTaskBoard(projectCatalog);
    });
  }
  el("task-clear").addEventListener("click", () => {
    fieldValue("task-search");
    fieldValue("task-phase");
    saveViewFields();
    if (projectCatalog) renderTaskBoard(projectCatalog);
    el("task-search").focus();
  });
  el("quality-filter").addEventListener("change", () => {
    if (projectCatalog) renderQuality(projectCatalog);
  });
  for (const section of ["runs", "criteria"]) {
    el("quality-more-" + section).addEventListener("click", () => {
      if (!qualityExpanded.delete(section)) qualityExpanded.add(section);
      if (projectCatalog) renderQuality(projectCatalog);
    });
  }
  el("development-activity-link").addEventListener("click", (event) => {
    event.preventDefault();
    jumpToActivity();
  });
}
