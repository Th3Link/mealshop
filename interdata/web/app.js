// Interdata viewer: lists, searches and filters the published recipes through the REST API.
// Only text nodes are ever created from API data (no innerHTML), so content cannot inject markup.
"use strict";

const MESSAGES = {
  en: {
    title: "Recipes", search: "Search title", tag: "Tag", language: "Language",
    any: "Any", none: "No recipes found.", more: "Load more", back: "← All recipes",
    theme_auto: "Theme: auto", theme_light: "Theme: light", theme_dark: "Theme: dark",
    ingredients: "Ingredients", steps: "Steps", tags: "Tags", servings: "Servings",
    prep: "Preparation", cook: "Cooking", total: "Total", revision: "Revision",
    license: "License", author: "Author", source: "Source", derived: "derived",
    declared: "declared", locked: "This service needs an access token to read.",
    token: "Access token", save: "Save", failed: "The service could not be reached.",
    limited: "Too many reads right now, try again in a minute.",
    not_found: "This recipe is not published.", published: "Published",
    unknown_note: "A tag that is missing does not mean the recipe lacks the property.",
  },
  de: {
    title: "Rezepte", search: "Titel suchen", tag: "Tag", language: "Sprache",
    any: "Alle", none: "Keine Rezepte gefunden.", more: "Mehr laden", back: "← Alle Rezepte",
    theme_auto: "Darstellung: automatisch", theme_light: "Darstellung: hell",
    theme_dark: "Darstellung: dunkel",
    ingredients: "Zutaten", steps: "Schritte", tags: "Tags", servings: "Portionen",
    prep: "Vorbereitung", cook: "Kochen", total: "Gesamt", revision: "Revision",
    license: "Lizenz", author: "Autor", source: "Quelle", derived: "abgeleitet",
    declared: "angegeben", locked: "Dieser Dienst braucht zum Lesen einen Zugriffstoken.",
    token: "Zugriffstoken", save: "Speichern", failed: "Der Dienst ist nicht erreichbar.",
    limited: "Gerade zu viele Lesezugriffe, versuche es in einer Minute erneut.",
    not_found: "Dieses Rezept ist nicht veröffentlicht.", published: "Veröffentlicht",
    unknown_note: "Ein fehlendes Tag heißt nicht, dass das Rezept die Eigenschaft nicht hat.",
  },
};
const lang = (navigator.language || "en").toLowerCase().startsWith("de") ? "de" : "en";
const t = (key) => MESSAGES[lang][key] || MESSAGES.en[key] || key;

function stored(area, key, value) {
  try {
    const storage = area === "local" ? localStorage : sessionStorage;
    if (value === undefined) return storage.getItem(key);
    if (value === null) storage.removeItem(key);
    else storage.setItem(key, value);
  } catch (_) { /* storage can be blocked; the page works without it */ }
  return null;
}

function h(tag, attributes, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes || {})) {
    if (name === "class") node.className = value;
    else if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (value !== false && value !== null && value !== undefined) node.setAttribute(name, value);
  }
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

// --- theme -----------------------------------------------------------------------------------
const THEMES = ["auto", "light", "dark"];
function applyTheme(theme) {
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
}
let theme = THEMES.includes(stored("local", "interdata-theme")) ? stored("local", "interdata-theme") : "auto";
applyTheme(theme);

function themeButton() {
  const button = h("button", { type: "button" }, t(`theme_${theme}`));
  button.addEventListener("click", () => {
    theme = THEMES[(THEMES.indexOf(theme) + 1) % THEMES.length];
    stored("local", "interdata-theme", theme);
    applyTheme(theme);
    button.textContent = t(`theme_${theme}`);
  });
  return button;
}

