/**
 * Registry Manifest Schema for Cataclysm: Bright Nights Mods
 *
 * This schema defines the structure of manifest files that wrap external mod sources.
 * Unlike the game's modinfo.json, this provides versioning, download URLs, and
 * supports modpacks where multiple mods exist in a single repository.
 */

import * as v from "valibot"
import * as semver from "@std/semver"
import { store } from "../../site/app/components/manifest-generator/store.ts"
import { computed } from "@preact/signals"
/**
 * Custom valibot action for validating SemVer strings.
 * Uses @std/semver for parsing.
 */
export const semVerCheck = () =>
  v.custom<`${string}.${string}.${string}`>(
    (value) => typeof value === "string" && semver.canParse(value),
    "Invalid SemVer format. Use MAJOR.MINOR.PATCH (e.g., 1.0.0)",
  )

/**
 * SemVerRange schema - validates semver range strings using @std/semver.
 * Supports npm-style version constraints:
 * - ">=0.9.1" - version 0.9.1 or higher
 * - "^1.0.0" - compatible with 1.0.0 (1.x.x)
 * - "~1.2.0" - approximately 1.2.0 (1.2.x)
 * - ">=1.0.0 <2.0.0" - range
 * - "*" - any version
 */
export const SemVerRange = v.pipe(
  v.string("Version constraint must be a string"),
  v.minLength(1, "Version constraint cannot be empty"),
  v.custom<string>(
    (value) => typeof value === "string" && semver.tryParseRange(value) !== undefined,
    "Invalid SemVer range format. Use npm-style constraints (e.g., >=1.0.0, ^1.0.0, ~1.2.0, 1.x, *)",
  ),
)
export type SemVerRange = v.InferOutput<typeof SemVerRange>

/**
 * Pattern for game mod IDs used in modinfo.json.
 * - Must not be empty or all whitespace
 * - May contain uppercase letters and spaces because the game accepts them
 * - Must not contain path, query, fragment, or control characters used by generated URLs
 * Used for `id`, `parent`, and dependency keys.
 */
