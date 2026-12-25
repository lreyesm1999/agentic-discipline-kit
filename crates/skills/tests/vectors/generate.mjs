// Records what SkillMesh 1.1.0 answers for synthetic skills.
//
// usage: node generate.mjs <SkillMesh checkout with node_modules> > skillmesh-1.1.0.json
//
// Needs a Node that runs TypeScript files directly (tested with 26). The checkout is only
// read: every registry and project is built in a temporary directory. Names and texts are
// invented here; nothing is copied from the skills of that repository.

import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

const COMMIT = "3b5ee01527126d80dcf3c07f93082ecbef24b961";
const CORE_BLOB = "cd65fbc1b375c79db37f5105b3874b953ff073a8";

const checkout = resolve(process.argv[2] ?? ".");
const corePath = join(checkout, "src", "core.ts");
const coreBytes = Buffer.from((await readFile(corePath, "utf8")).replace(/\r\n/g, "\n"));
const blob = createHash("sha1").update(`blob ${coreBytes.length}\0`).update(coreBytes).digest("hex");
if (blob !== CORE_BLOB) throw new Error(`src/core.ts is not the one of ${COMMIT}`);
const core = await import(pathToFileURL(corePath).href);

// The same sequence on every run, so that the output can be reproduced.
let state = 310;
const random = n => {
  state = (state + 0x6d2b79f5) | 0;
  let t = Math.imul(state ^ (state >>> 15), 1 | state);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) % n;
};
const pick = items => items[random(items.length)];
const some = (items, chance) => items.filter(() => random(100) < chance);

const work = await mkdtemp(join(tmpdir(), "skill-vectors-"));
let count = 0;
const bytesOf = content => (typeof content === "string" ? Buffer.from(content) : Buffer.from(content.hex, "hex"));
async function put(root, files) {
  for (const [path, content] of Object.entries(files)) {
    const full = join(root, path);
    await mkdir(dirname(full), { recursive: true });
    await writeFile(full, bytesOf(content));
  }
}
async function tree(files) {
  const root = join(work, String(count++));
  await mkdir(root, { recursive: true });
  await put(root, files);
  return root;
}
async function snapshot(root) {
  const files = {};
  const entries = await readdir(root, { recursive: true, withFileTypes: true });
  const paths = entries.filter(x => x.isFile()).map(x => join(x.parentPath, x.name)).sort();
  for (const path of paths) {
    const bytes = await readFile(path);
    const text = bytes.toString("utf8");
    const name = relative(root, path).split(sep).join("/");
    files[name] = Buffer.from(text).equals(bytes) ? text : { hex: bytes.toString("hex") };
  }
  return files;
}
const manifest = (id, extra = {}) => ({
  id, name: `Name of ${id}`, version: "1.0.0", description: `Synthetic skill ${id}.`, category: "quality",
  entrypoint: "SKILL.md", dependencies: [], conflicts: [], files: ["manifest.json", "SKILL.md"], ...extra,
});
function registryFiles(skills, { presets = {}, aliases } = {}) {
  const files = {};
  for (const { contents = {}, ...skill } of skills) {
    const full = manifest(skill.id, skill);
    files[`skills/${skill.id}/manifest.json`] = JSON.stringify(full);
    for (const file of full.files) if (file !== "manifest.json") files[`skills/${skill.id}/${file}`] = contents[file] ?? `${skill.id} ${file}\n`;
  }
  for (const [id, preset] of Object.entries(presets)) files[`presets/${id}.json`] = JSON.stringify({ id, version: "1.0.0", extends: [], skills: [], technologies: [], ...preset });
  if (aliases) files["aliases.json"] = JSON.stringify({ schemaVersion: 1, skills: {}, presets: {}, ...aliases });
  return files;
}
async function answer(run) {
  try { return await run(); } catch (error) {
    if (error instanceof RangeError) return { error: "stack overflow" };
    if (error.code === "ENOENT") return { error: "missing file" };
    return { error: error.message.split(sep).join("/") };
  }
}

const hashes = [
  "", "one\ntwo\n", "one\r\ntwo\r\n", "one\rtwo", "a\r\r\nb", "\r\n", "end\r", "\ufeffbom\r\n", "caf\u00e9 \u{1f600}\r\n",
  { hex: "610d0a00620d0a" }, { hex: "00" }, { hex: "ff0d0a61" }, { hex: "e28261f09f9861" }, { hex: "eda080c0af" },
].map(content => ({ content, hash: core.hashBuffer(bytesOf(content)) }));

