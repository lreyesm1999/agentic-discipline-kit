const phaseNames = ["Auditoría", "Observer", "Assurance", "Conocimiento y skills", "Eficiencia", "Gobernanza"];
const taskStates = {
  PLANNED: "Planificada", EXPERIMENTAL: "Experimental", IMPLEMENTED: "Implementada",
  TESTED: "Con pruebas", VERIFIED: "Verificada", COMPLETED: "Completada", BLOCKED: "Bloqueada",
  IN_PROGRESS: "En curso",
};
const workTabs = {
  summary: "Resumen", execution: "Ejecución", evidence: "Evidencias",
  usage: "Consumo", history: "Historial",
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
  header.append(sectionHeading(title, symbol, description));
  panel.append(header, content);
  return panel;
}

function projectMetric(label, value, note = "", { href, tone, symbol = "activity" } = {}) {
  const tile = text(href ? "a" : "div", "", "metric");
  if (href) tile.href = href;
  if (tone) tile.dataset.tone = tone;
  const badgeTone = { error: "error", positive: "positive", warning: "warning" }[tone] || "accent";
  tile.append(...metricParts(label, value, note, symbol, badgeTone).parts);
  return tile;
}

function phaseLabel(phase) {
  return t("Fase {n}", { n: phase }) + " · " + tr(phaseNames[phase] || "Proyecto");
}

function taskLink(id, label = id, tab = "summary") {
  const link = text("a", label, "text-link");
  link.href = "#tasks/" + encodeURIComponent(id) + (tab === "summary" ? "" : "/" + tab);
  link.dataset.taskId = id;
  return link;
}

function taskTone(task) {
  return task.status === "BLOCKED" ? "error" : ["TESTED", "VERIFIED", "COMPLETED"].includes(task.status)
    ? "positive" : task.status === "EXPERIMENTAL" ? "warning" : "neutral";
}

function taskBadge(task) {
  return statusTag(taskStates[task.status] || task.status, taskTone(task));
}

