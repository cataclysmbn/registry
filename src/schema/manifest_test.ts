import { assertEquals, assertThrows } from "@std/assert"
import * as v from "valibot"
import {
  completedDependencies,
  ModId,
  ModIdPattern,
  ModManifest,
  ModManifestWithDefaults,
  SemVerRange,
} from "./manifest.ts"

const baseManifest = {
  schema_version: "1.0",
  id: "test_package",
  display_name: "Test Package",
  short_description: "A test package",
  author: ["Tester"],
  license: "CC-BY-SA-4.0",
  version: "1.0.0",
  source: {
    type: "github_archive",
    url: "https://github.com/example/test/archive/refs/heads/main.zip",
  },
}

Deno.test("ModManifest - accepts game mod IDs with uppercase and spaces", () => {
  const manifest = v.parse(ModManifest, {
    ...baseManifest,
    id: "XE038 Patch",
    dependencies: { "Sudo Requiem": ">=1.0.0" },
  })

  assertEquals(manifest.id, "XE038 Patch")
  assertEquals(manifest.dependencies?.["Sudo Requiem"], ">=1.0.0")
})

Deno.test("ModManifestWithDefaults - skips incomplete or invalid dependency rows", () => {
  const dependencies = completedDependencies([
    ["bn", ">=0.9.1"],
    ["", ""],
    ["XE038", ""],
    ["broken", ">"],
  ])
  const manifest = v.parse(ModManifestWithDefaults, {
    ...baseManifest,
    dependencies: Object.fromEntries(dependencies),
  })

  assertEquals(manifest.dependencies, { bn: ">=0.9.1" })
})

Deno.test("ModManifest - accepts soundpack package type", () => {
  const manifest = v.parse(ModManifest, {
    ...baseManifest,
    package_type: "soundpack",
    categories: ["sound"],
  })

  assertEquals(manifest.package_type, "soundpack")
})

Deno.test("ModManifest - rejects unknown package type", () => {
  assertThrows(() =>
    v.parse(ModManifest, {
      ...baseManifest,
      package_type: "tileset",
    })
  )
})

Deno.test("ModManifest - accepts Lua metadata", () => {
  const manifest = v.parse(ModManifest, {
    ...baseManifest,
    modinfo_url: "https://raw.githubusercontent.com/example/test/main/modinfo.json",
    uses_lua: true,
    lua_api_version: 2,
  })

  assertEquals(manifest.uses_lua, true)
  assertEquals(manifest.lua_api_version, 2)
})

// Tests for SemVerRange schema
Deno.test("SemVerRange - exact version", () => {
  assertEquals(v.safeParse(SemVerRange, "1.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "0.9.1").success, true)
})

Deno.test("SemVerRange - comparison operators", () => {
  assertEquals(v.safeParse(SemVerRange, ">=1.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, ">1.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "<=2.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "<2.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "=1.0.0").success, true)
})

Deno.test("SemVerRange - caret ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "^1.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "^0.2.3").success, true)
  assertEquals(v.safeParse(SemVerRange, "^1.2.x").success, true)
})

Deno.test("SemVerRange - tilde ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "~1.2.3").success, true)
  assertEquals(v.safeParse(SemVerRange, "~1.2").success, true)
  assertEquals(v.safeParse(SemVerRange, "~1").success, true)
})

Deno.test("SemVerRange - x-ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "*").success, true)
  assertEquals(v.safeParse(SemVerRange, "1.x").success, true)
  assertEquals(v.safeParse(SemVerRange, "1.2.x").success, true)
  assertEquals(v.safeParse(SemVerRange, "1.X").success, true)
  assertEquals(v.safeParse(SemVerRange, "1.*").success, true)
})

Deno.test("SemVerRange - hyphen ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "1.0.0 - 2.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "1.2 - 2.3.4").success, true)
})

Deno.test("SemVerRange - compound ranges", () => {
  assertEquals(v.safeParse(SemVerRange, ">=1.0.0 <2.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, ">=1.2.3 <1.2.4").success, true)
})

Deno.test("SemVerRange - or ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "1.2.7 || >=1.2.9 <2.0.0").success, true)
  assertEquals(v.safeParse(SemVerRange, ">=1.0.0 <2.0.0 || >=3.0.0").success, true)
})

Deno.test("SemVerRange - prerelease", () => {
  assertEquals(v.safeParse(SemVerRange, ">=1.2.3-alpha.0").success, true)
  assertEquals(v.safeParse(SemVerRange, "~1.2.3-beta.2").success, true)
})

Deno.test("SemVerRange - rejects invalid ranges", () => {
  assertEquals(v.safeParse(SemVerRange, "").success, false)
  assertEquals(v.safeParse(SemVerRange, "not-a-version").success, false)
  assertEquals(v.safeParse(SemVerRange, "abc").success, false)
})

// Tests for ModId schema
Deno.test("ModId - valid lowercase with underscores", () => {
  assertEquals(v.safeParse(ModId, "arcana_patch").success, true)
  assertEquals(v.safeParse(ModId, "test_mod").success, true)
})

Deno.test("ModId - valid lowercase with dashes", () => {
  assertEquals(v.safeParse(ModId, "arcana-patch").success, true)
  assertEquals(v.safeParse(ModId, "test-mod").success, true)
})

Deno.test("ModId - valid starting with number", () => {
  assertEquals(v.safeParse(ModId, "3x_healing").success, true)
  assertEquals(v.safeParse(ModId, "123mod").success, true)
})

Deno.test("ModId - accepts game IDs with uppercase and spaces", () => {
  assertEquals(v.safeParse(ModId, "Arcana").success, true)
  assertEquals(v.safeParse(ModId, "Test Mod").success, true)
})

Deno.test("ModId - rejects URL delimiter and control characters", () => {
  assertEquals(v.safeParse(ModId, "mod#1").success, false)
  assertEquals(v.safeParse(ModId, "mod?1").success, false)
  assertEquals(v.safeParse(ModId, "mod/sub").success, false)
  assertEquals(v.safeParse(ModId, "mod\nsub").success, false)
})

Deno.test("ModId - rejects empty string", () => {
  assertEquals(v.safeParse(ModId, "").success, false)
})

Deno.test("ModIdPattern - matches game mod IDs", () => {
  assertEquals(ModIdPattern.test("arcana"), true)
  assertEquals(ModIdPattern.test("Arcana Patch"), true)
  assertEquals(ModIdPattern.test("3x_healing"), true)
  assertEquals(ModIdPattern.test("mod123"), true)
})