export const ModIdPattern = /^(?=.*\S)[^/\\?#]+$/

/**
 * ModId schema - reusable for id, parent, and dependency keys.
 */
export const ModId = v.pipe(
  v.string("Mod ID must be a string"),
  v.minLength(1, "Mod ID cannot be empty"),
  v.regex(ModIdPattern, "Mod ID cannot be empty or contain /, \\, ?, or #"),
  v.check((value) => !/\p{Cc}/u.test(value), "Mod ID cannot contain control characters"),
)
export type ModId = v.InferOutput<typeof ModId>

/**
 * Dependencies in npm package.json style: { "mod_id": "version_constraint", ... }
 * Version constraints follow node-semver format:
 * - ">=0.9.1" - version 0.9.1 or higher
 * - "^1.0.0" - compatible with 1.0.0 (1.x.x)
 * - "~1.2.0" - approximately 1.2.0 (1.2.x)
 * - ">=1.0.0 <2.0.0" - range
 *
 * Special: "bn" is the base game (Bright Nights)
 */
export const Dependencies = v.record(
  ModId,
  SemVerRange,
  'Dependencies object: { "mod_id": "version_constraint" }. "bn" is the base game.',
)
export type Dependencies = v.InferOutput<typeof Dependencies>

/** Supported autoupdate strategies */
export const AutoupdateType = v.picklist(["tag", "commit"], "Method to check for new versions")
export type AutoupdateType = v.InferOutput<typeof AutoupdateType>

/** Source types for mod archives */
export const SourceType = v.picklist(
  ["github_archive", "gitlab_archive", "direct_url"],
  "Type of source archive",
)
export type SourceType = v.InferOutput<typeof SourceType>

/** Registry package kind. */
export const PackageType = v.picklist(
  ["mod", "soundpack"],
  "Type of package contained in the source archive",
)
export type PackageType = v.InferOutput<typeof PackageType>

/**
 * Autoupdate configuration for automatic version tracking.
 * Used by CI to detect new releases and update manifests.
 */
export const AutoupdateConfig = v.looseObject({
  type: AutoupdateType,
  update_url: v.optional(v.string("URL to check for updates. If omitted, uses homepage.")),
  branch: v.optional(v.string('Branch to track when type is "commit"')),
  regex: v.optional(
    v.string("Regex filter for tags (PCRE2). Only tags matching this pattern are considered."),
  ),
})
export type AutoupdateConfig = v.InferOutput<typeof AutoupdateConfig>

/**
 * Source configuration - defines where to download the mod from.
 * Supports modpacks where a specific subdirectory contains the actual mod.
 */
export const ModSource = v.object({
  type: SourceType,
  url: v.pipe(v.string("Direct download URL for the archive (ZIP)"), v.url("Invalid URL format")),
  commit_sha: v.optional(
    v.pipe(
      v.string("Git commit SHA for immutability verification"),
      v.regex(/^[a-f0-9]{40}$/, "Invalid SHA format (must be 40 hex characters)"),
    ),
  ),
  extract_path: v.optional(
    v.string(
      'Path inside the archive where the mod is located. For standalone mods, use "." or omit.',
    ),
  ),
})
export type ModSource = v.InferOutput<typeof ModSource>

/** Common SPDX licenses */
export const CommonLicenses = [
  "MIT",
  "Apache-2.0",
  "GPL-2.0-only",
  "GPL-2.0-or-later",
  "GPL-3.0-only",
  "GPL-3.0-or-later",
  "LGPL-2.1-only",
  "LGPL-2.1-or-later",
  "LGPL-3.0-only",
  "LGPL-3.0-or-later",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "MPL-2.0",
  "AGPL-3.0-only",
  "AGPL-3.0-or-later",
  "Unlicense",
  "CC0-1.0",
  "CC-BY-3.0",
  "CC-BY-SA-3.0",
  "CC-BY-4.0",
  "CC-BY-SA-4.0",
  "CC-BY-NC-4.0",
  "CC-BY-NC-SA-4.0",
  "WTFPL",
  "Zlib",
  "ALL-RIGHTS-RESERVED",
] as const

export const License = v.string("License identifier. Recommended to use SPDX IDs.")

export const SemVer = v.custom<string>(
  (value) => typeof value === "string" && semver.canParse(value),
  "Invalid SemVer format. Use MAJOR.MINOR.PATCH (e.g., 1.0.0)",
)

export const YankedInfo = v.object({
  reason: v.pipe(
    v.string("Reason this mod was yanked from active use"),
    v.minLength(1, "Yanked reason cannot be empty"),
  ),
})
export type YankedInfo = v.InferOutput<typeof YankedInfo>

export const Version = v.pipe(
  v.string(
    "Current version of the mod. Must follow Semantic Versioning 2.0.0 (MAJOR.MINOR.PATCH).",
  ),
  SemVer,
)

/**
 * Historical release information for a manifest.
 * Intended for per-mod details pages; large lists may omit it for bandwidth.
 */
export const ModRelease = v.object({
  version: Version,
  source: ModSource,
  released_at: v.optional(
    v.pipe(
      v.string("ISO 8601 timestamp for when this release was published"),
      v.isoTimestamp("Invalid ISO 8601 timestamp format"),
    ),
  ),
})
export type ModRelease = v.InferOutput<typeof ModRelease>

/**
 * Field definitions used by both ModManifest and ModManifestWithDefaults.
 * Single source of truth - no duplication.
 */
const manifestFields = {
  schema_version: v.literal("1.0", "Schema version for forward compatibility"),
  package_type: v.optional(PackageType),
  id: ModId,
  display_name: v.string("Human-readable display name"),
  short_description: v.pipe(
    v.string("Short description, max 200 characters"),
    v.maxLength(200, "Short description must be 200 characters or less"),
  ),
  description: v.optional(v.string("Full description of the mod")),
  author: v.array(v.string("Mod author(s)")),
  license: v.fallback(License, "ALL-RIGHTS-RESERVED"),
  homepage: v.optional(
    v.pipe(
      v.string("URL to mod homepage, repository, or documentation"),
      v.url("Invalid URL format"),
    ),
  ),
  version: Version,
  previous_releases: v.optional(v.array(ModRelease, "Optional history of previous releases")),
  yanked: v.optional(YankedInfo),
  dependencies: v.optional(Dependencies),
  conflicts: v.optional(Dependencies),
  source: ModSource,
  categories: v.optional(
    v.array(
      v.string(),
      'Categories for organization: "content", "qol", "overhaul", "sound", "graphics"',
    ),
  ),
  tags: v.optional(v.array(v.string(), "Freeform tags for search")),
  icon_url: v.optional(
    v.pipe(v.string("URL to icon image (PNG/SVG/WebP/AVIF/JPG/GIF, max 160x160)")),
  ),
  modinfo_url: v.optional(
    v.pipe(v.string("URL to the raw modinfo.json file"), v.url("Invalid modinfo.json URL format")),
  ),
  uses_lua: v.optional(v.boolean("Whether this mod declares Lua API usage in modinfo.json")),
  lua_api_version: v.optional(
    v.pipe(
      v.number("Lua API version required by this mod"),
      v.integer("Lua API version must be an integer"),
    ),
  ),
  autoupdate: v.optional(AutoupdateConfig),
  parent: v.optional(ModId),
  last_updated: v.optional(
    v.pipe(
      v.string("ISO 8601 timestamp of when the manifest was last updated"),
      v.isoTimestamp("Invalid ISO 8601 timestamp format"),
    ),
  ),
} as const

/**
 * Base manifest schema without semantic checks.
 * Used internally for building the full schema.
 */
const ModManifestBase = v.object(manifestFields)
type ModManifestBase = v.InferOutput<typeof ModManifestBase>

/**
 * Main manifest schema for a mod in the registry.
 * This wraps external mod sources with versioning and metadata.
 * Includes semantic validation checks using v.pipe() with v.check().
 */
export const ModManifest = v.pipe(
  ModManifestBase,
  // Semantic check: previous releases must not include current and must be unique
  v.check((manifest: ModManifestBase) => {
    const prev = manifest.previous_releases
    if (!prev || prev.length === 0) return true

    const versions = prev.map((r) => r.version)
    if (versions.includes(manifest.version)) return false
    return new Set(versions).size === versions.length
  }, "previous_releases must not include the current version and must not contain duplicates"),
  // Semantic check: mod cannot be its own parent
  v.check((manifest: ModManifestBase) => {
    if (!manifest.parent) return true
    return manifest.parent.toLowerCase() !== manifest.id.toLowerCase()
  }, "Mod cannot be its own parent"),
  // Semantic check: cannot both depend on and conflict with same mod
  v.check((manifest: ModManifestBase) => {
    if (!manifest.dependencies || !manifest.conflicts) return true
    const depIds = new Set(Object.keys(manifest.dependencies).map((id) => id.toLowerCase()))
    const conflictIds = Object.keys(manifest.conflicts).map((id) => id.toLowerCase())
    return !conflictIds.some((id) => depIds.has(id))
  }, "Mod cannot both depend on and conflict with the same mod"),
)
export type ModManifest = v.InferOutput<typeof ModManifest>

/**
 * Schema with defaults for generating manifest from form data.
 * Uses v.fallback() directly on manifestFields schemas.
 */
export const ModManifestWithDefaults = v.object({
  schema_version: v.fallback(manifestFields.schema_version, "1.0"),
  package_type: manifestFields.package_type,
  id: v.fallback(manifestFields.id, "my_mod"),
  display_name: v.fallback(manifestFields.display_name, "My Mod"),
  short_description: v.fallback(
    manifestFields.short_description,
    "A mod for Cataclysm: Bright Nights",
  ),
  description: manifestFields.description,
  author: v.fallback(manifestFields.author, []),
  license: v.fallback(manifestFields.license, "ALL-RIGHTS-RESERVED"),
  homepage: manifestFields.homepage,
  version: v.fallback(manifestFields.version, "0.0.0"),
  yanked: manifestFields.yanked,
  dependencies: manifestFields.dependencies,
  conflicts: manifestFields.conflicts,
  source: v.object({
    type: v.fallback(ModSource.entries.type, "github_archive"),
    url: v.fallback(
      ModSource.entries.url,
      "https://github.com/owner/repo/archive/refs/heads/main.zip",
    ),
    commit_sha: ModSource.entries.commit_sha,
    extract_path: ModSource.entries.extract_path,
  }),
  categories: manifestFields.categories,
  tags: manifestFields.tags,
  icon_url: manifestFields.icon_url,
  modinfo_url: manifestFields.modinfo_url,
  uses_lua: manifestFields.uses_lua,
  lua_api_version: manifestFields.lua_api_version,
  autoupdate: manifestFields.autoupdate,
  parent: manifestFields.parent,
})
export type ModManifestWithDefaults = v.InferOutput<typeof ModManifestWithDefaults>

const DependencyEntry = v.tuple([ModId, SemVerRange])

export const completedDependencies = (dependencies: [string, string][]): [string, string][] =>
  dependencies
    .map(([id, version]) => [id.trim(), version.trim()] as [string, string])
    .filter((dependency) => v.safeParse(DependencyEntry, dependency).success)

/**
 * Converts store state to a manifest object with defaults applied.
 * Filters out empty/undefined optional fields for clean YAML output.
 */
export const storeToManifest = computed((): ModManifestWithDefaults => {
  const dependencies = completedDependencies(
    store.dependencies.map(([id, version]) => [id, version]),
  )
  const result = v.parse(ModManifestWithDefaults, {
    schema_version: "1.0",
    package_type: undefined,
    id: store.id || undefined,
    display_name: store.displayName || undefined,
    short_description: store.shortDescription || undefined,
    description: store.description || undefined,
    author: store.author,
    license: store.license || undefined,
    homepage: store.homepage || undefined,
    version: store.version || undefined,
    dependencies: dependencies.length > 0 ? Object.fromEntries(dependencies) : undefined,
    source: {
      type: store.sourceType || undefined,
      url: store.sourceUrl || undefined,
      commit_sha: store.commitSha || undefined,
      extract_path: store.extractPath || undefined,
    },
    categories: store.categories.length > 0 ? store.categories : undefined,
    tags: store.tags.length > 0 ? store.tags : undefined,
    icon_url: store.iconUrl,
    autoupdate: store.enableAutoupdate
      ? {
          type: store.autoupdateType as AutoupdateType,
          branch: store.autoupdateType === "commit" ? store.autoupdateBranch : undefined,
          regex: store.autoupdateType === "tag" ? store.autoupdateRegex : undefined,
        }
      : undefined,
  })

  // Clean up empty optionals for cleaner YAML output
  const cleaned = { ...result } as Record<string, unknown>
  if (!cleaned.package_type) delete cleaned.package_type
  if (!cleaned.description) delete cleaned.description
  if (!cleaned.homepage) delete cleaned.homepage
  if (!cleaned.dependencies) delete cleaned.dependencies
  if (!cleaned.conflicts) delete cleaned.conflicts
  if (!cleaned.categories) delete cleaned.categories
  if (!cleaned.tags) delete cleaned.tags
  if (!cleaned.icon_url) delete cleaned.icon_url
  if (!cleaned.modinfo_url) delete cleaned.modinfo_url
  if (cleaned.uses_lua === undefined) delete cleaned.uses_lua
  if (cleaned.lua_api_version === undefined) delete cleaned.lua_api_version
  if (!cleaned.autoupdate) delete cleaned.autoupdate

  const source = cleaned.source as Record<string, unknown>
  if (!source.commit_sha) delete source.commit_sha
  if (!source.extract_path) delete source.extract_path

  if (cleaned.autoupdate) {
    const autoupdate = cleaned.autoupdate as Record<string, unknown>
    if (!autoupdate.branch) delete autoupdate.branch
    if (!autoupdate.regex) delete autoupdate.regex
    if (!autoupdate.update_url) delete autoupdate.update_url
  }

  return cleaned as ModManifestWithDefaults
})

/**
 * Creates a default manifest with required fields.
 * @param id - Unique identifier
 * @param displayName - Display name
 * @param url - Download URL
 * @returns Manifest with defaults
 */
export const createManifest = (id: string, displayName: string, url: string): ModManifest => ({
  schema_version: "1.0",
  id,
  display_name: displayName,
  short_description: "",
  author: [],
  license: "ALL-RIGHTS-RESERVED",
  version: "0.0.0",
  source: {
    type: "github_archive",
    url,
  },
})