function blankState(symbol, title, description, action) {
  const state = text("div", "", "blank-state");
  const mark = text("span", "", "blank-state-icon");
  mark.append(icon(symbol));
  state.append(mark, text("strong", title, "blank-state-title"));
  if (description) state.append(text("p", description, "blank-state-text"));
  if (action) state.append(action);
  return state;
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

// Segments are drawn with stroke dashes on a circle whose circumference is 100, so each
// dash length is the share of tasks in percent. Zero-count states draw nothing.
function taskDonut(counts, total) {
  const figure = text("figure", "", "donut");
  const svg = document.createElementNS(svgNamespace, "svg");
  svg.setAttribute("viewBox", "0 0 42 42");
  svg.setAttribute("aria-hidden", "true");
  const ring = (className) => {
    const circle = document.createElementNS(svgNamespace, "circle");
    for (const [name, value] of [["cx", 21], ["cy", 21], ["r", 15.9155], ["class", className]]) circle.setAttribute(name, value);
    return circle;
  };
  svg.append(ring("donut-track"));
  let start = 0;
  for (const [key, , count] of counts) {
    if (!count || !total) continue;
    const share = (count / total) * 100;
    const segment = ring("donut-segment");
    segment.dataset.column = key;
    const gap = counts.filter(([, , value]) => value).length > 1 ? 1.2 : 0;
    segment.setAttribute("stroke-dasharray", Math.max(share - gap, 0.1) + " " + (100 - Math.max(share - gap, 0.1)));
    segment.setAttribute("stroke-dashoffset", String(25 - start));
    svg.append(segment);
    start += share;
  }
  const center = text("figcaption", "", "donut-center");
  center.append(text("strong", number.format(total)), text("span", total === 1 ? "Tarea" : "Tareas"));
  figure.append(svg, center);
  return figure;
}

function renderProjectSummary(catalog) {
  const phases = text("div", "", "project-list");
  for (const [phase, tasks] of groupTasks(catalog)) {
    const line = text("div", "", "project-list-row");
    const link = text("a", phaseLabel(phase), "text-link");
    link.href = "#planning";
    link.addEventListener("click", () => setPlanningView("list"));
    line.append(link, phaseProgress(tasks));
    phases.append(line);
  }
  const attention = text("div", "", "project-list");
  const blockers = catalog.tasks.filter((task) => task.blockers.length);
  const counts = taskColumns.map(([key, label]) => [key, label,
    catalog.tasks.filter((task) => taskColumn(task) === key).length]);
  const states = text("div", "", "summary-states");
  const legend = text("ul", "", "summary-legend");
  for (const [key, label, count] of counts) {
    const state = text("li", "", "summary-state");
    const dot = text("i", "", "status-dot");
    dot.dataset.column = key;
    dot.setAttribute("aria-hidden", "true");
    state.append(dot, text("span", label), text("strong", number.format(count), "numeric"));
    legend.append(state);
  }
  states.append(taskDonut(counts, catalog.tasks.length), legend);
  if (blockers.length) {
    const heading = text("h3", "", "attention-heading");
    heading.append(icon("alert"), "Requiere atención");
    attention.append(heading);
    for (const task of blockers.slice(0, 2)) {
      const line = text("div", "", "attention-row");
      const id = taskLink(task.id);
      id.classList.add("id-pill");
      line.append(id, text("span", task.blockers[0] || ""));
      attention.append(line);
    }
    const more = text("a", "Ver impedimentos ", "text-link");
    more.append(icon("arrow"));
    more.href = "#improvements";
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
    projectPanel("Avance por fase", phases, "Tareas con pruebas o completadas", "target"),
    projectPanel("Estado de tareas", status, t("{count} en la hoja de ruta", { count: number.format(catalog.tasks.length) }), "tasks"),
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

let dependencyObserver;

function columnCounts(tasks) {
  return taskColumns.map(([key, name]) => [key, name, tasks.filter((task) => taskColumn(task) === key).length]);
}

// One bar split by kanban column, so the roadmap, the board and the donut share colours.
function stackedBar(tasks) {
  const bar = text("span", "", "stack-bar");
  const counts = columnCounts(tasks);
  bar.setAttribute("role", "img");
  bar.setAttribute("aria-label", counts.filter(([, , count]) => count)
    .map(([, name, count]) => number.format(count) + " " + tr(name).toLowerCase()).join(", ") || tr("Sin tareas"));
  for (const [key, name, count] of counts) {
    if (!count) continue;
    const segment = text("span", "", "stack-segment");
    segment.dataset.column = key;
    segment.style.flexGrow = String(count);
    segment.title = tr(name) + ": " + number.format(count);
    bar.append(segment);
  }
  return bar;
}

function phaseState(tasks) {
  const columns = tasks.map(taskColumn);
  if (columns.every((column) => column === "delivered")) return "done";
  if (columns.includes("blocked")) return "blocked";
  if (columns.some((column) => column !== "pending")) return "active";
  return "todo";
}

function renderPlanningSummary(catalog) {
  const tasks = catalog.tasks;
  const delivered = tasks.filter((task) => taskColumn(task) === "delivered").length;
  const blocked = tasks.filter((task) => taskColumn(task) === "blocked").length;
  const share = tasks.length ? Math.round((delivered / tasks.length) * 100) : 0;
  const phases = groupTasks(catalog);
  const current = phases.find(([, items]) => phaseState(items) !== "done");
  el("planning-summary").replaceChildren(
    projectMetric("Fases", number.format(phases.length),
      current ? t("En curso: {phase}", { phase: tr(phaseNames[current[0]] || "") || t("Fase {n}", { n: current[0] }) }) : "Todas entregadas", { symbol: "calendar" }),
    projectMetric("Tareas", number.format(tasks.length), "", { href: "#tasks", symbol: "tasks" }),
    projectMetric("Entregadas", share + " %", t("{count} de {total}", { count: number.format(delivered), total: number.format(tasks.length) }),
      { tone: "positive", symbol: "check" }),
    projectMetric("Con impedimentos", number.format(blocked), "", {
      href: "#tasks", tone: blocked ? "warning" : undefined, symbol: "alert",
    }),
  );
}

function planningLegend(note) {
  const legend = text("div", "", "plan-legend");
  for (const [key, name] of taskColumns) {
    const item = text("span", "", "plan-legend-item");
    const swatch = text("i", "", "plan-swatch");
    swatch.dataset.column = key;
    swatch.setAttribute("aria-hidden", "true");
    item.append(swatch, name);
    legend.append(item);
  }
  if (note) legend.append(text("span", note, "plan-legend-note"));
  return legend;
}

function roadmapTask(task) {
  const row = text("div", "", "roadmap-task");
  row.dataset.column = taskColumn(task);
  const id = taskLink(task.id);
  id.classList.add("id-pill");
  const body = text("div", "", "roadmap-task-body");
  body.append(text("strong", task.objective));
  const next = task.blockers[0] || task.next_action;
  if (next) {
    const hint = text("span", "", "roadmap-task-next");
    if (task.blockers.length) hint.append(icon("alert", "inline-icon"));
    hint.append(next);
    body.append(hint);
  }
  const risk = text("span", riskLabel(task.risk), "risk-label");
  risk.dataset.risk = task.risk;
  row.append(id, body, risk, taskBadge(task));
  return row;
}

function renderRoadmap(catalog) {
  const list = text("ol", "", "roadmap");
  for (const [phase, tasks] of groupTasks(catalog)) {
    const delivered = tasks.filter((task) => taskColumn(task) === "delivered").length;
    const blocked = tasks.filter((task) => taskColumn(task) === "blocked").length;
    const state = phaseState(tasks);
    const item = text("li", "", "roadmap-phase");
    item.dataset.state = state;
    const group = text("details", "", "roadmap-group");
    group.open = openPhases.has(phase);
    group.addEventListener("toggle", () => {
      if (group.open) openPhases.add(phase);
      else openPhases.delete(phase);
    });
    const summary = text("summary", "");
    const marker = text("span", "", "roadmap-marker");
    marker.setAttribute("aria-hidden", "true");
    if (state === "done") marker.append(icon("check"));
    else marker.textContent = String(phase);
    const title = text("span", "", "roadmap-title");
    const meta = [tn(tasks.length, "{n} tarea", "{n} tareas")];
    if (blocked) meta.push(t("{n} con impedimentos", { n: blocked }));
    title.append(text("strong", tr(phaseNames[phase] || "") || t("Fase {n}", { n: phase })),
      text("span", t("Fase {n}", { n: phase }) + " · " + meta.join(" · "), "roadmap-meta"));
    const progress = text("span", "", "roadmap-progress");
    progress.append(stackedBar(tasks), text("span", delivered + " / " + tasks.length, "numeric"));
    summary.append(marker, title, progress, icon("chevron", "roadmap-chevron"));
    const body = text("div", "", "roadmap-tasks");
    for (const task of tasks) body.append(roadmapTask(task));
    group.append(summary, body);
    item.append(group);
    list.append(item);
  }
  const content = text("div", "", "planning-view");
  content.append(planningLegend());
  if (catalog.tasks.length) content.append(list);
  else content.append(text("p", "Sin fases en el plan.", "plain-empty"));
  el("planning-content").replaceChildren(content);
}

function ganttBar(first, last, column, label) {
  const bar = text("span", "", "step-marker gantt-bar");
  bar.style.gridColumn = first + " / " + (last + 1);
  if (column) bar.dataset.column = column;
  bar.title = label;
  return bar;
}

function ganttTrack(steps, ...bars) {
  const track = text("div", "", "gantt-track");
  for (let step = 1; step <= steps; step += 1) {
    const cell = text("span", "", "gantt-cell");
    cell.style.gridColumn = String(step);
    track.append(cell);
  }
  track.append(...bars);
  return track;
}

function renderGantt(catalog) {
  const depths = dependencyDepths(catalog.tasks);
  const steps = Math.max(0, ...[...depths.values()].filter((value) => value !== null));
  const content = text("div", "", "planning-view");
  content.append(planningLegend("Pasos según dependencias; el plan no registra fechas."));
  if (!steps) {
    content.append(text("p", "Sin tareas con una secuencia calculable.", "plain-empty"));
    el("planning-content").replaceChildren(content);
    return;
  }
  const focusedPhase = document.activeElement?.dataset.phase;
  const scroller = text("div", "", "gantt-scroll");
  const grid = text("div", "", "gantt");
  grid.style.setProperty("--steps", String(steps));
  grid.append(text("div", "Fase / tarea", "gantt-corner"));
  const head = text("div", "", "gantt-track gantt-head");
  for (let step = 1; step <= steps; step += 1) head.append(text("span", String(step), "gantt-step numeric"));
  grid.append(head);
  for (const [phase, tasks] of groupTasks(catalog)) {
    const expanded = openPhases.has(phase);
    const placed = tasks.map((task) => depths.get(task.id)).filter((step) => step !== null);
    const label = text("div", "", "gantt-label gantt-phase");
    const toggle = button("", () => {
      if (!openPhases.delete(phase)) openPhases.add(phase);
      renderPlanning(catalog);
    }, "phase-toggle");
    toggle.dataset.phase = String(phase);
    toggle.setAttribute("aria-expanded", String(expanded));
    toggle.append(icon("chevron", "gantt-chevron"), text("strong", phaseLabel(phase)));
    label.append(toggle, text("span", tn(tasks.length, "{n} tarea", "{n} tareas"), "gantt-count"));
    const bars = [];
    if (placed.length) {
      const first = Math.min(...placed);
      const last = Math.max(...placed);
      const bar = ganttBar(first, last, null, t("Pasos {first}–{last}", { first, last }));
      bar.classList.add("step-range");
      const done = tasks.filter((task) => taskColumn(task) === "delivered").length;
      bar.style.setProperty("--done", String(Math.round((done / tasks.length) * 100)) + "%");
      bar.dataset.state = phaseState(tasks);
      bars.push(bar);
    }
    grid.append(label, ganttTrack(steps, ...bars));
    if (!expanded) continue;
    for (const task of tasks) {
      const row = text("div", "", "gantt-label gantt-task");
      const id = taskLink(task.id);
      id.classList.add("id-pill");
      row.append(id, text("span", task.objective, "gantt-objective"));
      row.title = task.objective;
      const step = depths.get(task.id);
      const taskBars = step === null ? [] : [ganttBar(step, step, taskColumn(task),
        task.id + " · " + tr(taskStates[task.status] || task.status) + " · " + t("paso {n}", { n: step }))];
      grid.append(row, ganttTrack(steps, ...taskBars));
    }
  }
  scroller.append(grid);
  content.append(scroller);
  if ([...depths.values()].includes(null)) content.append(text("p", "Algunas tareas no tienen un paso calculable.", "planning-note"));
  el("planning-content").replaceChildren(content);
  if (focusedPhase) el("planning-content").querySelector('[data-phase="' + focusedPhase + '"]')?.focus();
}

function dependencyCard(task, byId) {
  const card = taskLink(task.id, "");
  card.className = "dep-card";
  card.dataset.column = taskColumn(task);
  const top = text("span", "", "dep-card-top");
  const risk = text("span", riskLabel(task.risk), "risk-label");
  risk.dataset.risk = task.risk;
  top.append(text("span", task.id, "mono"), risk);
  const footer = text("span", "", "dep-card-footer");
  footer.append(taskBadge(task));
  const after = catalogDependents(byId, task.id).length;
  if (after) footer.append(text("span", "→ " + after, "dep-count"));
  card.append(top, text("strong", task.objective, "dep-objective"), footer);
  if (task.dependencies.length) card.append(text("span", t("Depende de {ids}", { ids: task.dependencies.join(", ") }), "sr-only"));
  return card;
}

function catalogDependents(byId, id) {
  return [...byId.values()].filter((task) => task.dependencies.includes(id)).map((task) => task.id);
}

// Columns are dependency depths; inside a column, cards follow the mean position of their
// predecessors so connectors cross as little as a single ordering pass allows.
function dependencyLayers(tasks) {
  const depths = dependencyDepths(tasks);
  const layers = new Map();
  for (const task of tasks) {
    const key = depths.get(task.id) ?? 0;
    if (!layers.has(key)) layers.set(key, []);
    layers.get(key).push(task);
  }
  const position = new Map();
  const ordered = [...layers.entries()].sort(([a], [b]) => (a || Infinity) - (b || Infinity));
  for (const [, items] of ordered) {
    const weight = (task) => {
      const known = task.dependencies.filter((id) => position.has(id)).map((id) => position.get(id));
      return known.length ? known.reduce((sum, value) => sum + value, 0) / known.length : -1;
    };
    items.sort((a, b) => weight(a) - weight(b) || a.phase - b.phase || a.id.localeCompare(b.id));
    items.forEach((task, index) => position.set(task.id, index));
  }
  return ordered;
}

function relatedTasks(byId, id) {
  const related = new Set([id]);
  const walk = (start, next) => {
    const queue = [start];
    while (queue.length) {
      for (const other of next(queue.shift())) {
        if (related.has(other)) continue;
        related.add(other);
        queue.push(other);
      }
    }
  };
  walk(id, (current) => byId.get(current)?.dependencies || []);
  walk(id, (current) => catalogDependents(byId, current));
  return related;
}

function drawDependencyLines(canvas, svg, byId) {
  const frame = canvas.getBoundingClientRect();
  svg.setAttribute("width", String(canvas.scrollWidth));
  svg.setAttribute("height", String(canvas.scrollHeight));
  const cards = new Map([...canvas.querySelectorAll(".dep-card")].map((card) => [card.dataset.taskId, card.getBoundingClientRect()]));
  const paths = [];
  for (const [id, target] of cards) {
    for (const dependency of byId.get(id)?.dependencies || []) {
      const source = cards.get(dependency);
      if (!source) continue;
      const x1 = source.right - frame.left;
      const y1 = source.top + source.height / 2 - frame.top;
      const x2 = target.left - frame.left;
      const y2 = target.top + target.height / 2 - frame.top;
      const bend = Math.max(24, (x2 - x1) / 2);
      const path = document.createElementNS(svgNamespace, "path");
      path.setAttribute("d", "M" + x1 + " " + y1 + " C" + (x1 + bend) + " " + y1 + " " + (x2 - bend) + " " + y2 + " " + x2 + " " + y2);
      path.dataset.from = dependency;
      path.dataset.to = id;
      paths.push(path);
    }
  }
  svg.replaceChildren(...paths);
}

function renderDependencies(catalog) {
  dependencyObserver?.disconnect();
  const byId = new Map(catalog.tasks.map((task) => [task.id, task]));
  const content = text("div", "", "planning-view");
  content.append(planningLegend("Señala una tarea para ver su cadena completa."));
  if (!catalog.tasks.length) {
    content.append(text("p", "Sin tareas en la hoja de ruta.", "plain-empty"));
    el("planning-content").replaceChildren(content);
    return;
  }
  const scroller = text("div", "", "dep-scroll");
  const canvas = text("div", "", "dep-graph");
  const svg = document.createElementNS(svgNamespace, "svg");
  svg.setAttribute("class", "dep-lines");
  svg.setAttribute("aria-hidden", "true");
  canvas.append(svg);
  for (const [depth, tasks] of dependencyLayers(catalog.tasks)) {
    const column = text("section", "", "dep-column");
    const heading = text("h3", depth ? t("Paso {n}", { n: depth }) : "Sin paso", "dep-column-title");
    column.append(heading);
    for (const task of tasks) column.append(dependencyCard(task, byId));
    canvas.append(column);
  }
  const highlight = (id) => {
    const related = id ? relatedTasks(byId, id) : null;
    canvas.classList.toggle("is-tracing", Boolean(related));
    for (const card of canvas.querySelectorAll(".dep-card")) card.toggleAttribute("data-related", Boolean(related?.has(card.dataset.taskId)));
    for (const path of svg.querySelectorAll("path")) {
      path.toggleAttribute("data-related", Boolean(related?.has(path.dataset.from) && related.has(path.dataset.to)));
    }
  };
  canvas.addEventListener("pointerover", (event) => highlight(event.target.closest(".dep-card")?.dataset.taskId));
  canvas.addEventListener("pointerleave", () => highlight(null));
  canvas.addEventListener("focusin", (event) => highlight(event.target.closest(".dep-card")?.dataset.taskId));
  canvas.addEventListener("focusout", () => highlight(null));
  scroller.append(canvas);
  content.append(scroller);
  el("planning-content").replaceChildren(content);
  const redraw = () => drawDependencyLines(canvas, svg, byId);
  redraw();
  dependencyObserver = new ResizeObserver(redraw);
  dependencyObserver.observe(canvas);
}

function renderPlanning(catalog) {
  renderPlanningSummary(catalog);
  if (planningView !== "dependencies") dependencyObserver?.disconnect();
  if (planningView === "dependencies") renderDependencies(catalog);
  else if (planningView === "gantt") renderGantt(catalog);
  else renderRoadmap(catalog);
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

function taskFact(symbol, value, label, tone) {
  const fact = text("span", "", "task-fact");
  if (tone) fact.dataset.tone = tone;
  fact.title = label;
  fact.append(icon(symbol), text("span", number.format(value), "numeric"), text("span", label, "sr-only"));
  return fact;
}

function phaseChip(phase) {
  return text("span", "F" + phase + " · " + tr(phaseNames[phase] || "Proyecto"), "phase-chip");
}

function kanbanCard(task) {
  const card = taskLink(task.id, "");
  card.className = "kanban-card";
  const meta = text("span", "", "kanban-meta");
  meta.append(text("span", task.id, "mono"), phaseChip(task.phase));
  card.append(meta, text("strong", task.objective));
  if (task.blockers.length) {
    const blocker = text("span", "", "kanban-blocker");
    blocker.append(icon("alert", "inline-icon"), text("span", task.blockers[0]));
    card.append(blocker);
  }
  const footer = text("span", "", "kanban-card-footer");
  const facts = text("span", "", "kanban-facts");
  if (task.risk !== "STANDARD") {
    const risk = text("span", riskLabel(task.risk), "risk-label");
    risk.dataset.risk = task.risk;
    facts.append(risk);
  }
  if (task.dependencies.length) {
    facts.append(taskFact("link", task.dependencies.length, task.dependencies.length === 1 ? "dependencia" : "dependencias"));
  }
  footer.append(taskBadge(task), facts);
  card.append(footer);
  return card;
}

function renderTaskBoard(catalog) {
  populateSelect(el("task-phase"), groupTasks(catalog).map(([phase]) => [phase, phaseLabel(phase)]));
  const phase = el("task-phase").value;
  const query = el("task-search").value.trim().toLowerCase();
  const tasks = catalog.tasks.filter((item) => (!phase || String(item.phase) === phase)
    && (!query || (item.id + " " + item.objective).toLowerCase().includes(query)));
  el("task-clear").hidden = !phase && !query;
  el("task-results").textContent = tasks.length === catalog.tasks.length
    ? t("{count} tareas", { count: number.format(tasks.length) })
    : t("{count} de {total} tareas", { count: number.format(tasks.length), total: number.format(catalog.tasks.length) });
  if (!tasks.length && (phase || query)) {
    const empty = text("div", "", "panel empty-state");
    empty.append(text("p", "Sin tareas que coincidan con los filtros."));
    el("task-list").replaceChildren(empty);
    return;
  }
  updateGroup("task-view", el("task-layout").value || "board");
  if (el("task-layout").value === "list") {
    table("task-list", ["Tarea", "Objetivo", "Fase", "Riesgo", "Estado"], tasks.map((task) => {
      const id = taskLink(task.id);
      id.classList.add("id-pill");
      return [id, task.objective, phaseLabel(task.phase), riskLabel(task.risk), taskBadge(task)];
    }), "Sin tareas para esta selección.", { icon: "tasks", label: "Tareas" });
    el("task-list").querySelector("table")?.classList.add("task-table");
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
    for (const task of expanded ? items : items.slice(0, visibleCount)) column.append(kanbanCard(task));
    if (!items.length) column.append(text("p", "Sin tareas", "plain-empty"));
    if (items.length > visibleCount) {
      const more = button(expanded ? "Mostrar menos" : t("Ver más ({n})", { n: items.length - visibleCount }), () => {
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

function describedList(items, fallback, paths = false) {
  if (!items.length) return text("p", fallback, "plain-empty");
  const list = text("ul", "", paths ? "artifact-list" : "project-bullets");
  for (const entry of items) {
    const row = document.createElement("li");
    row.append(text(paths ? "code" : "span", entry));
    list.append(row);
  }
  return list;
}

function detailValues(properties) {
  const list = text("dl", "", "settings-info task-info");
  for (const [name, value] of properties) list.append(text("dt", name), text("dd", value));
  return list;
}

const lifecycle = [
  ["PLANNED", "Planificada"], ["EXPERIMENTAL", "En curso"], ["IMPLEMENTED", "Implementada"],
  ["TESTED", "Con pruebas"], ["VERIFIED", "Verificada"], ["COMPLETED", "Completada"],
];

function lifecycleIndex(status) {
  if (status === "IN_PROGRESS") return 1;
  return lifecycle.findIndex(([key]) => key === status);
}

function taskHero(catalog, task) {
  const hero = text("section", "", "task-identity panel");
  const top = text("div", "", "task-hero-top");
  const flags = text("div", "", "task-flags");
  const risk = text("span", t("Riesgo {level}", { level: tr(riskLabel(task.risk)).toLowerCase() }), "risk-label");
  risk.dataset.risk = task.risk;
  flags.append(taskBadge(task), risk);
  top.append(text("span", task.id, "id-pill mono"), phaseChip(task.phase), flags);
  const title = text("div", "", "task-title");
  title.append(text("h2", task.objective));
  const current = lifecycleIndex(task.status);
  const stepper = text("ol", "", "task-stepper");
  stepper.setAttribute("aria-label", "Ciclo de vida");
  lifecycle.forEach(([, name], index) => {
    const step = text("li", "", "task-step-item");
    step.dataset.state = current < 0 ? "todo" : index < current ? "done" : index === current ? "current" : "todo";
    if (index === current) step.setAttribute("aria-current", "step");
    const dot = text("span", "", "task-step-dot");
    dot.setAttribute("aria-hidden", "true");
    if (index < current) dot.append(icon("check"));
    step.append(dot, text("span", name, "task-step-label"));
    stepper.append(step);
  });
  const dependents = catalog.tasks.filter((item) => item.dependencies.includes(task.id)).length;
  const facts = text("div", "", "task-hero-facts");
  facts.append(
    taskFact("link", task.dependencies.length, "Dependencias"),
    taskFact("arrow", dependents, "Desbloquea"),
    taskFact("alert", task.blockers.length, "Impedimentos", task.blockers.length ? "warning" : undefined),
    taskFact("check", task.acceptance.length, "Criterios"),
  );
  for (const fact of facts.children) fact.querySelector(".sr-only")?.classList.replace("sr-only", "task-fact-label");
  hero.append(top, title, stepper, facts);
  return hero;
}

function relationGroup(title, tasks, fallback) {
  const group = text("div", "", "relation-group");
  group.append(text("h3", title, "relation-title"));
  if (!tasks.length) {
    group.append(text("p", fallback, "plain-empty"));
    return group;
  }
  for (const item of tasks) {
    const row = taskLink(item.id, "");
    row.className = "relation-row";
    row.append(text("span", item.id, "id-pill mono"), text("span", item.objective || "Fuera de la hoja de ruta", "relation-objective"));
    if (item.status) row.append(taskBadge(item));
    group.append(row);
  }
  return group;
}

function renderWorkItem(catalog, selection, data) {
  const task = catalog.tasks.find((value) => value.id === selection.id);
  el("task-tabs").replaceChildren();
  el("task-context").replaceChildren();
  el("task-tabs").parentElement.hidden = !task;
  if (!task) {
    el("subtitle").textContent = "Tarea fuera de la hoja de ruta incluida";
    const back = document.createElement("a");
    back.className = "button";
    back.href = "#tasks";
    back.append(icon("back"), document.createTextNode("Volver a Tareas"));
    const missing = text("section", "", "panel");
    missing.append(blankState("search", "Tarea no encontrada",
      t("«{id}» no figura en la hoja de ruta incluida. Comprueba el identificador o vuelve al listado.", { id: selection.id }), back));
    el("task-content").replaceChildren(missing);
    return;
  }
  el("subtitle").textContent = task.id + " · " + phaseLabel(task.phase);
  el("task-context").append(taskHero(catalog, task));
  for (const [tab, name] of Object.entries(workTabs)) {
    const link = taskLink(task.id, name, tab);
    if (tab === selection.tab) link.setAttribute("aria-current", "page");
    el("task-tabs").append(link);
  }
  const panels = [];
  if (selection.tab === "summary") {
    const details = text("div", "", "task-details");
    if (task.next_action) {
      const next = text("div", "", "next-step");
      const label = text("div", "");
      label.append(text("span", "Próximo paso", "next-step-label"), text("p", task.next_action));
      next.append(icon("target"), label);
      details.append(next);
    }
    details.append(detailValues([
      ["Fase", phaseLabel(task.phase)], ["Alcance", task.scope],
      ["Estado registrado", taskStates[task.status] || task.status], ["Riesgo", riskLabel(task.risk)],
    ]));
    const criteria = describedList(task.acceptance, "Sin criterios registrados.");
    if (criteria.tagName === "UL") criteria.classList.add("check-list");
    panels.push(
      projectPanel("Datos de la tarea", details, "", "tasks"),
      projectPanel("Criterios de aceptación", criteria, task.acceptance.length
        ? tn(task.acceptance.length, "{n} criterio", "{n} criterios", { n: number.format(task.acceptance.length) }) : "", "check"),
    );
  }
  if (selection.tab === "execution") {
    const dependents = catalog.tasks.filter((item) => item.dependencies.includes(task.id));
    const relations = text("div", "", "task-relations");
    relations.append(
      relationGroup("Depende de", task.dependencies.map((id) => catalog.tasks.find((item) => item.id === id) || { id }), "Sin dependencias."),
      relationGroup("Desbloquea", dependents, "Ninguna tarea depende de esta."),
    );
    panels.push(projectPanel("Dependencias", relations, "", "calendar"));
    const blockers = describedList(task.blockers, "Sin impedimentos registrados.");
    if (blockers.tagName === "UL") blockers.classList.add("warning-list");
    panels.push(projectPanel("Impedimentos", blockers, "", "alert"));
    const events = text("div", "");
    events.id = "work-item-events";
    panels.push(projectPanel("Actividad vinculada", events, "", "activity"));
  }
  if (selection.tab === "evidence") {
    panels.push(
      projectPanel("Verificadores declarados", task.verifiers.length
        ? verifierChips(task.verifiers)
        : blankState("shield", "Sin verificadores", "El plan no declara cómo se comprueba esta tarea."),
      task.verifiers.length ? countLabel(task.verifiers.length, "verificador", "verificadores") : "", "shield"),
      projectPanel("Fuentes declaradas", evidenceList(task.evidence),
        task.evidence.length ? countLabel(task.evidence.length, "fuente", "fuentes") : "", "document"),
    );
  }
  if (selection.tab === "usage") {
    const usage = data?.totals?.usage || {};
    const events = data?.totals?.events || 0;
    const activity = button("", () => jumpToActivity({ task: task.id, scope: "" }), "button");
    activity.append(icon("activity"), document.createTextNode("Ver actividad de la tarea"));
    if (!events && !["input_tokens", "output_tokens"].some((key) => usage[key]?.value)) {
      panels.push(projectPanel("Consumo vinculado", blankState("usage", "Sin telemetría vinculada",
        t("Ningún evento observado menciona {id}. El consumo aparece cuando una sesión registra el identificador de la tarea.", { id: task.id }),
        activity), "", "usage"));
    } else {
      const grid = text("div", "", "metrics task-metrics");
      for (const [key, label] of [["input_tokens", "Entrada"], ["output_tokens", "Salida"]]) {
        grid.append(projectMetric(label, stableAmount(usage[key]?.value), metricNote(usage[key]), {
          symbol: key === "input_tokens" ? "input" : "output",
        }));
      }
      grid.append(projectMetric("Eventos", number.format(events), "Con vínculo explícito a la tarea", { symbol: "activity" }));
      const footer = text("div", "", "task-usage-footer");
      footer.append(activity);
      panels.push(grid, footer);
    }
  }
  if (selection.tab === "history") {
    const checkpoints = catalog.checkpoints.filter((item) => item.phase === task.phase).slice().reverse();
    const history = text("div", "");
    history.id = "work-item-history";
    panels.push(projectPanel("Puntos de control de la fase", history, phaseLabel(task.phase), "calendar"));
    el("task-content").replaceChildren(...panels);
    renderCheckpoints(history.id, checkpoints, { phase: false });
    return;
  }
  if (["summary", "evidence"].includes(selection.tab)) {
    const columns = text("div", "", "project-columns");
    columns.append(...panels);
    el("task-content").replaceChildren(columns);
  } else if (selection.tab === "execution") {
    const columns = text("div", "", "project-columns");
    columns.append(panels[0], panels[1]);
    el("task-content").replaceChildren(columns, panels[2]);
  } else {
    el("task-content").replaceChildren(...panels);
  }
  if (selection.tab === "execution") renderWorkEvents("work-item-events", data?.events || []);
}

function renderWorkEvents(target, events) {
  table(target, ["Hora UTC", "Evento", "Adaptador"], events.slice(0, 10).map((record) => {
    const event = record.event;
    const open = button(kinds[event.event_type] || event.event_type, () => jumpToActivity({
      query: event.event_id, task: event.task_id, scope: "",
    }), "event-button");
    return [text("span", timeLabel(event.timestamp), "mono nowrap"), open, event.source.adapter];
  }), "Sin eventos vinculados en el almacén.");
}

let dayFormat = new Intl.DateTimeFormat(intlLocale, { day: "numeric", month: "short", timeZone: "UTC" });
const sessionKinds = {
  "agent.session.started": "start", "agent.session.observed": "start", "agent.session.completed": "done",
  "agent.session.failed": "error", "agent.session.interrupted": "warning",
  "agent.usage.reported": "usage", "agent.tool.completed": "tool",
};

function durationLabel(from, to) {
  const minutes = Math.max(0, Math.round((new Date(to) - new Date(from)) / 60000));
  if (!Number.isFinite(minutes)) return "—";
  const hours = Math.floor(minutes / 60);
  const parts = minutes < 60 ? [[minutes, "minute"]]
    : hours < 48 ? [[hours, "hour"], ...(minutes % 60 ? [[minutes % 60, "minute"]] : [])]
    : [[Math.round(hours / 24), "day"]];
  // Units follow the chosen language, as dates and numbers do.
  return parts.map(([value, unit]) => new Intl.NumberFormat(intlLocale, { style: "unit", unit, unitDisplay: "short" })
    .format(value)).join(" ");
}

// The API omits empty days, so the axis is rebuilt to show the gaps as zero bars.
function continuousDays(activity, limit = 30) {
  if (!activity.length) return [];
  const counts = new Map(activity.map((day) => [day.date, day.events]));
  const last = new Date(activity.at(-1).date + "T00:00:00Z");
  const first = new Date(activity[0].date + "T00:00:00Z");
  const span = Math.min(limit, Math.round((last - first) / 86400000) + 1);
  return Array.from({ length: span }, (_, index) => {
    const date = new Date(last.getTime() - (span - 1 - index) * 86400000).toISOString().slice(0, 10);
    return { date, events: counts.get(date) || 0 };
  });
}

function metricWithSpark(tile, id, values, tone = "accent") {
  const spark = text("span", "", "metric-spark");
  spark.id = id;
  spark.dataset.tone = tone;
  spark.setAttribute("aria-hidden", "true");
  tile.append(spark);
  return () => sparkline(id, values);
}

const dayMs = 86400000;
const isoDay = (date) => date.toISOString().slice(0, 10);

// Current streak: consecutive active days that end today, or yesterday when
// today has no events yet.
function activeStreak(counts, end) {
  let day = new Date(end);
  if (!counts.get(isoDay(day))) day = new Date(day.getTime() - dayMs);
  let streak = 0;
  while (counts.get(isoDay(day))) {
    streak += 1;
    day = new Date(day.getTime() - dayMs);
  }
  return streak;
}

// A contribution calendar: one column per week (Monday first), one row per
// weekday, coloured in five levels relative to the busiest day.
function renderRhythm(activity) {
  const target = el("development-rhythm");
  const counts = new Map(activity.filter((day) => day.events).map((day) => [day.date, day.events]));
  if (!counts.size) {
    target.replaceChildren(text("p", "Sin eventos en el periodo.", "plain-empty"));
    return;
  }
  const dates = [...counts.keys()].sort();
  const today = new Date(isoDay(new Date()) + "T00:00:00Z");
  const lastActive = new Date(dates.at(-1) + "T00:00:00Z");
  const end = lastActive > today ? lastActive : today;
  const firstActive = new Date(dates[0] + "T00:00:00Z");
  const weekStart = (date) => new Date(date.getTime() - ((date.getUTCDay() + 6) % 7) * dayMs);
  const lastWeek = weekStart(end);
  const spanWeeks = Math.round((lastWeek - weekStart(firstActive)) / (7 * dayMs)) + 1;
  const weeks = Math.min(53, Math.max(26, spanWeeks));
  const firstDay = new Date(lastWeek.getTime() - (weeks - 1) * 7 * dayMs);

  const total = [...counts.values()].reduce((sum, value) => sum + value, 0);
  const peak = Math.max(...counts.values());
  const busiest = dates.reduce((best, date) => (counts.get(date) > counts.get(best) ? date : best), dates[0]);
  const spanDays = Math.round((lastActive - firstActive) / dayMs) + 1;
  const streak = activeStreak(counts, end);
  const stats = text("div", "", "rhythm-stats");
  for (const [label, value] of [
    ["Total", number.format(total)],
    ["Promedio diario", new Intl.NumberFormat(intlLocale, { maximumFractionDigits: 1 }).format(total / spanDays)],
    ["Día más activo", dayFormat.format(new Date(busiest + "T00:00:00Z"))],
    ["Racha actual", tn(streak, "{n} día", "{n} días", { n: number.format(streak) })],
  ]) {
    const stat = text("div", "", "rhythm-stat");
    stat.append(text("span", label), text("strong", value, "numeric"));
    stats.append(stat);
  }

  const grid = text("div", "", "heatmap");
  grid.style.setProperty("--weeks", String(weeks));
  grid.setAttribute("role", "group");
  grid.setAttribute("aria-label", "Ritmo de actividad");
  const monthFormat = new Intl.DateTimeFormat(intlLocale, { month: "short", timeZone: "UTC" });
  const weekdayFormat = new Intl.DateTimeFormat(intlLocale, { weekday: "short", timeZone: "UTC" });
  // A month is named above the first week that starts in it; the partial
  // month at the left edge is named only when it has room for its label.
  const mondays = Array.from({ length: weeks }, (_, week) => new Date(firstDay.getTime() + week * 7 * dayMs));
  const changes = mondays.map((monday, week) => week).filter((week) => week === 0
    || mondays[week].getUTCMonth() !== mondays[week - 1].getUTCMonth());
  changes.forEach((week, index) => {
    const next = changes[index + 1] ?? weeks;
    if (next - week < (week === 0 ? 3 : 2)) return;
    const label = text("span", monthFormat.format(mondays[week]), "heatmap-month");
    label.style.gridColumn = String(week + 2) + " / span " + String(Math.min(3, next - week));
    grid.append(label);
  });
  for (const row of [0, 2, 4]) {
    const label = text("span", weekdayFormat.format(new Date(firstDay.getTime() + row * dayMs)), "heatmap-weekday");
    label.style.gridRow = String(row + 2);
    grid.append(label);
  }
  for (let week = 0; week < weeks; week += 1) {
    for (let row = 0; row < 7; row += 1) {
      const day = new Date(firstDay.getTime() + (week * 7 + row) * dayMs);
      if (day > end) continue;
      const date = isoDay(day);
      const events = counts.get(date) || 0;
      const level = events ? Math.min(4, Math.ceil((events / peak) * 4)) : 0;
      const label = dayFormat.format(day);
      const amount = tn(events, "{n} evento", "{n} eventos", { n: number.format(events) });
      const cell = events ? button("", () => jumpToActivity({ day: date }), "heatmap-day") : text("span", "", "heatmap-day");
      cell.dataset.level = String(level);
      if (date === isoDay(today)) cell.dataset.today = "true";
      cell.style.gridColumn = String(week + 2);
      cell.style.gridRow = String(row + 2);
      cell.style.setProperty("--week", String(week));
      cell.title = label + " · " + amount;
      cell.setAttribute(events ? "aria-label" : "aria-hidden", events ? label + ": " + amount : "true");
      grid.append(cell);
    }
  }
  const scroller = text("div", "", "heatmap-scroll");
  scroller.append(grid);

  const legend = text("div", "", "heatmap-legend");
  const scale = text("span", "", "heatmap-scale");
  scale.setAttribute("aria-hidden", "true");
  for (let level = 0; level <= 4; level += 1) {
    const swatch = text("span", "", "heatmap-day");
    swatch.dataset.level = String(level);
    scale.append(swatch);
  }
  legend.append(
    text("span", tn(counts.size, "{n} día activo", "{n} días activos", { n: number.format(counts.size) }), "heatmap-summary"),
    text("span", "Menos"), scale, text("span", "Más"),
  );
  target.replaceChildren(stats, scroller, legend);
}

function renderEventKinds(events) {
  const counts = new Map();
  for (const record of events) counts.set(record.event.event_type, (counts.get(record.event.event_type) || 0) + 1);
  const rows = [...counts.entries()].sort(([, a], [, b]) => b - a);
  const peak = Math.max(1, ...rows.map(([, count]) => count));
  el("development-kinds-note").textContent = events.length ? t("En los últimos {n} eventos", { n: number.format(events.length) }) : "";
  if (!rows.length) {
    el("development-kinds").replaceChildren(text("p", "Sin eventos observados.", "plain-empty"));
    return;
  }
  const list = text("div", "", "kind-list");
  for (const [kind, count] of rows) {
    const row = button("", () => jumpToActivity({ kind }), "kind-row");
    row.dataset.kind = sessionKinds[kind] || "other";
    const meter = text("span", "", "kind-meter");
    const fill = text("span", "", "kind-fill");
    fill.style.setProperty("--w", (count / peak) * 100 + "%");
    meter.append(fill);
    const name = text("span", "", "kind-name");
    const dot = text("i", "", "kind-dot");
    dot.setAttribute("aria-hidden", "true");
    name.append(dot, kinds[kind] || kind);
    row.append(name, text("strong", number.format(count), "numeric"), meter);
    list.append(row);
  }
  el("development-kinds").replaceChildren(list);
}

function renderSessionCards(sessions) {
  const target = el("development-sessions");
  if (!sessions.length) {
    target.replaceChildren(text("p", "Sin sesiones observadas para esta selección.", "plain-empty"));
    return;
  }
  const peak = Math.max(1, ...sessions.map((item) => item.events));
  const list = text("div", "", "session-cards");
  for (const item of sessions) {
    const card = button("", () => openSession(item), "session-card");
    card.dataset.sessionId = item.id;
    card.dataset.adapter = item.adapter;
    const top = text("span", "", "session-card-top");
    top.append(text("span", item.id, "session-card-id mono"), sessionStatus(item.status));
    const load = text("span", "", "session-load");
    const fill = text("span", "", "session-load-fill");
    fill.style.setProperty("--w", (item.events / peak) * 100 + "%");
    load.append(fill);
    const meta = text("span", "", "session-card-meta");
    if (showsProjectTags() && item.project) meta.append(projectTag(item.project));
    meta.append(
      text("span", item.adapter, "phase-chip"),
      text("span", tn(item.events, "{n} evento", "{n} eventos", { n: number.format(item.events) })),
      text("span", durationLabel(item.first_signal, item.last_signal)),
      text("span", timeLabel(item.last_signal), "mono session-card-time"),
    );
    card.append(top, load, meta);
    list.append(card);
  }
  target.replaceChildren(list);
}

function renderEventFeed(events) {
  const target = el("development-events");
  if (!events.length) {
    target.replaceChildren(text("p", "Sin eventos en el almacén.", "plain-empty"));
    return;
  }
  const feed = text("ol", "", "event-feed");
  for (const record of events.slice(0, 8)) {
    const event = record.event;
    const item = text("li", "", "feed-item");
    item.dataset.kind = event.attributes?.status === "error" ? "error" : sessionKinds[event.event_type] || "other";
    const marker = text("span", "", "feed-marker");
    marker.setAttribute("aria-hidden", "true");
    const body = text("div", "", "feed-body");
    const title = button(kinds[event.event_type] || event.event_type, () => jumpToActivity({
      query: event.event_id, task: event.task_id,
    }), "feed-title");
    const meta = text("span", "", "feed-meta");
    meta.append(text("span", event.session_id || "Sin sesión", "mono"), text("span", event.source.adapter));
    if (record.measurement_value !== null) meta.append(text("span", measure(record), "feed-measure"));
    body.append(title, meta);
    item.append(marker, body, text("time", timeLabel(event.timestamp), "feed-time mono"));
    feed.append(item);
  }
  target.replaceChildren(feed);
}

function renderDevelopment(data, latest) {
  const { totals, events } = data;
  const sessions = latest.sessions;
  const completed = sessions.filter((item) => item.status === "COMPLETED").length;
  const tokens = Number(totals.input_tokens || 0) + Number(totals.output_tokens || 0);
  const eventsTile = projectMetric("Eventos observados", number.format(totals.events), "", { symbol: "activity" });
  const tokensTile = projectMetric("Tokens", stableAmount(String(tokens)), "Entrada y salida", { href: "#usage", tone: "positive", symbol: "usage" });
  const draws = [
    metricWithSpark(eventsTile, "development-events-spark", continuousDays(data.activity || []).map((day) => day.events)),
    metricWithSpark(tokensTile, "development-tokens-spark", (data.usage_activity || [])
      .map((day) => Number(day.input_tokens || 0) + Number(day.output_tokens || 0)), "positive"),
  ];
  el("development-metrics").replaceChildren(
    eventsTile,
    projectMetric("Sesiones", number.format(sessions.length),
      tn(completed, "{n} completada", "{n} completadas", { n: number.format(completed) }), { href: "#sessions", symbol: "sessions" }),
    tokensTile,
    projectMetric("Eventos con error", number.format(totals.errors), "", {
      tone: totals.errors ? "error" : undefined, symbol: "alert",
    }),
  );
  for (const draw of draws) draw();
  renderRhythm(data.activity || []);
  renderEventKinds(events);
  renderSessionCards(sessions.slice(0, 6));
  renderEventFeed(events);
}

let qualityFilter = "";
let qualityTool = "";
const toolFamilies = [
  [/clippy/i, "Clippy"], [/benchmark/i, "Benchmarks"], [/cargo/i, "Cargo"],
  [/pytest|vitest|npm/i, "Pruebas Python y JS"], [/playwright|chromium/i, "Navegador"],
  [/osv/i, "OSV"], [/gitleaks/i, "Gitleaks"], [/^adk|powershell|posix/i, "ADK nativo"],
  [/agentic|control/i, "Agentic Discipline"], [/package/i, "Empaquetado"],
];

function toolFamily(tool) {
  return toolFamilies.find(([pattern]) => pattern.test(tool))?.[1] || "Otras";
}

function runDay(run) {
  return run.timestamp ? run.timestamp.slice(0, 10) : null;
}

function qualityRing(passed, total) {
  const figure = text("figure", "", "quality-ring");
  const share = total ? (passed / total) * 100 : 0;
  const svg = document.createElementNS(svgNamespace, "svg");
  svg.setAttribute("viewBox", "0 0 42 42");
  svg.setAttribute("aria-hidden", "true");
  for (const [className, dash] of [["ring-track", null], ["ring-value", share]]) {
    const circle = document.createElementNS(svgNamespace, "circle");
    for (const [name, value] of [["cx", 21], ["cy", 21], ["r", 15.9155], ["class", className]]) circle.setAttribute(name, value);
    if (dash !== null) {
      circle.setAttribute("stroke-dasharray", dash + " " + (100 - dash));
      circle.setAttribute("stroke-dashoffset", "25");
    }
    svg.append(circle);
  }
  const caption = text("figcaption", "", "quality-ring-center");
  caption.append(text("strong", total ? Math.round(share) + " %" : "—"), text("span", t("{count} de {total}", { count: number.format(passed), total: number.format(total) })));
  figure.append(svg, caption);
  return figure;
}

function qualityCallout(tone, title, run) {
  const box = text("div", "", "quality-callout");
  box.dataset.tone = tone;
  box.append(icon(tone === "error" ? "alert" : "check"));
  const body = text("div", "");
  body.append(text("span", title, "quality-callout-label"));
  if (run) {
    body.append(text("strong", run.observed || run.id));
    body.append(text("span", run.id + " · " + run.tool + (run.timestamp ? " · " + timeLabel(run.timestamp) : ""), "quality-callout-meta"));
  } else {
    body.append(text("strong", "Todas las ejecuciones terminaron con código 0."));
  }
  box.append(body);
  return box;
}

function renderQualityHealth(runs) {
  const passed = runs.filter((run) => run.exit_code === 0).length;
  const ordered = runs.slice().sort((a, b) => String(b.timestamp).localeCompare(String(a.timestamp)));
  const failure = ordered.find((run) => run.exit_code !== 0);
  const content = text("div", "", "quality-health");
  const summary = text("div", "", "quality-health-summary");
  summary.append(qualityRing(passed, runs.length));
  const facts = text("dl", "", "quality-facts");
  for (const [label, value] of [
    ["Correctas", number.format(passed)],
    ["Fallidas", number.format(runs.length - passed)],
    ["Última", ordered[0]?.timestamp ? timeLabel(ordered[0].timestamp) : "—"],
  ]) facts.append(text("dt", label), text("dd", value));
  summary.append(facts);
  content.append(summary, failure ? qualityCallout("error", "Último fallo", failure) : qualityCallout("positive", "Sin fallos registrados"));
  el("quality-health").replaceChildren(content);
}

function renderQualityTools(runs) {
  const families = new Map();
  for (const run of runs) {
    const name = toolFamily(run.tool);
    const entry = families.get(name) || { name, passed: 0, failed: 0, last: "" };
    entry[run.exit_code === 0 ? "passed" : "failed"] += 1;
    if (String(run.timestamp) > entry.last) entry.last = String(run.timestamp);
    families.set(name, entry);
  }
  const rows = [...families.values()].sort((a, b) => (b.passed + b.failed) - (a.passed + a.failed) || a.name.localeCompare(b.name));
  if (!rows.length) {
    el("quality-tools").replaceChildren(text("p", "Sin ejecuciones registradas.", "plain-empty"));
    return;
  }
  const peak = Math.max(...rows.map((row) => row.passed + row.failed));
  const list = text("div", "", "tool-list");
  for (const row of rows) {
    const total = row.passed + row.failed;
    const item = button("", () => {
      qualityTool = qualityTool === row.name ? "" : row.name;
      renderQuality(projectCatalog);
      el("quality-runs").scrollIntoView({ block: "nearest", behavior: "smooth" });
    }, "tool-row");
    item.setAttribute("aria-pressed", String(qualityTool === row.name));
    const name = text("span", row.name, "tool-name");
    const count = text("span", "", "tool-count");
    count.append(text("strong", number.format(total), "numeric"), text("span", total === 1 ? " ejecución" : " ejecuciones"));
    const bar = text("span", "", "tool-bar");
    bar.style.setProperty("--w", (total / peak) * 100 + "%");
    for (const [key, value] of [["passed", row.passed], ["failed", row.failed]]) {
      if (!value) continue;
      const segment = text("span", "", "tool-segment");
      segment.dataset.result = key;
      segment.style.flexGrow = String(value);
      bar.append(segment);
    }
    item.title = t("{name}: {passed} correctas, {failed} fallidas", { name: tr(row.name), passed: row.passed, failed: row.failed });
    item.append(name, count, bar);
    list.append(item);
  }
  el("quality-tools").replaceChildren(list);
}

function verifierChips(verifiers) {
  const chips = text("div", "", "verifier-chips");
  for (const verifier of verifiers) chips.append(text("span", verifier, "verifier-chip"));
  if (!verifiers.length) chips.append(text("span", "—", "muted"));
  return chips;
}

function renderQuality(catalog) {
  const runs = catalog.runs;
  const successful = runs.filter((run) => run.exit_code === 0).length;
  const failed = runs.length - successful;
  const criteria = catalog.tasks.reduce((sum, item) => sum + item.acceptance.length, 0);
  const withCriteria = catalog.tasks.filter((item) => item.acceptance.length).length;
  const perDay = new Map();
  for (const run of runs) if (runDay(run)) perDay.set(runDay(run), (perDay.get(runDay(run)) || 0) + 1);
  const runsTile = projectMetric("Ejecuciones", number.format(runs.length), "", { symbol: "shield" });
  const drawSpark = metricWithSpark(runsTile, "quality-runs-spark",
    continuousDays([...perDay.entries()].sort().map(([date, events]) => ({ date, events }))).map((day) => day.events));
  el("quality-metrics").replaceChildren(
    runsTile,
    projectMetric("Tasa de éxito", runs.length ? Math.round((successful / runs.length) * 100) + " %" : "—",
      t("{n} con código 0", { n: number.format(successful) }), { tone: "positive", symbol: "check" }),
    projectMetric("Fallidas", number.format(failed), failed ? "Código distinto de 0" : "", {
      tone: failed ? "error" : undefined, symbol: "alert",
    }),
    projectMetric("Criterios declarados", number.format(criteria), t("En {n} tareas", { n: number.format(withCriteria) }), { symbol: "tasks" }),
  );
  drawSpark();
  renderQualityHealth(runs);
  renderQualityTools(runs);

  for (const control of el("quality-filter").querySelectorAll("button")) {
    const count = { "": runs.length, zero: successful, nonzero: failed }[control.value];
    control.querySelector(".numeric").textContent = number.format(count);
  }
  updateGroup("quality-filter", qualityFilter);
  const scoped = runs.filter((item) => (!qualityFilter || (item.exit_code === 0) === (qualityFilter === "zero"))
    && (!qualityTool || toolFamily(item.tool) === qualityTool));
  el("quality-tool-filter").hidden = !qualityTool;
  el("quality-tool-name").textContent = qualityTool;
  const visibleRuns = qualityRows("runs", scoped.slice().reverse());
  table("quality-runs", ["Resultado", "Ejecución", "Resultado observado", "Fecha UTC"], visibleRuns.map((item) => {
    const run = text("div", "", "run-cell");
    run.append(text("span", item.id, "mono run-id"), text("span", item.tool, "run-tool"));
    return [
      statusTag(item.exit_code === 0 ? "Correcta" : t("Código {code}", { code: item.exit_code }), item.exit_code === 0 ? "positive" : "error"),
      run, text("span", item.observed, "run-observed"),
      text("span", item.timestamp ? timeLabel(item.timestamp) : "—", "mono nowrap"),
    ];
  }), "Sin ejecuciones para este filtro.");
  el("quality-runs").querySelector("table")?.classList.add("runs-table");

  const visibleCriteria = qualityRows("criteria", catalog.tasks);
  table("quality-criteria", ["Tarea", "Criterios", "Verificadores", "Estado del plan"], visibleCriteria.map((task) => {
    const cell = text("div", "", "criteria-task");
    const id = taskLink(task.id, task.id, "evidence");
    id.classList.add("id-pill");
    cell.append(id, text("span", task.objective, "criteria-objective"));
    return [cell, number.format(task.acceptance.length), verifierChips(task.verifiers), taskBadge(task)];
  }), "Sin requisitos de verificación.", { numeric: [1] });
  el("quality-criteria").querySelector("table")?.classList.add("criteria-table");
}

function qualityRows(section, items) {
  const visibleCount = 8;
  const control = el("quality-more-" + section);
  const expanded = qualityExpanded.has(section);
  control.hidden = items.length <= visibleCount;
  control.setAttribute("aria-expanded", String(expanded));
  control.textContent = expanded ? "Mostrar menos" : t("Ver todas ({n})", { n: items.length });
  return expanded ? items : items.slice(0, visibleCount);
}

function countLabel(count, one, many) {
  return number.format(count) + " " + tr(count === 1 ? one : many);
}

function evidenceList(paths) {
  if (!paths.length) return blankState("document", "Sin fuentes", "El plan no enlaza artefactos para esta tarea.");
  const list = text("ul", "", "evidence-list");
  for (const path of paths) {
    const row = document.createElement("li");
    const name = path.split("/").filter(Boolean).pop() || path;
    const where = path.slice(0, Math.max(0, path.length - name.length)).replace(/\/$/, "");
    const label = text("div", "", "evidence-path");
    label.append(text("span", name, "evidence-name mono"));
    if (where) label.append(text("span", where, "evidence-dir mono"));
    row.title = path;
    row.append(icon(/\.[a-z0-9]+$/i.test(name) ? "document" : "storage", "evidence-icon"), label);
    list.append(row);
  }
  return list;
}

let checkpointDate = new Intl.DateTimeFormat(intlLocale, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });

function checkpointDay(value) {
  const date = value ? new Date(value + "T00:00:00Z") : null;
  return date && !Number.isNaN(date.getTime()) ? checkpointDate.format(date) : value || "Sin fecha";
}

function renderCheckpoints(target, checkpoints, { phase = true } = {}) {
  if (!checkpoints.length) {
    el(target).replaceChildren(blankState("calendar", "Sin puntos de control",
      "Todavía no se ha registrado ningún punto de control en esta selección."));
    return;
  }
  const list = text("ol", "", "checkpoint-timeline");
  checkpoints.forEach((item, index) => {
    const entry = text("li", "", "checkpoint");
    entry.dataset.tone = taskTone(item);
    const latest = index === 0 && checkpoints.length > 1;
    if (latest) entry.dataset.latest = "true";
    const marker = text("span", "", "checkpoint-marker");
    marker.setAttribute("aria-hidden", "true");
    if (entry.dataset.tone === "positive") marker.append(icon("check"));
    const head = text("div", "", "checkpoint-head");
    head.append(text("span", item.id, "id-pill mono"));
    if (phase) head.append(phaseChip(item.phase));
    head.append(taskBadge(item));
    if (latest) head.append(text("span", "Más reciente", "checkpoint-latest"));
    const date = text("time", checkpointDay(item.date), "checkpoint-date");
    if (item.date) date.dateTime = item.date;
    head.append(date);
    const body = text("div", "", "checkpoint-body");
    body.append(head, text("p", item.summary || "Sin resumen registrado.", "checkpoint-summary"));
    entry.append(marker, body);
    list.append(entry);
  });
  el(target).replaceChildren(list);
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
    line.dataset.column = taskColumn(task);
    const id = taskLink(task.id);
    id.classList.add("id-pill");
    const body = text("div", "", "improvement-body");
    body.append(text("h3", task.objective));
    if (risks) {
      const blockers = describedList(task.blockers, "");
      if (blockers.tagName === "UL") blockers.classList.add("warning-list");
      body.append(blockers);
    } else {
      const next = text("p", "", "improvement-next");
      next.append(icon("target"), text("span", task.next_action));
      body.append(next);
    }
    const meta = text("div", "", "improvement-meta");
    const risk = text("span", riskLabel(task.risk), "risk-label");
    risk.dataset.risk = task.risk;
    meta.append(phaseChip(task.phase), risk, taskBadge(task));
    line.append(id, body, meta);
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
  for (const control of el("task-view").querySelectorAll("button")) {
    control.addEventListener("click", () => {
      el("task-layout").value = control.value;
      el("task-layout").dispatchEvent(new Event("change"));
    });
  }
  el("task-clear").addEventListener("click", () => {
    fieldValue("task-search");
    fieldValue("task-phase");
    saveViewFields();
    if (projectCatalog) renderTaskBoard(projectCatalog);
    el("task-search").focus();
  });
  for (const control of el("quality-filter").querySelectorAll("button")) {
    control.addEventListener("click", () => {
      qualityFilter = control.value;
      if (projectCatalog) renderQuality(projectCatalog);
    });
  }
  el("quality-tool-clear").addEventListener("click", () => {
    qualityTool = "";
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

window.addEventListener("observer-language", () => {
  dayFormat = new Intl.DateTimeFormat(intlLocale, { day: "numeric", month: "short", timeZone: "UTC" });
  checkpointDate = new Intl.DateTimeFormat(intlLocale, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
});

// ---------- Projects ----------
// Telemetry can come from many projects; the roadmap belongs to one of them.
const projectHues = [221, 262, 158, 24, 336, 192, 290];
const planViews = ["planning", "tasks", "task", "quality", "improvements"];

function hashHue(id) {
  let hash = 0;
  for (const char of id) hash = (hash * 31 + char.codePointAt(0)) >>> 0;
  return hash % projectHues.length;
}

// Pinned, hidden and colour choices live in this browser only; the store is read-only.
function projectPreferences() {
  try {
    const saved = JSON.parse(localStorage.getItem("observer-projects") || "{}");
    return {
      pinned: Array.isArray(saved.pinned) ? saved.pinned.filter((id) => typeof id === "string") : [],
      hidden: Array.isArray(saved.hidden) ? saved.hidden.filter((id) => typeof id === "string") : [],
      colors: saved.colors && typeof saved.colors === "object" ? saved.colors : {},
    };
  } catch {
    return { pinned: [], hidden: [], colors: {} };
  }
}

function updateProjectPreferences(change) {
  const preferences = projectPreferences();
  change(preferences);
  localStorage.setItem("observer-projects", JSON.stringify(preferences));
  renderProjectSwitcher();
  if (currentView === "projects") renderProjectsPage(projectStats);
}

function toggleProjectPreference(list, id) {
  updateProjectPreferences((preferences) => {
    preferences[list] = preferences[list].includes(id)
      ? preferences[list].filter((known) => known !== id) : [...preferences[list], id];
  });
}

function chosenColor(id) {
  const slot = projectPreferences().colors[id];
  return Number.isInteger(slot) && slot >= 0 && slot < projectHues.length ? slot : undefined;
}

// A chosen colour wins. Otherwise each known project takes its hashed colour,
// or the next one still free, so two projects never share a colour while
// there are colours left. Chosen colours stay out of this sharing, so picking
// one never moves the colour of another project.
function projectHue(id) {
  if (chosenColor(id) !== undefined) return projectHues[chosenColor(id)];
  const taken = new Map();
  for (const known of knownProjects()) {
    let slot = hashHue(known);
    for (let step = 0; step < projectHues.length && [...taken.values()].includes(slot); step += 1) {
      slot = (slot + 1) % projectHues.length;
    }
    taken.set(known, slot);
  }
  return projectHues[taken.get(id) ?? hashHue(id)];
}

function projectInitials(id) {
  const words = id.split(/[-_.:\s]+/).filter(Boolean);
  return (words.length > 1 ? words[0][0] + words[1][0] : id.slice(0, 2)).toUpperCase();
}

function fillAvatar(avatar, id) {
  if (id) {
    avatar.textContent = projectInitials(id);
    avatar.style.setProperty("--project-hue", String(projectHue(id)));
    delete avatar.dataset.all;
  } else {
    avatar.replaceChildren(icon("overview"));
    avatar.style.removeProperty("--project-hue");
    avatar.dataset.all = "true";
  }
}

function projectAvatar(id) {
  const avatar = text("span", "", "project-avatar");
  avatar.setAttribute("aria-hidden", "true");
  avatar.setAttribute("translate", "no");
  fillAvatar(avatar, id);
  return avatar;
}

function projectTag(id) {
  if (!id) return text("span", "—", "event-meta");
  const tag = text("span", id, "project-tag");
  tag.setAttribute("translate", "no");
  tag.style.setProperty("--project-hue", String(projectHue(id)));
  return tag;
}

function knownProjects() {
  const ids = new Set(context?.projects || []);
  if (projectCatalog?.id) ids.add(projectCatalog.id);
  return [...ids].sort((a, b) => a.localeCompare(b));
}

// The projects offered in the switcher: pinned first, hidden ones left out
// unless one of them is the project in use.
function switcherProjects() {
  const { pinned, hidden } = projectPreferences();
  return knownProjects().filter((id) => id === project || !hidden.includes(id))
    .sort((a, b) => Number(pinned.includes(b)) - Number(pinned.includes(a)));
}

// The roadmap shows for its own project, and with "all projects" only while it
// is the one project there is.
function planInScope() {
  return !projectCatalog || project === projectCatalog.id || (!project && knownProjects().length <= 1);
}

function showsProjectTags() {
  return !project && knownProjects().length > 1;
}

function chooseProject(value) {
  if (el("project-menu").matches(":popover-open")) el("project-menu").hidePopover();
  if (value === project) return;
  fieldValue("project", value);
  el("project").dispatchEvent(new Event("change"));
}

function projectNote(id) {
  return id === projectCatalog?.id ? "Con hoja de ruta" : "Solo telemetría";
}

function projectChoice(value, className) {
  const choice = button("", () => chooseProject(value), className);
  const identity = text("span", "", "project-choice-text");
  const name = text("strong", value || "Todos los proyectos");
  if (value) name.setAttribute("translate", "no");
  const count = knownProjects().length;
  identity.append(name, text("small", value ? projectNote(value)
    : tn(count, "{n} proyecto", "{n} proyectos", { n: number.format(count) })));
  choice.append(projectAvatar(value), identity);
  return choice;
}

function renderProjectSwitcher() {
  const projects = switcherProjects();
  fillAvatar(el("project-avatar"), project);
  el("project-name").textContent = project || "Todos";
  el("project-name").setAttribute("translate", project ? "no" : "yes");
  el("project-control").dataset.single = String(projects.length <= 1 && !project);
  el("project-options").replaceChildren(...["", ...projects].map((value) => {
    const option = projectChoice(value, "project-option");
    option.setAttribute("role", "option");
    option.setAttribute("aria-selected", String(value === project));
    if (value === project) option.append(icon("check", "project-check"));
    return option;
  }));
}

function placeProjectMenu() {
  const box = el("project-button").getBoundingClientRect();
  const menu = el("project-menu");
  const width = Math.max(box.width, 248);
  menu.style.left = Math.min(box.left, innerWidth - width - 8) + "px";
  menu.style.top = box.bottom + 6 + "px";
  menu.style.width = width + "px";
}

function wireProjectSwitcher() {
  const menu = el("project-menu");
  menu.addEventListener("toggle", (event) => {
    const open = event.newState === "open";
    el("project-button").setAttribute("aria-expanded", String(open));
    if (!open) return;
    placeProjectMenu();
    (menu.querySelector("[aria-selected='true']") || menu.querySelector(".project-option"))?.focus();
  });
  menu.addEventListener("keydown", (event) => {
    const options = [...menu.querySelectorAll(".project-option")];
    const index = options.indexOf(document.activeElement);
    const next = { ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: options.length - 1 }[event.key];
    if (next === undefined || !options.length) return;
    event.preventDefault();
    options[(next + options.length) % options.length].focus();
  });
  window.addEventListener("resize", () => {
    if (menu.matches(":popover-open")) placeProjectMenu();
  });
  el("manage-projects").addEventListener("click", () => menu.hidePopover());
  el("projects-search").addEventListener("input", renderProjectsList);
  el("projects-order").addEventListener("change", renderProjectsList);
  for (const choice of el("projects-filter").querySelectorAll("button")) {
    choice.addEventListener("click", () => {
      projectsFilter = choice.value;
      for (const other of el("projects-filter").querySelectorAll("button")) {
        other.setAttribute("aria-pressed", String(other === choice));
      }
      renderProjectsList();
    });
  }
}

// Pinned projects lead, then the most recently active ones.
async function readPortfolio(signal) {
  if (knownProjects().length <= 1) return null;
  const { pinned } = projectPreferences();
  const entries = await readProjectStats(switcherProjects().slice(0, 24), signal);
  const last = (entry) => entry.page.activity.at(-1)?.date || "";
  return entries.sort((a, b) => Number(pinned.includes(b.id)) - Number(pinned.includes(a.id))
    || last(b).localeCompare(last(a)) || a.id.localeCompare(b.id)).slice(0, 12);
}

function readProjectStats(ids, signal) {
  const from = dayFromPeriod();
  return Promise.all(ids.map(async (id) => ({
    id, page: await get("dashboard", { include_sessions: false, project: id, from }, signal),
  })));
}

function renderPortfolio(entries) {
  const target = el("project-summary");
  if (!entries) {
    target.replaceChildren();
    return;
  }
  const grid = text("div", "", "portfolio");
  const draws = [];
  entries.forEach(({ id, page }, index) => {
    const card = button("", () => chooseProject(id), "portfolio-card");
    card.style.setProperty("--project-hue", String(projectHue(id)));
    card.setAttribute("aria-label", id);
    const head = text("span", "", "portfolio-head");
    const name = text("span", "", "portfolio-name");
    const last = page.activity.at(-1)?.date;
    const title = text("strong", id);
    title.setAttribute("translate", "no");
    name.append(title, text("small", last
      ? t("Última actividad {date}", { date: dayFormat.format(new Date(last + "T00:00:00Z")) }) : "Sin actividad"));
    head.append(projectAvatar(id), name);
    if (id === projectCatalog?.id) head.append(text("span", "Hoja de ruta", "portfolio-badge"));
    const spark = text("span", "", "metric-spark portfolio-spark");
    spark.id = "portfolio-spark-" + index;
    spark.setAttribute("aria-hidden", "true");
    draws.push(() => sparkline(spark.id, continuousDays(page.activity, 14).map((day) => day.events)));
    const usage = page.totals.usage || {};
    const tokens = Number(usage.input_tokens?.value || 0) + Number(usage.output_tokens?.value || 0);
    const stats = text("span", "", "portfolio-stats");
    for (const [label, value, tone] of [
      ["Eventos", number.format(page.totals.events)],
      ["Tokens", stableAmount(String(tokens))],
      ["Errores", number.format(page.totals.errors), page.totals.errors ? "error" : ""],
    ]) {
      const stat = text("span", "", "portfolio-stat");
      const amount = text("strong", value, "numeric");
      if (tone) amount.dataset.tone = tone;
      stat.append(text("small", label), amount);
      stats.append(stat);
    }
    card.append(head, spark, stats);
    if (id === projectCatalog?.id) {
      const plan = text("span", "", "portfolio-plan");
      plan.append(text("small", "Tareas con pruebas o completadas"), phaseProgress(projectCatalog.tasks));
      card.append(plan);
    }
    grid.append(card);
  });
  target.replaceChildren(projectPanel("Proyectos", grid,
    tn(entries.length, "{n} proyecto con telemetría", "{n} proyectos con telemetría", { n: number.format(entries.length) }), "cube"));
  for (const draw of draws) draw();
}

function renderProjectGate() {
  const all = !project;
  const list = text("div", "", "gate-projects");
  for (const id of switcherProjects().filter((known) => known !== project)) {
    const choice = projectChoice(id, "gate-project");
    if (id === projectCatalog?.id) choice.dataset.plan = "true";
    choice.append(icon("arrow", "gate-arrow"));
    list.append(choice);
  }
  const state = blankState(all ? "cube" : "document",
    all ? "Elige un proyecto" : "Este proyecto no tiene hoja de ruta",
    all ? "La planificación, las tareas y la calidad pertenecen a un proyecto concreto. Elige cuál quieres ver."
      : t("«{id}» solo envía telemetría. Su actividad está en Desarrollo, Consumo y Sesiones; la hoja de ruta pertenece a otro proyecto.", { id: project }));
  state.classList.add("project-gate-state");
  state.append(list);
  el("project-gate-content").replaceChildren(state);
}

function setProjectGate(panel, gated) {
  panel.classList.toggle("is-gated", gated);
  el("project-gate").hidden = !gated;
  if (gated) renderProjectGate();
}

// ---------- Project management ----------
let projectStats = [];
let projectsFilter = "all";
let colorTarget;

function projectSummary(page) {
  const usage = page.totals.usage || {};
  return {
    events: page.totals.events,
    errors: page.totals.errors,
    tokens: Number(usage.input_tokens?.value || 0) + Number(usage.output_tokens?.value || 0),
    last: page.activity.at(-1)?.date || "",
  };
}

function renderProjectsPage(stats) {
  projectStats = stats;
  const { hidden } = projectPreferences();
  const weekAgo = new Date(Date.now() - 6 * 86400000).toISOString().slice(0, 10);
  const active = stats.filter(({ page }) => projectSummary(page).last >= weekAgo).length;
  el("projects-metrics").replaceChildren(
    projectMetric("Proyectos", number.format(knownProjects().length), "Con telemetría o con hoja de ruta", { symbol: "folder" }),
    projectMetric("Con hoja de ruta", number.format(projectCatalog?.id ? 1 : 0), projectCatalog?.id || "", { symbol: "target", tone: "positive" }),
    projectMetric("Activos esta semana", number.format(active), "Últimos 7 días", { symbol: "activity" }),
    projectMetric("Ocultos", number.format(knownProjects().filter((id) => hidden.includes(id)).length), "Fuera del selector", { symbol: "eye-off" }),
  );
  renderProjectsList();
}

function iconToggle(symbol, label, pressed, action) {
  const control = button("", action, "icon-button project-action");
  control.append(icon(symbol));
  control.setAttribute("aria-label", label);
  control.title = label;
  control.setAttribute("aria-pressed", String(pressed));
  return control;
}

function renderProjectsList() {
  const target = el("projects-list");
  const { pinned, hidden } = projectPreferences();
  const query = el("projects-search").value.trim().toLowerCase();
  const order = el("projects-order").value;
  const rows = projectStats.map(({ id, page }) => ({ id, page, ...projectSummary(page) }))
    .filter(({ id }) => (!query || id.toLowerCase().includes(query)) && {
      all: true, pinned: pinned.includes(id), plan: id === projectCatalog?.id, hidden: hidden.includes(id),
    }[projectsFilter])
    .sort((a, b) => Number(pinned.includes(b.id)) - Number(pinned.includes(a.id))
      || (order === "events" ? b.events - a.events : order === "name" ? a.id.localeCompare(b.id)
        : b.last.localeCompare(a.last) || a.id.localeCompare(b.id)));
  if (!rows.length) {
    target.replaceChildren(blankState("folder", projectStats.length ? "Ningún proyecto coincide" : "Todavía no hay proyectos",
      projectStats.length ? "Prueba con otro nombre o cambia el filtro." : "Aparecerán aquí cuando lleguen eventos con project_id."));
    return;
  }
  const list = text("div", "", "project-rows");
  const draws = [];
  rows.forEach(({ id, page, events, errors, tokens, last }, index) => {
    const row = text("div", "", "project-row");
    row.style.setProperty("--project-hue", String(projectHue(id)));
    if (hidden.includes(id)) row.dataset.hidden = "true";
    const identity = text("div", "", "project-row-identity");
    const names = text("div", "", "project-row-names");
    const title = text("div", "", "project-row-title");
    const name = text("strong", id);
    name.setAttribute("translate", "no");
    title.append(name);
    if (id === projectCatalog?.id) title.append(text("span", "Hoja de ruta", "portfolio-badge"));
    if (id === project) title.append(text("span", "En uso", "project-badge"));
    if (hidden.includes(id)) title.append(text("span", "Oculto", "project-badge"));
    names.append(title, text("small", (last ? t("Última actividad {date}", { date: dayFormat.format(new Date(last + "T00:00:00Z")) }) : tr("Sin actividad"))
      + " · " + tr(projectNote(id))));
    identity.append(projectAvatar(id), names);
    const spark = text("span", "", "metric-spark portfolio-spark project-row-spark");
    spark.id = "project-row-spark-" + index;
    spark.setAttribute("aria-hidden", "true");
    draws.push(() => sparkline(spark.id, continuousDays(page.activity, 14).map((day) => day.events)));
    const stats = text("div", "", "portfolio-stats project-row-stats");
    for (const [label, value, tone] of [
      ["Eventos", number.format(events)], ["Tokens", stableAmount(String(tokens))],
      ["Errores", number.format(errors), errors ? "error" : ""],
    ]) {
      const stat = text("span", "", "portfolio-stat");
      const amount = text("strong", value, "numeric");
      if (tone) amount.dataset.tone = tone;
      stat.append(text("small", label), amount);
      stats.append(stat);
    }
    const actions = text("div", "", "project-row-actions");
    const open = button("Abrir", () => {
      chooseProject(id);
      location.hash = "#overview";
    }, "button project-open");
    const color = button("", () => openColorPicker(id, color), "icon-button project-action project-swatch");
    color.setAttribute("aria-label", t("Color de {id}", { id }));
    color.title = tr("Cambiar color");
    color.append(text("span", "", "project-swatch-dot"));
    actions.append(
      iconToggle("pin", pinned.includes(id) ? "Dejar de fijar" : "Fijar arriba", pinned.includes(id), () => toggleProjectPreference("pinned", id)),
      iconToggle(hidden.includes(id) ? "eye-off" : "eye", hidden.includes(id) ? "Mostrar en el selector" : "Ocultar del selector",
        hidden.includes(id), () => toggleProjectPreference("hidden", id)),
      color, open,
    );
    row.append(identity, spark, stats, actions);
    list.append(row);
  });
  target.replaceChildren(list);
  for (const draw of draws) draw();
}

function colorPicker() {
  let picker = el("project-colors");
  if (picker) return picker;
  picker = text("div", "", "project-colors");
  picker.id = "project-colors";
  picker.popover = "auto";
  picker.setAttribute("role", "dialog");
  picker.setAttribute("aria-label", "Color del proyecto");
  document.body.append(picker);
  return picker;
}

function openColorPicker(id, opener) {
  const picker = colorPicker();
  colorTarget = id;
  const current = chosenColor(id);
  const choices = projectHues.map((hue, slot) => {
    const choice = button("", () => {
      updateProjectPreferences((preferences) => { preferences.colors[colorTarget] = slot; });
      picker.hidePopover();
    }, "project-color");
    choice.style.setProperty("--project-hue", String(hue));
    choice.setAttribute("aria-label", t("Color {n}", { n: slot + 1 }));
    choice.setAttribute("aria-pressed", String(projectHue(id) === hue));
    return choice;
  });
  const automatic = button("Automático", () => {
    updateProjectPreferences((preferences) => { delete preferences.colors[colorTarget]; });
    picker.hidePopover();
  }, "ghost project-color-auto");
  automatic.setAttribute("aria-pressed", String(current === undefined));
  const swatches = text("div", "", "project-color-grid");
  swatches.append(...choices);
  picker.replaceChildren(text("strong", "Color del proyecto", "project-colors-title"), swatches, automatic);
  picker.showPopover();
  const box = opener.getBoundingClientRect();
  picker.style.top = box.bottom + 6 + "px";
  picker.style.left = Math.max(8, Math.min(box.right - picker.offsetWidth, innerWidth - picker.offsetWidth - 8)) + "px";
  picker.querySelector("[aria-pressed='true']")?.focus();
}
