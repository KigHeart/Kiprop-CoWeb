# Kiprop & Company

A responsive, single-page website for Kiprop & Company.

## Stack

- Semantic HTML
- CSS (responsive layouts, no framework)
- Small vanilla JavaScript enhancement
- Google Fonts: Manrope and DM Mono, with system fallbacks

There is no build step, package manager or application runtime.

## Run locally

```sh
python3 -m http.server 8000
```

Open http://localhost:8000.

## Deploy

The site is static and can be deployed directly from the repository root using GitHub Pages, Cloudflare Pages or Netlify.

## Site structure

- Intro / positioning
- Approach
- Capabilities
- Selected initiatives
- Working principle
- Contact

Update the copy and project destinations in `index.html`. Visual tokens and responsive rules live in `styles.css`.