// --- API -------------------------------------------------------------------------------------
class ApiError extends Error {
  constructor(status) { super(`HTTP ${status}`); this.status = status; }
}
async function api(path) {
  const headers = { Accept: "application/json" };
  const token = stored("session", "interdata-token");
  if (token) headers.Authorization = `Bearer ${token}`;
  let response;
  try { response = await fetch(path, { headers }); } catch (_) { throw new ApiError(0); }
  if (!response.ok) throw new ApiError(response.status);
  return response.json();
}

// --- views -----------------------------------------------------------------------------------
const root = document.getElementById("app");
let vocabulary = null;

function tagName(id) {
  const tag = (vocabulary || []).find((entry) => entry.id === id);
  if (!tag) return id;
  return (tag.translations && tag.translations[lang]) || tag.name || id;
}

function problem(error) {
  if (error.status === 401) return lockedView();
  const key = error.status === 429 ? "limited" : error.status === 404 ? "not_found" : "failed";
  return h("p", { class: "notice", role: "alert" }, t(key));
}

function lockedView() {
  const input = h("input", { type: "password", autocomplete: "off", "aria-label": t("token") });
  const form = h("form", { class: "token" }, input, h("button", { class: "primary", type: "submit" }, t("save")));
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    stored("session", "interdata-token", input.value.trim());
    vocabulary = null;
    route();
  });
  return h("div", { class: "panel", role: "alert" }, h("p", { class: "notice" }, t("locked")), form);
}

function chip(tag) {
  const id = typeof tag === "string" ? tag : tag.id;
  const derived = typeof tag === "object" && tag.basis === "derived";
  return h("span", { class: derived ? "chip derived" : "chip", title: derived ? t("derived") : undefined }, tagName(id));
}

function readFilters() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  return { q: params.get("q") || "", tag: params.get("tag") || "", language: params.get("language") || "" };
}

function setFilters(filters) {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries(filters)) if (value) params.set(name, value);
  const query = params.toString();
  location.hash = query ? `#/?${query}` : "#/";
}

async function listView() {
  const filters = readFilters();
  const search = h("input", { type: "search", value: filters.q, maxlength: "100", id: "q" });
  const tags = h("select", { id: "tag" }, h("option", { value: "" }, t("any")));
  for (const tag of vocabulary || []) {
    tags.append(h("option", { value: tag.id, selected: tag.id === filters.tag }, tagName(tag.id)));
  }
  const language = h("input", { type: "text", value: filters.language, maxlength: "8", id: "language", placeholder: "de" });
  const apply = () => setFilters({ q: search.value.trim(), tag: tags.value, language: language.value.trim().toLowerCase() });
  let timer = 0;
  search.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(apply, 400); });
  tags.addEventListener("change", apply);
  language.addEventListener("change", apply);

  const list = h("ul", { class: "items" });
  const footer = h("div", { class: "more" });
  const status = h("div", { "aria-live": "polite" });
  const view = h("div", {},
    h("h1", {}, t("title")),
    h("div", { class: "filters" },
      h("div", {}, h("label", { for: "q" }, t("search")), search),
      h("div", {}, h("label", { for: "tag" }, t("tag")), tags),
      h("div", {}, h("label", { for: "language" }, t("language")), language)),
    status, list, footer);

  let next = null;
  async function load(after) {
    const params = new URLSearchParams({ limit: "20" });
    if (filters.q) params.set("q", filters.q);
    if (filters.tag) params.set("tag", filters.tag);
    if (filters.language) params.set("language", filters.language);
    if (after) params.set("after", after);
    const page = await api(`/v1/recipes?${params}`);
    for (const item of page.items) list.append(row(item));
    next = page.next;
    footer.replaceChildren();
    if (next) {
      footer.append(h("button", { type: "button", onclick: () => load(next).catch(show) }, t("more")));
    } else if (!list.children.length) {
      status.replaceChildren(h("p", { class: "meta" }, t("none")));
    }
  }
  const show = (error) => status.replaceChildren(problem(error));
  load(null).catch(show);
  return view;
}