async function resolveCase({ skills, aliases = {}, requested }) {
  const files = registryFiles(Object.entries(skills).map(([id, [dependencies, conflicts]]) => ({ id, dependencies, conflicts })), { aliases: { skills: aliases } });
  const root = await tree(files);
  const expected = await answer(async () => ({ order: (await core.resolveSkills(root, requested)).map(x => x.id) }));
  return { skills, aliases, requested, expected };
}
const resolutions = [];
for (const item of [
  { skills: { a: [["b", "c"], []], b: [["c"], []], c: [[], []] }, requested: ["a"] },
  { skills: { a: [[], ["b"]], b: [[], []] }, requested: ["b", "a"] },
  { skills: { a: [[], ["b"]], b: [[], []] }, requested: ["a", "b"] },
  { skills: { a: [[], ["old"]], b: [[], []] }, aliases: { old: "b" }, requested: ["b", "a"] },
  { skills: { a: [["b"], []], b: [["a"], []] }, requested: ["a"] },
  { skills: { a: [["a"], []] }, requested: ["a"] },
  { skills: { a: [[], ["a"]] }, requested: ["a"] },
  { skills: { a: [["gone"], []] }, requested: ["a"] },
  { skills: { a: [[], []] }, aliases: { x: "y", y: "a" }, requested: ["x", "y@2.0.0", "a@1.0.0"] },
  { skills: { a: [[], []] }, aliases: { x: "y", y: "x" }, requested: ["x"] },
  { skills: { a: [[], []] }, requested: ["constructor"] },
  { skills: { a: [[], []] }, requested: ["../a"] },
  { skills: { a: [[], []] }, requested: ["A"] },
  { skills: { a: [[], []] }, requested: [""] },
  { skills: { a: [[], []] }, requested: [] },
]) resolutions.push(await resolveCase(item));
for (let index = 0; index < 250; index++) {
  const ids = Array.from({ length: 3 + random(6) }, (_, n) => `s${n}`);
  const aliases = Object.fromEntries(some(["old-a", "old-b", "old-c"], 60).map((name, n, all) => [name, random(4) ? pick(ids) : pick(all)]));
  const names = [...ids, ...Object.keys(aliases)];
  const cyclic = random(4) === 0;
  const skills = Object.fromEntries(ids.map((id, n) => [id, [some(cyclic ? names : ids.slice(n + 1), 30), some(names, random(3) ? 3 : 20)]]));
  const wanted = some(names, 40).map(name => (random(6) ? name : `${name}@1.0.0`));
  if (random(12) === 0) wanted.push("unknown");
  resolutions.push(await resolveCase({ skills, aliases, requested: wanted.sort(() => random(3) - 1) }));
}

const presets = [];
{
  const declared = {
    base: { skills: ["b", "a"], technologies: ["t1"] },
    left: { extends: ["base"], skills: ["c"], technologies: ["t2", "t1"] },
    right: { extends: ["base"], skills: ["a", "d"] },
    top: { extends: ["right", "former"], skills: ["e", "b"], technologies: ["t3"] },
    loop: { extends: ["pool"] },
    pool: { extends: ["loop"] },
    broken: { extends: ["nowhere"] },
  };
  const aliases = { former: "left", spin: "nips", nips: "spin" };
  const root = await tree(registryFiles([], { presets: declared, aliases: { presets: aliases } }));
  for (const id of [...Object.keys(declared), ...Object.keys(aliases), "nowhere", "../top"]) {
    const expected = await answer(async () => { const { skills, technologies } = await core.resolvePreset(root, id); return { skills, technologies }; });
    presets.push({ id, expected });
  }
  presets.unshift({ declared, aliases });
}

const aliasErrors = [];
for (const aliases of [
  { skills: { old: "a" }, presets: { former: "base" } },
  { skills: { a: "b", x: "x", y: "gone", p: "q", q: "p", Bad: "a", z: "Bad" }, presets: { base: "base", former: "a" } },
]) {
  const root = await tree(registryFiles([{ id: "a" }, { id: "b" }], { presets: { base: {} }, aliases }));
  aliasErrors.push({ aliases, errors: await core.validateAliasCatalog(root) });
}

const destinations = [];
for (const config of [
  { destination: ".agents/skills" },
  { destination: ".agents/skills", agents: ["cursor", "claude-code", "codex", "antigravity"] },
  { destination: "one", destinations: ["two", "one", "a/b"], agents: ["codex"] },
  { destination: "one", agents: ["other"] },
]) destinations.push({ config, expected: await answer(() => ({ roots: core.resolveDestinationRoots(config) })) });

