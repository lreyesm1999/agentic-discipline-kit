// ADK_BROWSER_BINARY points to the built adk executable. Playwright is a dev dependency.
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { createInterface } = require("node:readline");
const { once } = require("node:events");
const { chromium } = require(process.env.ADK_PLAYWRIGHT_MODULE || "playwright");

const binary = process.env.ADK_BROWSER_BINARY;
const screenshots = process.env.ADK_BROWSER_SCREENSHOTS;
const executablePath = process.env.ADK_CHROMIUM;
// On a Windows host whose build lives in WSL, ADK_BROWSER_WSL names the distribution: the Linux
// binary runs through wsl.exe and the scratch files stay inside that distribution.
const wsl = process.env.ADK_BROWSER_WSL;
const share = wsl ? "\\\\wsl.localhost\\" + wsl : "";
const root = mkdtempSync(path.join(wsl ? path.join(share, "tmp") : os.tmpdir(), "adk-browser-"));
const optional = { timeout: 10000 };
const children = [];

function native(value) {
  return wsl && value.startsWith(share) ? value.slice(share.length).replaceAll("\\", "/") : value;
}

function command(args) {
  return wsl ? ["wsl.exe", ["-d", wsl, "--cd", "/", "--exec", binary, ...args.map(native)]] : [binary, args];
}

function run(directory, ...args) {
  const [program, list] = command(["--data-dir", directory, ...args]);
  return execFileSync(program, list, { encoding: "utf8" });
}

async function start(directory, ...args) {
  const [program, list] = command(["--data-dir", directory, "ui", "--no-open", ...args]);
  const child = spawn(program, list, {
    stdio: ["ignore", "pipe", "inherit"], windowsHide: true,
  });
  children.push(child);
  const lines = createInterface({ input: child.stdout });
  const [url] = await once(lines, "line", { signal: AbortSignal.timeout(10000) });
  assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/#[a-f0-9]{64}$/);
  await listening(Number(new URL(url).port));
  return { child, url };
}

