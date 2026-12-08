import { randomUUID } from "node:crypto"
import { readFile, unlink, writeFile } from "node:fs/promises"
import { dirname, extname, join } from "node:path"
import { toData } from "@lumeland/core/loaders/module.ts"
import type Site from "@lumeland/core/site.ts"
import { JsxEngine } from "@lumeland/plugin-jsx"
import { transformLinguiMacroWithSwc } from "./lingui_swc.ts"

const moduleLoader = async (path: string) => {
  const transformed = await transformLinguiMacroWithSwc(
    await readFile(path, "utf8"),
    path,
    "@lumeland/ssx",
  )
  if (!transformed) return toData(await import(path))

  // Keep the compiled module next to the source so its relative imports resolve.
  const tempPath = join(dirname(path), `.lingui-macro-${randomUUID()}${extname(path)}`)
  await writeFile(tempPath, transformed)
  try {
    return toData(await import(tempPath))
  } finally {
    await unlink(tempPath)
  }
}

/** Load JSX pages like Lume's JSX plugin. Compile Lingui macros before the page import. */
export const jsxLingui = () => (site: Site) => {
  site.loadPages([".jsx", ".tsx"], {
    loader: moduleLoader,
    engine: new JsxEngine(),
    pageSubExtension: ".page",
  })
}
