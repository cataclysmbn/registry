/**
 * Generate mod pages directly from manifest YAML files.
 * This replaces the separate generate script for mod pages.
 */

import { readdir, readFile } from "node:fs/promises"
import { join } from "node:path"
import * as YAML from "@std/yaml"
import * as v from "valibot"
import { type ModManifest, ModManifest as ModManifestSchema } from "../../src/schema/manifest.ts"
import { resolveManifestIconUrl } from "../../src/utils/icon.ts"
import { resolveSourceUpdatedAt, type SourceUpdatedCache } from "../../src/utils/source_updated.ts"
import type { MetaData } from "@lumeland/plugin-metas"

export const layout = "mod.tsx"
export const lang = ["en", "ko", "ja"]

/**
 * Load all manifests from the registry-index/manifests directory.
 */
type ModPageSourceData = {
  manifests: ModManifest[]
  sourceUpdatedAtById: Record<string, string>
}

let modPageSourceData: Promise<ModPageSourceData> | undefined

const loadManifests = async (): Promise<ModManifest[]> => {
  const manifests: ModManifest[] = []
  const manifestDir = join(import.meta.dirname, "../../registry-index/manifests")

  for (const entry of await readdir(manifestDir, { withFileTypes: true })) {
    // Skip example files
    if (!entry.isFile() || !/\.ya?ml$/.test(entry.name) || entry.name.startsWith("_")) continue

    const path = join(manifestDir, entry.name)
    try {
      const manifest = v.parse(ModManifestSchema, YAML.parse(await readFile(path, "utf8")))
      manifests.push(manifest)
    } catch (error) {
      console.error(`Error loading ${path}: ${error}`)
    }
  }

  return manifests
}

const loadModPageSourceData = async (): Promise<ModPageSourceData> => {
  const manifests = await loadManifests()
  const cache: SourceUpdatedCache = new Map()
  const entries = await Promise.all(
    manifests.map(async (manifest) => [manifest.id, await resolveSourceUpdatedAt(manifest, cache)]),
  )

  return {
    manifests,
    sourceUpdatedAtById: Object.fromEntries(entries.filter((entry) => entry[1])) as Record<
      string,
      string
    >,
  }
}

/** Find parent mod if this mod has one */
const findParentMod = (
  manifest: ModManifest,
  allManifests: ModManifest[],
): ModManifest | undefined => {
  if (!manifest.parent) return undefined
  const parentId = manifest.parent.toLowerCase()
  return allManifests.find((m) => m.id.toLowerCase() === parentId)
}

/** Find submods (children) for this mod */
const findSubmods = (
  manifest: ModManifest,
  allManifests: ModManifest[],
): ModManifest[] => {
  const modId = manifest.id.toLowerCase()
  return allManifests.filter((m) => m.parent?.toLowerCase() === modId)
}

export default async function* ({ lang }: Lume.Data) {
  modPageSourceData ??= loadModPageSourceData()
  const { manifests, sourceUpdatedAtById } = await modPageSourceData

  yield* manifests.map((manifest) => {
    const iconUrl = resolveManifestIconUrl(manifest)
    return {
      url: `/mods/${manifest.id}/`,
      id: manifest.id,
      title: manifest.display_name,
      metas: {
        title: manifest.display_name,
        description: manifest.short_description,
        image: iconUrl,
        type: "article",
        lang,
        site: "=siteName",
        keywords: ["Cataclysm: Bright Nights", "BN", "mod"].concat(manifest.tags ?? []),
      } satisfies MetaData,
      jsonLd: {
        "@type": "SoftwareApplication",
        name: manifest.display_name,
        description: manifest.short_description,
        version: manifest.version,
        author: manifest.author.map((name) => ({
          "@type": "Person",
          name,
        })),
        applicationCategory: "Game Modification",
        operatingSystem: "Cross-platform",
        downloadUrl: manifest.source.url,
        ...(manifest.homepage && { url: manifest.homepage }),
        ...(manifest.license && { license: manifest.license }),
        ...(iconUrl && { image: iconUrl }),
      },
      tags: ["mod"],
      manifest,
      sourceUpdatedAt: sourceUpdatedAtById[manifest.id],
      sourceUpdatedAtById,
      parentMod: findParentMod(manifest, manifests),
      submods: findSubmods(manifest, manifests),
      allManifests: manifests, // Pass all manifests for dependency resolution
    }
  })
}