function row(item) {
  const meta = [item.language, `${t("revision")} ${item.revision}`].filter(Boolean).join(" · ");
  return h("li", {},
    h("a", { href: `#/recipe/${encodeURIComponent(item.id)}` },
      h("div", { class: "title" }, item.title),
      h("div", { class: "meta" }, meta),
      h("div", { class: "chips" }, (item.tags || []).map(chip))));
}

function fact(label, value) {
  return value === null || value === undefined || value === "" ? null : h("div", { class: "meta" }, `${label}: ${value}`);
}

function safeLink(url) {
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "https:" || parsed.protocol === "http:") {
      return h("a", { href: parsed.href, rel: "noopener noreferrer", target: "_blank" }, parsed.hostname);
    }
  } catch (_) { /* not a URL: shown as text */ }
  return String(url);
}

function lineText(line) {
  if (line.text) return line.text;
  return [line.amount, line.unit, line.ingredient_id].filter(Boolean).join(" ");
}

// A derived tag is shown together with the rule that produced it and that rule's limits.
function ruleList(tags) {
  const items = [];
  for (const tag of tags) {
    if (typeof tag !== "object" || tag.basis !== "derived") continue;
    const entry = (vocabulary || []).find((candidate) => candidate.id === tag.id);
    const rule = entry && entry.rule;
    if (!rule) continue;
    const text = (rule.translations && rule.translations[lang]) || rule;
    items.push(h("details", { class: "panel" },
      h("summary", {}, tagName(tag.id), " · ", t("derived")),
      h("p", {}, text.statement),
      text.limits ? h("p", { class: "meta" }, text.limits) : null,
      h("p", { class: "meta" }, tag.rule || "")));
  }
  return items.length ? [h("h2", {}, t("tags")), items] : null;
}

async function recipeView(id) {
  const recipe = await api(`/v1/recipes/${encodeURIComponent(id)}`);
  const content = recipe.content || {};
  const steps = content.steps || [];
  const sections = [];
  for (const step of steps) {
    const last = sections[sections.length - 1];
    if (last && last.name === (step.section || null)) last.items.push(step);
    else sections.push({ name: step.section || null, items: [step] });
  }
  return h("div", {},
    h("a", { class: "back", href: "#/" }, t("back")),
    h("h1", {}, content.title || id),
    h("div", { class: "chips" }, (recipe.tags || []).map(chip)),
    h("div", { class: "panel" },
      fact(t("servings"), content.servings), fact(t("prep"), content.prep_time),
      fact(t("cook"), content.cook_time), fact(t("total"), content.total_time),
      fact(t("author"), content.author), fact(t("license"), recipe.license || content.license),
      fact(t("revision"), recipe.revision),
      content.source_url ? h("div", { class: "meta" }, `${t("source")}: `, safeLink(content.source_url)) : null),
    ruleList(recipe.tags || []),
    h("h2", {}, t("ingredients")),
    h("ul", { class: "lines" }, (content.ingredients || []).map((line) => h("li", {}, lineText(line)))),
    h("h2", {}, t("steps")),
    sections.map((section) => [
      section.name ? h("h3", {}, section.name) : null,
      h("ol", { class: "steps" }, section.items.map((step) => h("li", {}, step.text))),
    ]),
    h("p", { class: "meta" }, t("unknown_note")));
}

// --- routing ---------------------------------------------------------------------------------
async function route() {
  root.replaceChildren();
  try {
    if (!vocabulary) {
      try { vocabulary = (await api("/v1/tags")).tags || []; }
      catch (error) { if (error.status === 401) throw error; vocabulary = []; }
    }
    const path = location.hash.slice(1).split("?")[0];
    const match = path.match(/^\/recipe\/(.+)$/);
    root.append(match ? await recipeView(decodeURIComponent(match[1])) : await listView());
  } catch (error) {
    root.append(problem(error));
  }
}

document.getElementById("theme").append(themeButton());
document.documentElement.lang = lang;
document.title = `Interdata · ${t("title")}`;
window.addEventListener("hashchange", route);
route();