const HOUR = "2026-01-01T00:00:00.000Z";
async function planCase(name, { before, change = {}, remove = [], after, config, oldConfig = config }) {
  const defaults = core.defaultConfig();
  const project = await tree({});
  if (before) await core.install(project, await tree(before), { ...defaults, ...oldConfig });
  await put(project, change);
  for (const path of remove) await rm(join(project, path));
  const lockPath = join(project, "skillmesh.lock.json");
  if (before) {
    const lock = JSON.parse(await readFile(lockPath, "utf8"));
    await writeFile(lockPath, JSON.stringify({ ...lock, resolvedAt: HOUR }));
  }
  const registry = await tree(after);
  const full = { ...defaults, ...config };
  const expected = await answer(async () => {
    const plan = await core.planInstall(project, registry, full);
    const entry = ({ skill, file, target, action, sourceHash, targetHash }) => ({ skill, file, path: relative(project, target).split(sep).join("/"), action, sourceHash, targetHash });
    return { preset: plan.lock.preset, skills: plan.lock.skills, order: Object.keys(plan.lock.skills), planned: plan.planned.map(entry), removals: plan.removals.map(entry), removedSkills: plan.removedSkills };
  });
  const { skills, preset, agents, destination, destinations: extra, overridesDirectory } = full;
  return { name, registry: after, project: await snapshot(project), config: { skills, preset, agents, destination, destinations: extra, overridesDirectory }, expected };
}
const pair = [
  { id: "alpha", dependencies: ["beta"], files: ["SKILL.md", "manifest.json", "refs/z.md", "refs/A.md", "logo.bin"], contents: { "SKILL.md": "alpha\r\nbody\r\n", "logo.bin": { hex: "000d0a01" } } },
  { id: "beta" },
];
const newer = [{ ...pair[0], version: "1.1.0", contents: { ...pair[0].contents, "refs/z.md": "new\n" } }, pair[1]];
const one = registryFiles(pair);
const two = registryFiles(newer, { presets: { base: { skills: ["alpha"] } }, aliases: { skills: { first: "alpha" }, presets: { former: "base" } } });
const at = ".agents/skills";
const plans = [
  await planCase("a clean project", { after: one, config: { skills: ["alpha"] } }),
  await planCase("nothing to do", { before: one, after: one, config: { skills: ["alpha"] } }),
  await planCase("a new version", { before: one, after: two, config: { skills: ["alpha"] } }),
  await planCase("an alias and a preset", { before: one, after: two, config: { skills: ["first"], preset: "former" }, oldConfig: { skills: ["alpha"] } }),
  await planCase("several destinations", { before: one, after: two, config: { skills: ["alpha"], agents: ["cursor", "claude-code"], destinations: ["x/y"] } }),
  await planCase("a removed skill", { before: one, after: one, config: { skills: ["beta"] }, oldConfig: { skills: ["alpha"] } }),
  await planCase("a removed skill already deleted", { before: one, remove: [`${at}/alpha/refs/z.md`], after: one, config: { skills: ["beta"] }, oldConfig: { skills: ["alpha"] } }),
  await planCase("a removed skill with an edit", { before: one, change: { [`${at}/alpha/refs/z.md`]: "mine" }, after: one, config: { skills: ["beta"] }, oldConfig: { skills: ["alpha"] } }),
  await planCase("an edited file", { before: one, change: { [`${at}/beta/SKILL.md`]: "mine" }, after: two, config: { skills: ["alpha"] } }),
  await planCase("an edit equal to the new version", { before: one, change: { [`${at}/alpha/refs/z.md`]: "new\r\n" }, after: two, config: { skills: ["alpha"] } }),
  await planCase("a deleted file", { before: one, remove: [`${at}/beta/SKILL.md`], after: one, config: { skills: ["alpha"] } }),
  await planCase("other line endings", { before: one, change: { [`${at}/alpha/SKILL.md`]: "alpha\nbody\n", [`${at}/alpha/refs/z.md`]: "alpha refs/z.md\r\n" }, after: two, config: { skills: ["alpha"] } }),
  await planCase("line endings of a binary file", { before: one, change: { [`${at}/alpha/logo.bin`]: { hex: "000a01" } }, after: one, config: { skills: ["alpha"] } }),
  await planCase("an unmanaged file", { change: { [`${at}/beta/SKILL.md`]: "mine" }, after: one, config: { skills: ["alpha"] } }),
  await planCase("an unmanaged file with the same content", { change: { [`${at}/beta/SKILL.md`]: "beta SKILL.md\r\n" }, after: one, config: { skills: ["alpha"] } }),
  await planCase("an unrelated file", { change: { [`${at}/alpha/notes.md`]: "mine" }, after: one, config: { skills: ["alpha"] } }),
  await planCase("an override file", { change: { ".skillmesh/overrides/alpha.md": "local\r\nrule", ".skillmesh/overrides/alpha/SKILL.md": "ignored" }, after: one, config: { skills: ["alpha"] } }),
  await planCase("an override directory", { change: { "own/beta/SKILL.md": "rule\n" }, after: one, config: { skills: ["alpha"], overridesDirectory: "own" } }),
  await planCase("a missing package file", { after: Object.fromEntries(Object.entries(one).filter(([path]) => !path.endsWith("logo.bin"))), config: { skills: ["alpha"] } }),
];
for (let index = 0; index < 40; index++) {
  const ids = ["p", "q", "r", "s"];
  const build = () => ids.map((id, n) => ({ id, version: `1.0.${random(3)}`, dependencies: n && random(3) === 0 ? [ids[n - 1]] : [], files: ["SKILL.md", "manifest.json", "r/one.md"], contents: { "SKILL.md": pick(["x\n", "x\r\n", "y\n", "z\n"]), "r/one.md": pick(["x\n", "w\n"]) } }));
  const change = Object.fromEntries(some(ids, 12).map(id => [`${at}/${id}/${pick(["SKILL.md", "r/one.md"])}`, pick(["x\n", "x\r\n", "edit"])]));
  plans.push(await planCase(`random ${index}`, { before: random(5) ? registryFiles(build()) : undefined, change, after: registryFiles(build()), oldConfig: { skills: some(ids, 60) }, config: { skills: some(ids, 60) } }));
}

