"use strict";

// Spanish is the source language: every message is written in Spanish in the
// markup and the scripts, and each other language maps that text to its own.
// Static text is translated as it reaches the page; text built from values goes
// through t() with a template such as "{count} tareas".
const languages = [
  ["es", "Español", "es-PA"],
  ["en", "English", "en-US"],
  ["it", "Italiano", "it-IT"],
  ["pt", "Português", "pt-BR"],
  ["de", "Deutsch", "de-DE"],
  ["fr", "Français", "fr-FR"],
];
const translatedLanguages = ["en", "it", "pt", "de", "fr"];

function chooseLanguage() {
  const saved = localStorage.getItem("observer-language");
  if (languages.some(([code]) => code === saved)) return saved;
  for (const preferred of navigator.languages || [navigator.language]) {
    const code = String(preferred || "").slice(0, 2).toLowerCase();
    if (languages.some(([known]) => known === code)) return code;
  }
  return "es";
}

const language = chooseLanguage();
const intlLocale = languages.find(([code]) => code === language)[2];
const dictionary = new Map();
const missingText = new Set();

function loadDictionary() {
  const column = translatedLanguages.indexOf(language);
  if (column < 0) return;
  for (const [source, targets] of Object.entries(window.observerMessages || {})) {
    if (targets[column]) dictionary.set(source, targets[column]);
  }
}

function tr(source) {
  if (language === "es" || typeof source !== "string") return source;
  const hit = dictionary.get(source);
  if (hit === undefined) missingText.add(source);
  return hit ?? source;
}

function t(template, values = {}) {
  return tr(template).replace(/\{(\w+)\}/g, (match, name) => (name in values ? String(values[name]) : match));
}

// Picks the singular or plural template by count: t1(n, "{n} tarea", "{n} tareas").
function tn(count, one, many, values = {}) {
  return t(count === 1 ? one : many, { n: count, ...values });
}

const translatedAttributes = ["aria-label", "title", "placeholder", "alt"];
const untranslatedTags = new Set(["SCRIPT", "STYLE", "CODE", "KBD", "TEXTAREA", "PRE"]);

function translateValue(value) {
  const trimmed = value.trim();
  if (!trimmed || !/\p{L}/u.test(trimmed)) return value;
  const hit = dictionary.get(trimmed);
  if (hit === undefined) {
    missingText.add(trimmed);
    return value;
  }
  return value.replace(trimmed, hit);
}

function translateElement(element) {
  if (untranslatedTags.has(element.tagName) || element.closest?.("[translate='no']")) return;
  for (const name of translatedAttributes) {
    const value = element.getAttribute(name);
    if (value === null) continue;
    const next = translateValue(value);
    if (next !== value) element.setAttribute(name, next);
  }
}

function translateText(node) {
  const parent = node.parentElement;
  if (!parent || untranslatedTags.has(parent.tagName) || parent.closest("[translate='no']")) return;
  const next = translateValue(node.data);
  if (next !== node.data) node.data = next;
}

function translateTree(root) {
  if (root.nodeType === Node.TEXT_NODE) {
    translateText(root);
    return;
  }
  if (root.nodeType !== Node.ELEMENT_NODE) return;
  translateElement(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.nodeType === Node.TEXT_NODE) translateText(node);
    else translateElement(node);
  }
}

const watchOptions = {
  subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: translatedAttributes,
};
const translator = new MutationObserver((records) => {
  translator.disconnect();
  for (const record of records) {
    if (record.type === "childList") for (const node of record.addedNodes) translateTree(node);
    else if (record.type === "characterData") translateText(record.target);
    else translateElement(record.target);
  }
  translator.observe(document.documentElement, watchOptions);
});

function setLanguage(code) {
  if (code === language || !languages.some(([known]) => known === code)) return;
  localStorage.setItem("observer-language", code);
  location.reload();
}

function wireLanguagePickers() {
  for (const picker of document.querySelectorAll("select[data-language-picker]")) {
    picker.replaceChildren(...languages.map(([code, name]) => new Option(name, code, false, code === language)));
    picker.addEventListener("change", () => setLanguage(picker.value));
  }
}

document.documentElement.lang = language;
document.documentElement.dataset.language = language;
loadDictionary();
wireLanguagePickers();
if (language !== "es") {
  translateTree(document.documentElement);
  translator.observe(document.documentElement, watchOptions);
}
