// The Coremine documentation site (https://coremine.prrp.fun). Content is generated from the
// repository by scripts/sync-docs.mjs; only src/content/docs/index.mdx is written here.
import { defineConfig, passthroughImageService } from "astro/config";
import starlight from "@astrojs/starlight";
import starlightLinksValidator from "starlight-links-validator";

export default defineConfig({
  site: "https://coremine.prrp.fun",
  image: { service: passthroughImageService() },
  integrations: [
    starlight({
      title: "Coremine",
      description: "A coin you mine with time: sequential work, checked on Solana.",
      logo: { src: "./src/assets/logo.svg", alt: "Coremine" },
      favicon: "/favicon.svg",
      social: [{ icon: "github", label: "Coremine on GitHub", href: "https://github.com/happybigmtn/coremine" }],
      editLink: { baseUrl: "https://github.com/happybigmtn/coremine/edit/main/" },
      lastUpdated: false,
      components: { PageTitle: "./src/components/PageTitle.astro" },
      customCss: [
        "@fontsource/schibsted-grotesk/400.css",
        "@fontsource/schibsted-grotesk/600.css",
        "@fontsource/schibsted-grotesk/800.css",
        "@fontsource-variable/literata",
        "./src/styles/theme.css",
      ],
      sidebar: [
        { label: "Start here", items: ["overview", "quickstart", "game-integration", "tokenomics", "networks"] },
        { label: "How it works", items: [{ autogenerate: { directory: "how-it-works" } }] },
        { label: "Reference", items: ["reference/mining-program", "reference/gate", "reference/worker-cli",
          "reference/typescript-api"] },
        { label: "Security", items: ["security", "security/independent-review-2026-10-21", "security/production-gaps"] },
        { label: "Changelog", items: [{ autogenerate: { directory: "changelog" } }] },
      ],
      plugins: [starlightLinksValidator({ errorOnFallbackPages: false, errorOnInvalidHashes: true })],
    }),
  ],
});
