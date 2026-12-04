# Kiprop & company

A single-page static site. No build step, no dependencies.

- `index.html` content
- `styles.css` styling (black, white, one green accent)
- `favicon.svg` icon

## Run locally

    python3 -m http.server 8000

Then open http://localhost:8000.

## Deploy

Works as-is on GitHub Pages (Settings, Pages, deploy from `main`), Netlify or Cloudflare Pages.

## Edit

- Email and copy placeholders live in `index.html` (search for `hello@example.com`).
- The green accent is `--green` at the top of `styles.css`.
- The wordmark uses Papyrus where installed (Windows, macOS) and falls back to a serif elsewhere.