// Through wsl.exe the port reaches the host a moment after the address is printed.
async function listening(port) {
  const deadline = Date.now() + 10000;
  for (;;) {
    const open = await new Promise((resolve) => {
      const socket = net.connect({ host: "127.0.0.1", port });
      const finish = (value) => {
        socket.destroy();
        resolve(value);
      };
      socket.once("connect", () => finish(true));
      socket.once("error", () => finish(false));
      socket.setTimeout(1000, () => finish(false));
    });
    if (open) return;
    assert.ok(Date.now() < deadline, "the dashboard port did not open");
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

async function capture(page, file, fullPage = true) {
  if (screenshots) await page.screenshot({ path: path.join(screenshots, file), fullPage, animations: "disabled" });
}

async function visible(page, selector) {
  await page.locator(selector).waitFor({ state: "visible", ...optional });
}

async function ready(page) {
  await page.waitForFunction(() => document.getElementById("connection")?.dataset.state === "ready", null, optional);
  await page.waitForFunction(() => !document.querySelector("main [aria-busy='true']"), null, optional);
}

async function openView(page, name) {
  await page.getByRole("navigation", { name: "Páginas de Observer" }).getByRole("link", { name, exact: true }).click();
  await page.getByRole("heading", { name, exact: true, level: 1 }).waitFor(optional);
  await ready(page);
}

// Picks a project in the sidebar switcher; an empty id means all projects.
async function chooseProject(page, id) {
  await page.locator("#project-button").click();
  await page.locator("#project-menu").waitFor({ state: "visible", ...optional });
  await page.locator("#project-options").getByRole("option", { name: id || "Todos los proyectos" }).click();
  await page.waitForFunction((value) => new URL(location.href).searchParams.get("project") === (value || null), id, optional);
  await ready(page);
}

async function checkOverviewLayout(page, width, mode) {
  await page.setViewportSize({ width, height: 900 });
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const recent = await page.locator("#recent-sessions").boundingBox();
  assert.ok(recent && recent.y + recent.height <= 870);
  await capture(page, "resumen-" + mode + "-" + width + ".png");
}

// Screen-reader structure of what is on screen: one main region, named landmarks that do not
// repeat a name, a name on every control and table, header cells with a scope, no control
// hidden from assistive technology and no tab order forced with a positive tabindex.
async function checkSemantics(page, label) {
  const report = await page.evaluate(() => {
    // checkVisibility also hides the contents of a closed <details>.
    const shown = (node) => node.checkVisibility({ visibilityProperty: true });
    const name = (node) => {
      const by = node.getAttribute("aria-labelledby");
      if (by) return by.split(/\s+/).map((id) => document.getElementById(id)?.textContent || "").join(" ").trim();
      if (node.getAttribute("aria-label")) return node.getAttribute("aria-label").trim();
      if (node.labels?.length) return [...node.labels].map((item) => item.textContent).join(" ").trim();
      return (node.textContent || "").trim() || node.title || "";
    };
    const describe = (node) => node.tagName.toLowerCase() + (node.id ? "#" + node.id : "")
      + (typeof node.className === "string" && node.className ? "." + node.className.trim().split(/\s+/).join(".") : "");
    const controls = [...document.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex]")]
      .filter((node) => !node.disabled && node.tabIndex >= 0 && shown(node));
    const landmarks = [...document.querySelectorAll("nav, aside, [role='region'], [role='search'], form[aria-label]")]
      .filter(shown).map((node) => (node.getAttribute("role") || node.tagName.toLowerCase()) + ":" + name(node));
    return {
      mains: [...document.querySelectorAll("main, [role='main']")].length,
      unnamedLandmarks: landmarks.filter((item) => item.endsWith(":")),
      repeatedLandmarks: landmarks.filter((item, index) => landmarks.indexOf(item) !== index),
      unnamedControls: controls.filter((node) => !name(node)).map(describe),
      hiddenControls: controls.filter((node) => node.closest("[aria-hidden='true']")).map(describe),
      positiveTabindex: [...document.querySelectorAll("[tabindex]")].filter((node) => node.tabIndex > 0).map(describe),
      tables: [...document.querySelectorAll("table")].filter(shown)
        .filter((table) => !name(table) || !table.querySelector("th") || [...table.querySelectorAll("th")].some((cell) => !cell.scope))
        .map(describe),
      title: document.getElementById("title").textContent.trim(),
      language: document.documentElement.lang,
    };
  });
  const { title, language, ...problems } = report;
  assert.ok(title, label + ": page heading");
  assert.ok(language, label + ": document language");
  assert.deepEqual(problems, {
    mains: 1, unnamedLandmarks: [], repeatedLandmarks: [], unnamedControls: [], hiddenControls: [],
    positiveTabindex: [], tables: [],
  }, label);
}

// Tab reaches every visible control once, in document order, and each one shows a focus ring.
async function checkKeyboard(page, label) {
  const total = await page.evaluate(() => {
    // checkVisibility also hides the contents of a closed <details>.
    const shown = (node) => node.checkVisibility({ visibilityProperty: true });
    for (const node of document.querySelectorAll("[data-tab-check]")) delete node.dataset.tabCheck;
    const controls = [...document.querySelectorAll("a[href], button, input, select, textarea, summary, [tabindex]")]
      .filter((node) => !node.disabled && node.tabIndex >= 0 && shown(node) && !node.closest("[inert], dialog:not([open])"));
    controls.forEach((node, index) => { node.dataset.tabCheck = String(index); });
    controls[0]?.focus();
    return controls.length;
  });
  assert.ok(total > 1, label + ": controls");
  // Start from the first control, then come back to it with the keyboard so its ring shows.
  await page.keyboard.press("Tab");
  const reached = [];
  const unmarked = [];
  for (let press = 0; reached.length < total && press < total * 4; press += 1) {
    await page.keyboard.press(press === 0 ? "Shift+Tab" : "Tab");
    const focus = await page.evaluate(() => {
      const node = document.activeElement;
      const ringOf = (style) => (style.outlineStyle !== "none" && parseFloat(style.outlineWidth) > 0)
        || (style.boxShadow && style.boxShadow !== "none");
      // Search fields draw the ring on the field around the input.
      const ring = ringOf(getComputedStyle(node)) || Boolean(node.closest(".search-field") && ringOf(getComputedStyle(node.closest(".search-field"))));
      return { index: node.dataset.tabCheck, ring, name: node.id || node.className || node.tagName, segmented: node.type === "date" };
    });
    // Tab walks the day, month and year of a date field before leaving it.
    if (focus.segmented && focus.index === reached.at(-1)) continue;
    reached.push(focus.index);
    if (!focus.ring) unmarked.push(focus.name);
  }
  const expected = Array.from({ length: total }, (_, index) => String(index));
  assert.deepEqual(reached, expected, label + ": tab order");
  assert.deepEqual(unmarked, [], label + ": focus ring");
}

// With a translated language, no visible text or label is still the Spanish source of a
// translated message: everything built on screen went through the dictionary.
async function checkTranslated(page, label) {
  const leftovers = await page.evaluate(() => {
    const column = translatedLanguages.indexOf(document.documentElement.lang);
    const shown = (node) => node.checkVisibility();
    const pending = (value) => {
      const target = window.observerMessages[value.trim()];
      return Boolean(target && target[column] !== value.trim());
    };
    const found = new Set();
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const parent = node.parentElement;
      if (!parent || parent.closest("[translate='no'], script, style") || !shown(parent)) continue;
      if (pending(node.data)) found.add(node.data.trim());
    }
    for (const node of document.body.querySelectorAll("[aria-label], [title], [placeholder]")) {
      if (node.closest("[translate='no']") || !shown(node)) continue;
      for (const attribute of ["aria-label", "title", "placeholder"]) {
        const value = node.getAttribute(attribute);
        if (value && pending(value)) found.add(attribute + "=" + value.trim());
      }
    }
    return [...found];
  });
  assert.deepEqual(leftovers, [], label);
}

async function showView(page, hash) {
  await page.evaluate((target) => { location.hash = target; }, hash);
  await page.waitForFunction((target) => location.hash === target, "#" + hash, optional);
  await ready(page);
}

async function main() {
  if (!binary) throw new Error("Set ADK_BROWSER_BINARY to the absolute built executable path.");
  if (screenshots) mkdirSync(screenshots, { recursive: true });
  const browser = await chromium.launch({ executablePath, headless: true });
  try {
    const demo = await start(path.join(root, "must-not-exist"), "--demo");
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, colorScheme: "light", locale: "es-ES" });
    const faults = [];
    page.on("pageerror", (error) => faults.push(error.message));
    page.on("request", (request) => assert.ok(request.url().startsWith(demo.url.split("/#")[0])));
    await page.goto(demo.url);
    await ready(page);
    assert.equal(await page.locator("#mobile-menu").isVisible(), false);
    assert.equal(new URL(page.url()).hash, "");
    await page.getByRole("button", { name: "Ir a una página o tarea" }).click();
    await page.keyboard.press("Escape");
    await page.locator("#command-dialog").waitFor({ state: "hidden", ...optional });
    assert.equal(await page.evaluate(() => document.activeElement.id), "open-command");
    await page.keyboard.press("Control+k");
    await page.getByRole("dialog", { name: "Ir a una página o tarea" }).waitFor(optional);
    await page.getByRole("searchbox", { name: "Buscar página o tarea" }).fill("planificacion");
    await page.keyboard.press("ArrowDown");
    assert.match(await page.evaluate(() => document.activeElement.textContent), /Planificación/);
    await page.keyboard.press("Enter");
    await page.getByRole("heading", { name: "Planificación", level: 1 }).waitFor(optional);
    // With several projects and none chosen, the roadmap views ask for one.
    await visible(page, "#project-gate");
    await page.locator("#project-gate").getByText("Elige un proyecto", { exact: true }).waitFor(optional);
    await openView(page, "Resumen");
    assert.equal(await page.locator("#event-total").innerText(), "18");
    assert.equal(await page.locator("#project-summary .portfolio-card").count(), 3);
    assert.deepEqual(await page.locator("#project-summary .portfolio-card").evaluateAll((cards) => cards.map((card) => card.getAttribute("aria-label"))),
      ["agentic-discipline-kit", "docs-site", "api-gateway"]);
    assert.equal(await page.locator("#demo-label").count(), 0);
    const overview = page.getByRole("navigation", { name: "Páginas de Observer" }).getByRole("link", { name: "Resumen" });
    assert.equal(await overview.getAttribute("aria-current"), "page");
    await capture(page, "resumen-claro.png");
    await checkOverviewLayout(page, 1280, "claro");
    await checkOverviewLayout(page, 1440, "claro");
    const series = page.getByRole("group", { name: "Serie del resumen" });
    await series.getByRole("button", { name: "Entrada" }).click();
    assert.equal(await page.locator("#chart").getAttribute("data-series"), "input_tokens");
    assert.ok(await page.locator("#chart button").count() > 0);
    await series.getByRole("button", { name: "Eventos" }).click();

    await openView(page, "Planificación");
    await page.locator("#project-gate [data-plan='true']").click();
    await page.waitForFunction(() => new URL(location.href).searchParams.get("project") === "agentic-discipline-kit", null, optional);
    await ready(page);
    assert.equal(await page.locator("#project-gate").isVisible(), false);
    assert.equal(await page.locator("#project-name").innerText(), "agentic-discipline-kit");
    await page.getByRole("button", { name: "Gantt" }).click();
    await page.locator("#planning-content .step-marker").first().waitFor(optional);
    await capture(page, "planificacion-gantt-claro.png");
    await page.locator("#planning-content .phase-toggle").first().click();
    assert.ok(await page.locator("#planning-content").getByRole("link", { name: "ADK3-001" }).isVisible());
    await page.getByRole("button", { name: "Dependencias", exact: true }).click();
    assert.ok(await page.locator("#planning-content .dep-card").first().isVisible());
    assert.ok(await page.locator("#planning-content .dep-lines path").count() > 0);
    await openView(page, "Tareas");
    await capture(page, "tareas-kanban-claro.png");
    await page.keyboard.press("/");
    assert.equal(await page.evaluate(() => document.activeElement.id), "task-search");
    await page.getByRole("searchbox", { name: "Buscar tareas" }).fill("ADK3-110");
    assert.equal(await page.locator(".kanban-card").count(), 1);
    await page.locator("#task-view").getByRole("button", { name: "Lista" }).click();
    await page.locator("#task-phase").selectOption("1");
    await page.getByRole("link", { name: "ADK3-110", exact: true }).click();
    await visible(page, "#task-tabs");
    await page.goBack();
    await page.waitForFunction(() => document.activeElement.dataset.taskId === "ADK3-110");
    assert.equal(await page.locator("#task-phase").inputValue(), "1");
    assert.equal(await page.locator("#task-search").inputValue(), "ADK3-110");
    await page.reload();
    await ready(page);
    assert.equal(await page.locator("#task-layout").inputValue(), "list");
    assert.equal(await page.locator("#task-search").inputValue(), "ADK3-110");
    await page.getByRole("button", { name: "Ir a una página o tarea" }).click();
    await page.getByRole("searchbox", { name: "Buscar página o tarea" }).fill("ADK3-110");
    await page.locator("#command-results button").first().waitFor(optional);
    await capture(page, "busqueda-rapida-claro.png");
    await page.keyboard.press("Enter");
    await visible(page, "#task-tabs");
    assert.match(await page.locator("#task-context h2").innerText(), /Observer core/);
    await page.locator("#task-tabs").getByRole("link", { name: "Evidencias" }).click();
    await page.getByRole("heading", { name: "Verificadores declarados" }).waitFor(optional);
    await capture(page, "detalle-tarea-evidencias-claro.png");
    await page.locator("#task-tabs").getByRole("link", { name: "Historial" }).click();
    await visible(page, "#work-item-history");
    await openView(page, "Desarrollo");
    await visible(page, "#development-events .event-feed");
    await capture(page, "desarrollo-claro.png");
    await openView(page, "Calidad");
    await page.getByRole("group", { name: "Filtrar ejecuciones" }).getByRole("button", { name: /Correctas/ }).click();
    assert.ok((await page.locator("#quality-runs tbody tr").count()) > 0);
    await capture(page, "calidad-claro.png");
    await page.locator("#quality-more-criteria").click();
    assert.ok((await page.locator("#quality-criteria tbody tr").count()) > 8);
    await openView(page, "Mejoras");
    await page.getByRole("button", { name: "Impedimentos" }).click();
    await page.locator("#improvements-content .improvement-row").first().waitFor(optional);
    await capture(page, "mejoras-claro.png");

    await chooseProject(page, "");
    await openView(page, "Sesiones");
    await page.getByLabel("Ordenar por").selectOption("name");
    await page.waitForFunction(() => document.querySelector("#session-list tbody .session-button")?.textContent === "actualizacion-docs");
    await capture(page, "sesiones-claro.png");
    await page.getByRole("searchbox", { name: "Buscar sesiones" }).fill("observer-dashboard");
    await page.waitForFunction(() => document.querySelectorAll("#session-list tbody tr").length === 1);
    await page.getByRole("button", { name: "observer-dashboard" }).click();
    await visible(page, "#session-actions");
    await page.goBack();
    await page.waitForFunction(() => document.activeElement.dataset.sessionId === "observer-dashboard");
    await page.getByRole("button", { name: "observer-dashboard" }).click();
    await visible(page, "#session-actions");
    await page.locator("#session-state").getByText("Completada").waitFor(optional);
    // The detail lists the latest events of the session and its facts, from the same local API.
    const recentEvents = page.getByRole("table", { name: "Eventos recientes" });
    await recentEvents.waitFor(optional);
    assert.equal(await recentEvents.locator("tbody tr").count(), 6);
    const sessionFacts = await page.locator("#session-info").innerText();
    assert.match(sessionFacts, /agentic-discipline-kit/);
    assert.match(sessionFacts, /Herramienta completada/);
    assert.equal(await page.locator("#session-events-link").getAttribute("href"), "#sessions/demo/observer-dashboard/activity");
    // The analysis tells time, resources and health only as far as the demo events establish them.
    await visible(page, "#session-analysis-panel");
    const timeFacts = await page.locator("#analysis-time").innerText();
    assert.match(timeFacts, /Tiempo activo\s+Desconocido/);
    assert.match(timeFacts, /Herramienta completada: .+ en 2 eventos/);
    assert.match(timeFacts, /Informes de consumo\s+2 entre/);
    const silences = page.getByRole("table", { name: "Silencios más largos entre señales" });
    assert.equal(await silences.locator("tbody tr").count(), 5);
    const byModel = page.getByRole("table", { name: "Consumo por modelo" });
    assert.match(await byModel.innerText(), /Sin modelo informado/);
    assert.match(await page.locator("#session-health").innerText(), /Con salvedades/);
    assert.deepEqual(await page.locator("#analysis-findings li").evaluateAll((items) => items.map((item) => item.dataset.code)),
      ["model_unreported"]);
    assert.match(await page.locator("#analysis-findings").innerText(), /2 lecturas de consumo no indican el modelo/);
    await capture(page, "detalle-sesion-claro.png");
    const firstEvent = recentEvents.locator(".event-button").first();
    const firstEventId = await firstEvent.getAttribute("data-event-id");
    await firstEvent.focus();
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => location.hash === "#sessions/demo/observer-dashboard/activity", null, optional);
    await ready(page);
    assert.equal(await page.locator("#query").inputValue(), firstEventId);
    assert.equal(await page.locator("#events tr").count(), 1);
    assert.equal(await page.evaluate(() => document.activeElement.id), "title");
    await page.goBack();
    await recentEvents.waitFor(optional);
    await ready(page);
    await page.getByRole("button", { name: "Abrir línea de tiempo" }).click();
    await visible(page, "#records");
    await ready(page);
    assert.equal(await page.locator("#session-timeline").getAttribute("aria-current"), "page");
    assert.match(await page.locator("#subtitle").innerText(), /observer-dashboard/);
    assert.match(await page.locator("#result-count").innerText(), /^6 eventos/);
    await page.locator("#events .event-button").first().click();
    await visible(page, "#details");
    assert.ok(await page.getByText("Event ID", { exact: true }).isVisible());
    assert.ok(await page.locator("#details").getByRole("heading", { name: "Origen", exact: true }).isVisible());
    const downloadPromise = page.waitForEvent("download");
    await page.getByRole("button", { name: "Exportar JSONL" }).click();
    const download = await downloadPromise;
    assert.match(download.suggestedFilename(), /^adk-event-\d+\.jsonl$/);
    const contents = JSON.parse(readFileSync(await download.path(), "utf8"));
    assert.equal(contents.session_id, "observer-dashboard");
    await capture(page, "actividad-inspector-claro.png");
    assert.equal(await page.locator("#details").evaluate((node) => getComputedStyle(node).position), "sticky");
    await page.keyboard.press("Escape");
    assert.equal(await page.locator("#details").isVisible(), false);
    assert.equal(await page.evaluate(() => document.activeElement.className), "event-button");
    await page.getByRole("button", { name: "Ver consumo" }).click();
    await page.getByRole("heading", { name: "Consumo", exact: true, level: 1 }).waitFor(optional);
    await ready(page);
    assert.equal(await page.locator("#session-consumption").getAttribute("aria-current"), "page");
    assert.match(await page.locator("#usage-table").innerText(), /Tokens de entrada/);
    assert.ok(await page.locator("#usage-chart button").count() > 0);
    await page.getByRole("combobox", { name: "Serie", exact: true }).selectOption("output_tokens");
    assert.equal(await page.locator("#usage-chart button").count(), 1);
    assert.ok(await page.locator("#usage-chart .chart-value").isVisible());
    await capture(page, "consumo-claro.png");
    await visible(page, "#source-usage meter");
    await visible(page, "#source-usage .usage-split");
    await openView(page, "Agentes");
    await visible(page, "#agents-table .agent-card");
    await capture(page, "agentes-claro.png");
    await openView(page, "Ajustes");
    await page.getByLabel("Tema", { exact: true }).selectOption("dark");
    await page.getByLabel("Densidad de tablas").selectOption("compact");
    await capture(page, "ajustes-oscuro.png");
    await page.reload();
    await ready(page);
    assert.equal(await page.locator("html").getAttribute("data-theme"), "dark");
    assert.equal(await page.locator("html").getAttribute("data-density"), "compact");
    await page.getByLabel("Densidad de tablas").selectOption("comfortable");
    await chooseProject(page, "agentic-discipline-kit");
    await openView(page, "Tareas");
    await page.getByRole("button", { name: "Limpiar filtros" }).click();
    await page.locator("#task-view").getByRole("button", { name: "Kanban" }).click();
    await page.locator(".kanban-card").first().waitFor(optional);
    await page.locator("#task-search").blur();
    await capture(page, "tareas-kanban-oscuro.png");
    await openView(page, "Resumen");
    await capture(page, "resumen-oscuro.png");
    await checkOverviewLayout(page, 1280, "oscuro");
    await checkOverviewLayout(page, 1440, "oscuro");
    await page.getByRole("button", { name: "Contraer navegación" }).click();
    assert.equal(await page.getByRole("button", { name: "Expandir navegación" }).getAttribute("aria-expanded"), "false");
    await page.setViewportSize({ width: 390, height: 844 });
    await capture(page, "resumen-movil-oscuro.png");
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.ok(await page.locator(".brand-text").isVisible());
    assert.ok(await page.locator("#navigation").evaluate((nav) => nav.scrollWidth <= nav.clientWidth));
    assert.equal(await page.locator("#navigation").isVisible(), false);
    await page.getByRole("button", { name: "Menú", exact: true }).click();
    await visible(page, "#navigation");
    await capture(page, "menu-movil-oscuro.png", false);
    await openView(page, "Tareas");
    assert.equal(await page.locator("#navigation").isVisible(), false);
    assert.equal(await page.evaluate(() => document.activeElement.id), "title");

    // Every view, in the dark theme: screen-reader structure and a complete keyboard path.
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByRole("button", { name: "Expandir navegación" }).click();
    const sweep = ["overview", "planning", "tasks", "tasks/ADK3-110", "development", "quality", "improvements", "sessions",
      "sessions/demo/observer-dashboard", "activity", "usage", "agents", "projects", "settings", "missing-page"];
    for (const view of sweep) {
      await showView(page, view);
      await checkSemantics(page, view);
      await checkKeyboard(page, view);
    }
    // A link chosen with the keyboard moves focus to the new page heading, and Tab continues in the page.
    await page.getByRole("navigation", { name: "Páginas de Observer" }).getByRole("link", { name: "Sesiones", exact: true }).focus();
    await page.keyboard.press("Enter");
    await page.getByRole("heading", { name: "Sesiones", level: 1 }).waitFor(optional);
    await ready(page);
    assert.equal(await page.evaluate(() => document.activeElement.id), "title");
    await page.keyboard.press("Tab");
    assert.ok(await page.evaluate(() => document.querySelector("main").contains(document.activeElement)));

    // The shipped languages reach every view: nothing visible keeps its Spanish source.
    for (const code of ["en", "it", "pt", "de", "fr"]) {
      await showView(page, "settings");
      await page.locator("#language").selectOption(code);
      await page.waitForFunction((value) => document.documentElement.lang === value, code, optional);
      await ready(page);
      for (const view of code === "en" ? sweep : ["overview", "sessions/demo/observer-dashboard", "activity", "usage", "settings"]) {
        await showView(page, view);
        await checkTranslated(page, code + " " + view);
        if (code === "en") await checkSemantics(page, "en " + view);
      }
      await showView(page, "sessions/demo/observer-dashboard");
      await visible(page, "#session-analysis-panel");
      await checkTranslated(page, code + " session analysis");
      await capture(page, "detalle-sesion-" + code + ".png", false);
    }
    await showView(page, "settings");
    await page.locator("#language").selectOption("es");
    await page.getByRole("heading", { name: "Ajustes", level: 1 }).waitFor(optional);
    assert.deepEqual(faults, []);
    await page.close();

    const directory = path.join(root, "local");
    const local = await start(directory);
    const live = await browser.newPage({ viewport: { width: 1280, height: 800 }, locale: "es-ES" });
    await live.goto(local.url);
    await ready(live);
    assert.equal(await live.locator("#event-total").innerText(), "0");
    assert.ok(await live.locator("#chart-empty").isVisible());
    for (const width of [1280, 1440]) {
      await live.setViewportSize({ width, height: 900 });
      await capture(live, "resumen-vacio-claro-" + width + ".png");
    }
    await live.getByRole("button", { name: "Activar tema oscuro" }).click();
    for (const width of [1280, 1440]) {
      await live.setViewportSize({ width, height: 900 });
      await capture(live, "resumen-vacio-oscuro-" + width + ".png");
    }
    await live.getByRole("button", { name: "Activar tema claro" }).click();
    await openView(live, "Actividad");
    assert.match(await live.locator("#empty-description").innerText(), /adk observe/);
    await live.getByRole("button", { name: "Pausar", exact: true }).click();
    let pausedDashboardReads = 0;
    const countDashboardReads = (request) => {
      if (new URL(request.url()).pathname === "/api/v1/dashboard") pausedDashboardReads += 1;
    };
    live.on("request", countDashboardReads);
    const fixture = path.resolve(__dirname, "../examples/events.jsonl");
    const sample = JSON.parse(readFileSync(fixture, "utf8").split("\n")[0]);
    const batch = path.join(root, "batch.jsonl");
    writeFileSync(batch, Array.from({ length: 25 }, (_, index) => JSON.stringify({
      ...sample, event_id: "browser-" + index, project_id: "observer-browser",
      task_id: index === 24 ? "ADK3-110" : "ADK3-110-other",
    })).join("\n") + "\n");
    run(directory, "observe", "--input", batch);
    await visible(live, "#newest");
    await live.locator("#connection-label").getByText("Hay eventos nuevos", { exact: true }).waitFor(optional);
    assert.equal(await live.locator("#announcer").evaluate((node) => node.textContent), "Hay eventos nuevos");
    assert.equal(await live.locator("#records").isVisible(), false);
    assert.equal(pausedDashboardReads, 0);
    live.off("request", countDashboardReads);
    await live.getByRole("button", { name: "Reanudar", exact: true }).click();
    await ready(live);
    assert.match(await live.locator("#result-count").innerText(), /^25 eventos/);
    assert.equal(await live.locator("#events tr").count(), 20);
    await live.getByRole("button", { name: "Más antiguos" }).click();
    await ready(live);
    assert.equal(await live.locator("#events tr").count(), 5);
    await openView(live, "Sesiones");
    await live.goBack();
    await ready(live);
    assert.equal(await live.locator("#events tr").count(), 5);
    await live.getByRole("button", { name: "Más recientes", exact: true }).click();
    await ready(live);
    assert.equal(await live.locator("#events tr").count(), 20);
    await live.getByRole("searchbox", { name: "Buscar eventos" }).fill("browser-24");
    await live.waitForFunction(() => document.querySelectorAll("#events tr").length === 1);
    await capture(live, "actividad-filtros-activos.png");
    assert.equal(new URL(live.url()).hash, "#activity");
    await live.getByRole("button", { name: "Quitar filtro Búsqueda: browser-24" }).click();
    await live.waitForFunction(() => document.querySelectorAll("#events tr").length === 20);
    await live.getByRole("searchbox", { name: "Buscar eventos" }).fill("event-absent");
    await visible(live, "#empty-reset");
    await live.locator("#empty-reset").click();
    await live.waitForFunction(() => document.querySelectorAll("#events tr").length === 20);
    await live.getByRole("searchbox", { name: "Buscar eventos" }).fill("browser-24");
    await live.waitForFunction(() => document.querySelectorAll("#events tr").length === 1);
    await openView(live, "Sesiones");
    await live.goBack();
    await ready(live);
    assert.equal(await live.locator("#query").inputValue(), "browser-24");
    assert.equal(await live.locator("#events tr").count(), 1);
    await chooseProject(live, "observer-browser");
    assert.equal(await live.locator("#events tr").count(), 1);
    await chooseProject(live, "agentic-discipline-kit");
    await openView(live, "Tareas");
    await live.getByRole("searchbox", { name: "Buscar tareas" }).fill("ADK3-110");
    await live.locator(".kanban-card").click();
    await live.locator("#task-tabs").getByRole("link", { name: "Ejecución" }).click();
    await visible(live, "#work-item-events table");
    assert.equal(await live.locator("#work-item-events tbody tr").count(), 1);
    await live.locator("#work-item-events .event-button").click();
    await visible(live, "#records");
    await ready(live);
    assert.equal(await live.locator("#event-task").inputValue(), "ADK3-110");
    await live.route("**/api/v1/status", (route) => route.abort());
    await live.waitForFunction(() => document.getElementById("connection").dataset.state === "offline", null, optional);
    assert.equal(await live.locator("#events tr").count(), 1);
    // Screen readers hear the loss and the recovery through the polite status region.
    const announced = () => live.locator("#announcer").evaluate((node) => node.textContent);
    assert.equal(await live.locator("#announcer").getAttribute("role"), "status");
    assert.match(await announced(), /^Se perdió la conexión con Observer\./);
    await live.unroute("**/api/v1/status");
    await live.getByRole("button", { name: "Reintentar" }).click();
    await ready(live);
    assert.equal(await live.locator("#events tr").count(), 1);
    await live.waitForFunction(() => document.getElementById("announcer").textContent.startsWith("Conexión restablecida"), null, optional);
    await checkSemantics(live, "actividad recuperada");
    console.log("Observer browser checks passed.");
  } finally {
    await browser.close();
  }
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
}).finally(async () => {
  await Promise.all(children.map(async (child) => {
    if (child.exitCode === null && child.signalCode === null) {
      const closed = once(child, "exit");
      child.kill();
      await closed;
    }
  }));
  // Ending wsl.exe does not always end the Linux process it started.
  if (wsl) {
    try {
      execFileSync("wsl.exe", ["-d", wsl, "--cd", "/", "--exec", "pkill", "-f", "--", "--data-dir " + native(root)], { timeout: 15000 });
    } catch {
      // Nothing left to stop.
    }
  }
  rmSync(root, { recursive: true, force: true });
});
