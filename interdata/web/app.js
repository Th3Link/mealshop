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
    not_found: "This item is not published.", published: "Published",
    unknown_note: "A tag that is missing does not mean the recipe lacks the property.",
    ingredient: "Search ingredients", moderation: "Moderation", recipes: "Recipes",
    pending: "Waiting for a decision", queue_empty: "Nothing is waiting.",
    moderator_locked: "Moderation needs the moderator token (or the access token).",
    open_findings: "open findings", open_lines: "open lines", written_lines: "written lines",
    received: "Received", kind_recipe: "recipe", kind_ingredient: "ingredient",
    revises: "revises", findings: "Findings", stats_recipes: "Recipes uploaded",
    stats_with_open: "with open lines", stats_open: "open lines of", stats_unmatched: "unmatched",
    stats_no_amount: "without amount", back_queue: "← Moderation", aliases: "Aliases",
    category: "Category", note: "Note", status: "Status",
    nutrients: "Nutrients per 100 g", allergens: "Declared allergens", form: "Form",
    back_ingredients: "← All ingredients",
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
    not_found: "Dieser Eintrag ist nicht veröffentlicht.", published: "Veröffentlicht",
    unknown_note: "Ein fehlendes Tag heißt nicht, dass das Rezept die Eigenschaft nicht hat.",
    ingredient: "Zutaten suchen", moderation: "Moderation", recipes: "Rezepte",
    pending: "Wartet auf eine Entscheidung", queue_empty: "Nichts wartet.",
    moderator_locked: "Die Moderation braucht den Moderator-Token (oder den Zugriffstoken).",
    open_findings: "offene Befunde", open_lines: "offene Zeilen", written_lines: "geschriebene Zeilen",
    received: "Eingegangen", kind_recipe: "Rezept", kind_ingredient: "Zutat",
    revises: "korrigiert", findings: "Befunde", stats_recipes: "Hochgeladene Rezepte",
    stats_with_open: "mit offenen Zeilen", stats_open: "offene Zeilen von", stats_unmatched: "ohne Zutat",
    stats_no_amount: "ohne Menge", back_queue: "← Moderation", aliases: "Aliase",
    category: "Kategorie", note: "Notiz", status: "Status",
    nutrients: "Nährwerte pro 100 g", allergens: "Angegebene Allergene", form: "Form",
    back_ingredients: "← Alle Zutaten",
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

function problem(error, lockedKey) {
  if (error.status === 401) return lockedView(lockedKey || "locked");
  const key = error.status === 429 ? "limited" : error.status === 404 ? "not_found" : "failed";
  return h("p", { class: "notice", role: "alert" }, t(key));
}

function lockedView(messageKey) {
  const input = h("input", { type: "password", autocomplete: "off", "aria-label": t("token") });
  const form = h("form", { class: "token" }, input, h("button", { class: "primary", type: "submit" }, t("save")));
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    stored("session", "interdata-token", input.value.trim());
    vocabulary = null;
    route();
  });
  return h("div", { class: "panel", role: "alert" }, h("p", { class: "notice" }, t(messageKey)), form);
}

function chip(tag) {
  const id = typeof tag === "string" ? tag : tag.id;
  const derived = typeof tag === "object" && tag.basis === "derived";
  return h("span", { class: derived ? "chip derived" : "chip", title: derived ? t("derived") : undefined }, tagName(id));
}

function readFilters() {
  const params = new URLSearchParams(location.hash.split("?")[1] || "");
  return { q: params.get("q") || "", ingredient: params.get("ingredient") || "", tag: params.get("tag") || "", language: params.get("language") || "" };
}

function setFilters(filters, base = "#/") {
  const params = new URLSearchParams();
  for (const [name, value] of Object.entries(filters)) if (value) params.set(name, value);
  const query = params.toString();
  location.hash = query ? `${base}?${query}` : base;
}

