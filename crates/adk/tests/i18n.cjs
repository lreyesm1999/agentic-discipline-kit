// Checks that every language shipped with the Observer dashboard is complete.
// Spanish is the source: each visible text in the markup and the scripts must be a
// key of dashboard/messages.js, and each key must carry every other language with
// the same placeholders. Run with `node crates/adk/tests/i18n.cjs`; no packages needed.
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const dashboard = path.resolve(__dirname, "../dashboard");
const read = (file) => readFileSync(path.join(dashboard, file), "utf8");

// Names and technical terms that read the same in every language.
const languageNeutral = new Set([
  "Agentic Discipline", "Observer", "Observer · Agentic Discipline", "Assurance", "Event ID", "Trace ID",
  "Span ID", "Gantt", "Kanban", "JSONL", "Clippy", "Benchmarks", "Cargo", "Gitleaks", "OSV", "Bearer",
  "Ctrl K", "⌘ K", "Enter", "Escape", "Esc", "SQLite",
]);

function catalog() {
  const sandbox = { window: {} };
  vm.runInNewContext(read("messages.js"), sandbox);
  return sandbox.window.observerMessages;
}

function shippedLanguages() {
  const source = read("i18n.js");
  const all = [...source.matchAll(/^\s*\["(\w\w)", "[^"]+", "[\w-]+"\],$/gm)].map((match) => match[1]);
  const translated = JSON.parse(source.match(/const translatedLanguages = (\[[^\]]*\]);/)[1]);
  return { all, translated };
}

function placeholders(text) {
  return [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
}

function decode(text) {
  return text.replace(/&nbsp;/g, " ").replace(/&lt;/g, "<").replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"").replace(/&#39;/g, "'").replace(/&amp;/g, "&");
}

// Text nodes and translated attributes of the markup, as i18n.js reaches them.
function markupTexts(html) {
  const found = [];
  const untranslated = new Set(["script", "style", "code", "kbd", "textarea", "pre"]);
  const voids = new Set(["meta", "link", "input", "br", "img", "hr", "source", "use", "stop", "path", "rect", "circle", "ellipse"]);
  const stack = [];
  let skipDepth = Infinity;
  const pattern = /<(\/?)([a-zA-Z][\w-]*)([^>]*?)(\/?)>|<!--[\s\S]*?-->|<!doctype[^>]*>|([^<]+)/gi;
  for (const [, closing, rawName, attributes = "", selfClosing, text] of html.matchAll(pattern)) {
    if (text !== undefined) {
      if (stack.length < skipDepth) found.push(decode(text));
      continue;
    }
    if (!rawName) continue;
    const name = rawName.toLowerCase();
    if (closing) {
      const index = stack.lastIndexOf(name);
      if (index >= 0) stack.length = index;
      if (stack.length < skipDepth) skipDepth = Infinity;
      continue;
    }
    const skipped = untranslated.has(name) || /\stranslate="no"/.test(attributes);
    if (stack.length < skipDepth && !skipped) {
      for (const [, attribute, value] of attributes.matchAll(/\s(aria-label|title|placeholder|alt)="([^"]*)"/g)) {
        found.push(decode(value));
        void attribute;
      }
    }
    if (selfClosing || voids.has(name)) continue;
    if (skipped && skipDepth === Infinity) skipDepth = stack.length + 1;
    stack.push(name);
  }
  return found.map((value) => value.trim()).filter((value) => /\p{L}/u.test(value));
}

// String literals of a script, with their line, skipping comments and regular expressions.
function literals(source) {
  const found = [];
  let index = 0;
  while (index < source.length) {
    const char = source[index];
    if (char === "/" && source[index + 1] === "/") {
      index = source.indexOf("\n", index);
      if (index < 0) break;
      continue;
    }
    if (char === "/" && source[index + 1] === "*") {
      index = source.indexOf("*/", index) + 2;
      continue;
    }
    if (char === "\"" || char === "'" || char === "`") {
      let end = index + 1;
      let value = "";
      while (end < source.length && source[end] !== char) {
        if (source[end] === "\\") {
          value += source[end + 1];
          end += 2;
        } else if (char === "`" && source[end] === "$" && source[end + 1] === "{") {
          let depth = 1;
          end += 2;
          while (depth) {
            if (source[end] === "{") depth += 1;
            else if (source[end] === "}") depth -= 1;
            end += 1;
          }
          value += "${}";
        } else {
          value += source[end];
          end += 1;
        }
      }
      const before = source.slice(Math.max(0, index - 4), index);
      // The one and many forms of tn() are its second and third arguments.
      const line = source.slice(source.lastIndexOf("\n", index) + 1, index);
      found.push({ value, translatedCall: /\b(t|tr|tn)\($/.test(before) || /\btn\([^()]*,\s*$/.test(line),
        line: source.slice(0, index).split("\n").length });
      index = end + 1;
      continue;
    }
    if (char === "/" && /(^|[(,=:[!&|?{};+\-*%<>~^]|\breturn)\s*$/.test(source.slice(Math.max(0, index - 12), index))) {
      let end = index + 1;
      let inClass = false;
      while (end < source.length) {
        if (source[end] === "\\") end += 1;
        else if (source[end] === "[") inClass = true;
        else if (source[end] === "]") inClass = false;
        else if (source[end] === "/" && !inClass) break;
        end += 1;
      }
      index = end + 1;
      continue;
    }
    index += 1;
  }
  return found;
}

// Literals a person reads: sentences and labels written in Spanish. Class lists,
// selectors, keys and CSS stay out because they start in lower case and carry no accents.
function readable({ value, translatedCall }) {
  const text = value.trim();
  if (!/\p{L}/u.test(text) || text.includes("${}")) return false;
  if (translatedCall) return true;
  if (/[áéíóúñ¿¡]/i.test(text)) return true;
  // A capitalised word or phrase; constants (UTC, IN_PROGRESS) and key names (ArrowDown) are not text.
  return /^\p{Lu}\p{Ll}+$/u.test(text) || /^\p{Lu}[\p{L}'’]*[\s,.:;]+\p{L}/u.test(text) && /\p{Ll}/u.test(text);
}

function main() {
  const messages = catalog();
  const { all, translated } = shippedLanguages();
  assert.deepEqual(all, ["es", ...translated], "i18n.js lists Spanish and then each translated language");
  assert.equal(translated.length, 5, "five translated languages");

  const problems = [];
  const keys = [...read("messages.js").matchAll(/^\s{2}("(?:[^"\\]|\\.)*"):/gm)].map((match) => JSON.parse(match[1]));
  const repeated = keys.filter((key, index) => keys.indexOf(key) !== index);
  if (repeated.length) problems.push("Repeated keys: " + repeated.join(" | "));
  for (const [source, targets] of Object.entries(messages)) {
    if (!Array.isArray(targets) || targets.length !== translated.length) {
      problems.push(`"${source}" has ${targets?.length} translations instead of ${translated.length}`);
      continue;
    }
    for (const [column, target] of targets.entries()) {
      if (typeof target !== "string" || !target.trim()) {
        problems.push(`"${source}" has no ${translated[column]} translation`);
      } else if (placeholders(target).join() !== placeholders(source).join()) {
        problems.push(`"${source}" in ${translated[column]} changes its placeholders: "${target}"`);
      }
    }
  }

  const missing = new Map();
  const require = (text, where) => {
    if (messages[text] === undefined && !languageNeutral.has(text)) missing.set(text, where);
  };
  for (const file of ["index.html", "404.html"]) {
    for (const text of markupTexts(read(file))) require(text, file);
  }
  for (const file of ["app.js", "project.js"]) {
    for (const literal of literals(read(file)).filter(readable)) require(literal.value.trim(), file + ":" + literal.line);
  }
  for (const [text, where] of missing) problems.push(`Untranslated text at ${where}: "${text}"`);

  assert.deepEqual(problems, [], problems.join("\n"));
  console.log(`Observer translations complete: ${Object.keys(messages).length} texts in ${translated.length + 1} languages.`);
}

main();
