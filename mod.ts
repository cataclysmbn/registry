/**
 * BN Mod Registry - Main export
 *
 * Provides types and utilities for working with the mod registry.
 */

// Schema exports
export {
  type AutoupdateConfig,
  type AutoupdateType,
  createManifest,
  type ModManifest,
  type ModSource,
  type SourceType,
  type YankedInfo,
} from "./src/schema/manifest.ts"

export {
  type ModCategory,
  type ModInfo,
  modInfoToManifestBase,
  type ModType,
  parseModInfo,
} from "./src/schema/modinfo.ts"
