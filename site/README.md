# Coremine documentation site

The source of https://coremine.prrp.fun: Astro Starlight, with Pagefind search, light and dark
themes, and no runtime requests to third parties (fonts are bundled).

```sh
npm --prefix site ci
npm --prefix site run build      # writes site/dist/
npm --prefix site test           # checks the generated content
```

**Single source.** Every page except the landing page (`src/content/docs/index.mdx`) is generated
by `scripts/sync-docs.mjs`. It draws on:

- `docs/*.md`, with the walkthrough split into one page per part;
- the IDLs, for the program reference;
- the documented exports of the TypeScript client, for the API reference;
- `CHANGELOG.md` and `docs/releases/`, for the changelog.

To change a page, edit its source in the repository, not the generated file. Links between
published docs become site routes, and links to anything else in the repository go to its
source on GitHub. The build fails on any broken internal link or anchor
(`starlight-links-validator`).

Code samples come from tested files. `solana/tests/docs-sync.test.ts` checks that each marked
sample equals its region in `solana/examples/game-kit-example.ts`, which
`game-kit-example.test.ts` runs against LiteSVM.

**Deploy (coordinating machine):**

- Cloudflare Pages project: `coremine-docs`
- Build command: `npm ci && npm run build`
- Root directory: `site`
- Output directory: `dist`
- Custom domain: `coremine.prrp.fun`

`evidence/` holds screenshots of the landing page and two content pages, at desktop and phone
widths, in light and dark.
