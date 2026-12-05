// ADK_BROWSER_BINARY points to the built adk executable. Playwright is a dev dependency.
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createInterface } = require("node:readline");
const { once } = require("node:events");
const { chromium } = require(process.env.ADK_PLAYWRIGHT_MODULE || "playwright");

const binary = process.env.ADK_BROWSER_BINARY;
const screenshots = process.env.ADK_BROWSER_SCREENSHOTS;
const executablePath = process.env.ADK_CHROMIUM;
const root = mkdtempSync(path.join(os.tmpdir(), "adk-browser-"));
const optional = { timeout: 10000 };
const children = [];

function run(directory, ...args) {
  return execFileSync(binary, ["--data-dir", directory, ...args], { encoding: "utf8" });
}

async function start(directory, ...args) {
  const child = spawn(binary, ["--data-dir", directory, "ui", "--no-open", ...args], {
    stdio: ["ignore", "pipe", "inherit"], windowsHide: true,
  });
  children.push(child);
  const lines = createInterface({ input: child.stdout });
  const [url] = await once(lines, "line", { signal: AbortSignal.timeout(10000) });
  assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/#[a-f0-9]{64}$/);
  return { child, url };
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
    await capture(page, "detalle-sesion-claro.png");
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
    await live.getByText("Hay eventos nuevos", { exact: true }).waitFor(optional);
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
    await live.unroute("**/api/v1/status");
    await live.getByRole("button", { name: "Reintentar" }).click();
    await ready(live);
    assert.equal(await live.locator("#events tr").count(), 1);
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
  rmSync(root, { recursive: true, force: true });
});
