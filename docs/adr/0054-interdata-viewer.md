# ADR 0054: A small read-only viewer is served by the Interdata service itself

Status: Accepted for F43 (viewer); not one of the product clients
Date: 2026-11-30

## Context
The customer asked on 2026-11-30 for a simple web page that uses the REST API to look at,
list, search and filter published recipes, in a light and a dark theme without pure black or
pure white. It is for looking at the data set while the app clients do not exist. The product
web clients are Vue 3 shells (F22, ADR 0007) and need their own specification; this is not
one of them.

## Alternatives
- *A separate Vue project.* The right shape for the product clients, but a build chain, a
  second deployment and a CORS setting for a page that only reads.
- *A static site next to the service.* Needs a second container or proxy rule and CORS.
- *Inline script and style in one HTML file.* One file less, but it would need
  `'unsafe-inline'` in the content security policy.

## Decision
- Three static files in `interdata/web/` (HTML, CSS, JavaScript, no framework, no build, no
  third-party code) are compiled into the binary and served at `/ui`, `/ui/app.css`,
  `/ui/app.js`; `/` redirects to `/ui`. They carry no data, so no secret is needed for them.
- The page calls the public read API of the same origin only. It lists, searches (`q`), filters
  by tag and language and shows one recipe with its derived tags and, for each, the rule and
  its limits from the vocabulary. It does the same for published ingredients (name, aliases, form, category, declared
  allergens, nutrients per 100 g, source). It never uploads or moderates. A second view shows the moderation queue, its counts and
  each waiting upload with its findings, read-only, with the moderator token or the access
  token.
- Responses carry `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src
  'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`,
  `nosniff` and no referrer. API data only becomes text nodes, never markup.
- When reading or moderation needs a token, the page asks for it and keeps it in
  `sessionStorage` of that tab. The theme choice (automatic, light, dark) is the only thing kept in `localStorage`.
- Labels exist in English and German, picked from the browser language.

## Consequences
- The viewer is as available as the service and needs no extra operation.
- Changing the page means rebuilding the service image.
- Images and ingredient names are not shown (structured lines show the catalogue id); both are
  left for the product clients.
- It does not replace the transparency work of F43-THRESHOLDS for the product clients.
