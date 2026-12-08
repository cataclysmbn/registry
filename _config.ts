import { createHash } from "node:crypto"
import lume from "@lumeland/lume"
import date from "@lumeland/plugin-date"
import pagefind from "@lumeland/plugin-pagefind"
import { jsxLingui } from "./src/plugins/jsx_lingui.ts"
import metas from "@lumeland/plugin-metas"
import sitemap from "@lumeland/plugin-sitemap"
import esbuild from "@lumeland/plugin-esbuild"
import modifyUrls from "@lumeland/plugin-modify-urls"
import relativeUrls from "@lumeland/plugin-relative-urls"
import minifyHTML from "@lumeland/plugin-minify-html"
import robots from "@lumeland/plugin-robots"
import jsonLd from "@lumeland/plugin-json-ld"
import multilanguage from "@lumeland/plugin-multilanguage"
import { linguiMacroPlugin } from "./src/plugins/esbuild_lingui_macro.ts"

const site = lume({ src: "./site", dest: "./_site" })

// Exit with code 1 when the build fails. `lume build` prints the error and exits with code 0.
let built = false
site.addEventListener("afterBuild", () => {
  built = true
})
process.on("beforeExit", () => {
  if (!built) process.exitCode = 1
})

// Bundle client scripts (must be before metas)
site.add("app/main.tsx")
site.add("mods/filter.ts")
site.use(
  esbuild({
    options: {
      tsconfig: "app/tsconfig.json",
      minify: true,
      define: { "process.env.NODE_ENV": '"production"' },
      plugins: [linguiMacroPlugin()],
    },
  }),
)

site.use(
  pagefind({
    componentUI: { cssFile: "/pagefind/ui.css", jsFile: "/pagefind/ui.js" },
  }),
)

// Rename assets linked with a `hash` attribute to `name-<content hash>.ext`
const fingerprints = new Map<string, Promise<string>>()
const fingerprint = async (path: string) => {
  const content = await site.getContent(path, true)
  const file = [...site.pages, ...site.files].find((file) => file.data.url === path)
  if (!content || !file) throw new Error(`Unable to find the file "${path}"`)
  const hash = createHash("sha1").update(content).digest("hex").slice(0, 10)
  return (file.data.url = path.replace(/(\.\w+)$/, `-${hash}$1`))
}
site.addEventListener("beforeUpdate", () => fingerprints.clear())
site.use(
  modifyUrls({
    fn: (url, page, element) => {
      if (!element?.hasAttribute("hash")) return url
      element.removeAttribute("hash")
      const path = new URL(url, new URL(page.data.url, "file:")).pathname
      if (!fingerprints.has(path)) fingerprints.set(path, fingerprint(path))
      return fingerprints.get(path)!
    },
  }),
)

// Core plugins
site.use(relativeUrls())
site.use(
  multilanguage({
    languages: ["en", "ko", "ja"],
    defaultLanguage: "en",
  }),
)
site.use(date())
site.use(jsxLingui())
site.use(metas())
site.use(sitemap())
site.use(robots())
site.use(jsonLd())
site.use(minifyHTML())

site.copy("generated")
site.copy([".svg", ".txt"])
site.add("assets/styles.css")
site.add("manifest-generator.css")

// Global data
site.data("layout", "base.tsx")
site.data("siteName", "BN Mod Registry")
site.data("siteDescription", "Community mod registry for Cataclysm: Bright Nights")
site.data("siteUrl", "https://cataclysmbn.github.io/registry")

export default site