async function listView(kind = "recipe") {
  const ingredients = kind === "ingredient";
  const base = ingredients ? "#/ingredients" : "#/";
  const filters = readFilters();
  const search = h("input", { type: "search", value: filters.q, maxlength: "100", id: "q" });
  const ingredient = h("input", { type: "search", value: filters.ingredient, maxlength: "100", id: "ingredient" });
  const tags = h("select", { id: "tag" }, h("option", { value: "" }, t("any")));
  for (const tag of vocabulary || []) {
    tags.append(h("option", { value: tag.id, selected: tag.id === filters.tag }, tagName(tag.id)));
  }
  const language = h("input", { type: "text", value: filters.language, maxlength: "8", id: "language", placeholder: "de" });
  const apply = () => setFilters({
    q: search.value.trim(), ingredient: ingredient.value.trim(), tag: tags.value,
    language: language.value.trim().toLowerCase(),
  }, base);
  let timer = 0;
  const later = () => { clearTimeout(timer); timer = setTimeout(apply, 400); };
  search.addEventListener("input", later);
  ingredient.addEventListener("input", later);
  tags.addEventListener("change", apply);
  language.addEventListener("change", apply);

  const list = h("ul", { class: "items" });
  const footer = h("div", { class: "more" });
  const status = h("div", { "aria-live": "polite" });
  const view = h("div", {},
    h("h1", {}, ingredients ? t("ingredients") : t("title")),
    h("div", { class: "filters" },
      h("div", {}, h("label", { for: "q" }, t("search")), search),
      ingredients ? null : h("div", {}, h("label", { for: "ingredient" }, t("ingredient")), ingredient),
      h("div", {}, h("label", { for: "tag" }, t("tag")), tags),
      h("div", {}, h("label", { for: "language" }, t("language")), language)),
    status, list, footer);

  let next = null;
  async function load(after) {
    const params = new URLSearchParams({ limit: "20" });
    if (filters.q) params.set("q", filters.q);
    if (filters.ingredient && !ingredients) params.set("ingredient", filters.ingredient);
    if (filters.tag) params.set("tag", filters.tag);
    if (filters.language) params.set("language", filters.language);
    if (after) params.set("after", after);
    const page = await api(`/v1/${ingredients ? "ingredients" : "recipes"}?${params}`);
    for (const item of page.items) list.append(row(item, kind));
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

function row(item, kind) {
  const meta = [item.language, `${t("revision")} ${item.revision}`].filter(Boolean).join(" · ");
  return h("li", {},
    h("a", { href: `#/${kind === "ingredient" ? "ingredient" : "recipe"}/${encodeURIComponent(item.id)}` },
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

async function ingredientView(id) {
  const item = await api(`/v1/ingredients/${encodeURIComponent(id)}`);
  const content = item.content || {};
  const source = content.source || {};
  const nutrients = Object.entries(content.nutrients_per_100g || {});
  return h("div", {},
    h("a", { class: "back", href: "#/ingredients" }, t("back_ingredients")),
    h("h1", {}, content.name || id),
    h("div", { class: "chips" }, (item.tags || []).map(chip)),
    h("div", { class: "panel" },
      fact(t("language"), content.language), fact(t("form"), content.form),
      fact(t("category"), content.category),
      fact(t("aliases"), (content.aliases || []).join(", ")),
      fact(t("allergens"), (content.declared_allergens || []).join(", ")),
      fact(t("revision"), item.revision),
      source.name ? h("div", { class: "meta" }, `${t("source")}: ${source.name}`,
        source.version ? ` ${source.version}` : "", source.license ? ` · ${source.license}` : "",
        source.url ? [" · ", safeLink(source.url)] : null) : null,
      fact(t("note"), content.note)),
    nutrients.length ? [
      h("h2", {}, t("nutrients")),
      h("ul", { class: "lines" }, nutrients.map(([name, reading]) =>
        h("li", {}, `${name.replaceAll("_", " ")}: ${reading.amount} ${reading.unit}`))),
    ] : null);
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

// --- moderation (read-only): what waits for a decision --------------------------------------
function when(seconds) {
  return typeof seconds === "number" ? new Date(seconds * 1000).toLocaleString() : "";
}

async function queueView() {
  const [stats, queue] = await Promise.all([api("/v1/moderation/stats"), api("/v1/moderation/queue?limit=100")]);
  const list = h("ul", { class: "items" }, queue.submissions.map((entry) => {
    const meta = [
      t(`kind_${entry.kind}`), when(entry.received_at),
      entry.kind === "recipe" ? `${entry.open_lines}/${entry.lines} ${t("open_lines")}` : null,
      `${entry.open_findings} ${t("open_findings")}`,
      entry.revises ? `${t("revises")} ${entry.revises}` : null,
    ].filter(Boolean).join(" · ");
    return h("li", {}, h("a", { href: `#/submission/${encodeURIComponent(entry.id)}` },
      h("div", { class: "title" }, entry.title || entry.id),
      h("div", { class: "meta" }, meta)));
  }));
  return h("div", {},
    h("h1", {}, t("moderation")),
    h("div", { class: "panel stats" },
      h("span", {}, `${t("stats_recipes")}: ${stats.recipes}`),
      h("span", {}, `${t("stats_with_open")}: ${stats.recipes_with_open_lines}`),
      h("span", {}, `${t("stats_open")} ${stats.lines}: ${stats.open_lines}`),
      h("span", {}, `${t("stats_unmatched")}: ${stats.unmatched_lines}`),
      h("span", {}, `${t("stats_no_amount")}: ${stats.lines_without_amount}`)),
    h("h2", {}, `${t("pending")} (${queue.pending})`),
    queue.submissions.length ? list : h("p", { class: "meta" }, t("queue_empty")),
    queue.next ? h("p", { class: "meta" }, "…") : null);
}

async function submissionView(id) {
  const entry = await api(`/v1/moderation/submissions/${encodeURIComponent(id)}`);
  const content = entry.content || {};
  const findings = (entry.report && entry.report.findings) || [];
  const body = entry.kind === "recipe"
    ? [
      h("h2", {}, t("ingredients")),
      h("ul", { class: "lines" }, (content.ingredients || []).map((line) => h("li", {}, lineText(line)))),
      h("h2", {}, t("steps")),
      h("ol", { class: "steps" }, (content.steps || []).map((step) => h("li", {}, step.text))),
    ]
    : [
      fact(t("aliases"), (content.aliases || []).join(", ")),
      fact(t("category"), content.category), fact(t("note"), content.note),
    ];
  return h("div", {},
    h("a", { class: "back", href: "#/moderation" }, t("back_queue")),
    h("h1", {}, content.title || content.name || id),
    h("div", { class: "panel" },
      fact(t("status"), entry.status), fact(t("received"), when(entry.received_at)),
      fact(t("language"), content.language), fact(t("servings"), content.servings),
      fact(t("license"), content.license), fact(t("revises"), content.revises)),
    body,
    h("h2", {}, `${t("findings")} (${findings.length})`),
    h("ul", { class: "lines" }, findings.map((finding) =>
      h("li", {}, finding.open ? "" : "✓ ", finding.message))));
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
    const recipe = path.match(/^\/recipe\/(.+)$/);
    const submission = path.match(/^\/submission\/(.+)$/);
    const ingredient = path.match(/^\/ingredient\/(.+)$/);
    if (path === "/moderation" || submission) {
      try {
        root.append(submission ? await submissionView(decodeURIComponent(submission[1])) : await queueView());
      } catch (error) {
        root.append(problem(error, "moderator_locked"));
      }
      return;
    }
    if (path === "/ingredients" || ingredient) {
      root.append(ingredient ? await ingredientView(decodeURIComponent(ingredient[1])) : await listView("ingredient"));
      return;
    }
    root.append(recipe ? await recipeView(decodeURIComponent(recipe[1])) : await listView());
  } catch (error) {
    root.append(problem(error));
  }
}

document.getElementById("nav").append(
  h("a", { href: "#/" }, t("recipes")), " · ", h("a", { href: "#/ingredients" }, t("ingredients")), " · ",
  h("a", { href: "#/moderation" }, t("moderation")));
document.getElementById("theme").append(themeButton());
document.documentElement.lang = lang;
document.title = `Interdata · ${t("title")}`;
window.addEventListener("hashchange", route);
route();