const audits = [];
{
  const shared = "Always keep the exact error text and the command that produced it.";
  const many = Array.from({ length: 25 }, (_, n) => `Shared synthetic instruction number ${n} with enough length ${"x".repeat(n % 5)}`).join("\n");
  const skills = [
    { id: "small", dependencies: ["large"], description: "Caf\u00e9 \u{1f600} synthetic.", contents: { "SKILL.md": `\ufeff  ${shared}\r\n# ${shared}\r\n- ${shared}\r\n` } },
    { id: "large", files: ["SKILL.md", "manifest.json", "refs/a.MD", "refs/b.txt", "c.md"], contents: { "SKILL.md": `${shared.toUpperCase()}\n\n${many}\n`, "refs/a.MD": "caf\u00e9 \u{1f600}\r\n", "c.md": "12345" } },
    { id: "third", contents: { "SKILL.md": `\t${shared.replace(/ /g, " \u00a0")}\u0085\n${shared}\n${many}\n---${shared}\n` } },
    // U+0085 is white space for Unicode but not for JavaScript, so this is another line.
    { id: "next", contents: { "SKILL.md": `${shared}\u0085\n` } },
    { id: "bytes", contents: { "SKILL.md": { hex: "ff61e282" } } },
  ];
  const registry = registryFiles(skills);
  const root = await tree(registry);
  const files = { ".skillmesh/project-context.md": "Fact \u{1f600}.\r\n", ".skillmesh/overrides/large.md": "Exception.\n" };
  const project = await tree(files);
  for (const [requested, options] of [
    [["small"], {}],
    [["small", "third", "next", "bytes"], { scope: "all" }],
    [["third", "small"], { scope: "tight", budgets: { discoveryCharacters: 10, skillEntrypointCharacters: 100, projectContextCharacters: 5 }, duplicateLineMinimumCharacters: 10, project: true }],
    [["bytes"], { project: true }],
    [[], {}],
  ]) {
    const extra = options.project ? { project, config: core.defaultConfig() } : {};
    audits.push({ requested, options, expected: await core.auditContext(root, requested, { ...options, ...extra }) });
  }
  audits.unshift({ registry, project: files });
}

await rm(work, { recursive: true, force: true });
const source = { project: "SkillMesh", version: core.PACKAGE_VERSION, commit: COMMIT, coreBlob: CORE_BLOB, generator: "crates/skills/tests/vectors/generate.mjs" };
// One case per line: small enough to read, and a change shows up as the case it affects.
const lines = items => `[\n${items.map(item => JSON.stringify(item)).join(",\n")}\n]`;
const sections = { hashes, resolutions, presets, aliasErrors, destinations, plans, audits };
process.stdout.write(`{\n"source": ${JSON.stringify(source)},\n${Object.entries(sections).map(([name, items]) => `"${name}": ${lines(items)}`).join(",\n")}\n}\n`);
