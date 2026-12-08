/**
 * Checks that the Rust registry CLI agrees with the valibot schema and `@std/yaml` formatting the
 * site uses. Tests that run the CLI need `REGISTRY_BIN`; run them with `pnpm test:parity`.
 */

import { spawnSync } from "node:child_process"
import { copyFile, mkdtemp, readdir, readFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { test } from "node:test"
import { assertEquals } from "@std/assert"
import * as YAML from "@std/yaml"
import { toJsonSchema } from "@valibot/to-json-schema"
import * as v from "valibot"
import { stringifyManifest } from "../utils/stringify.ts"
import { ModManifest } from "./manifest.ts"

const manifestDir = "registry-index/manifests"
const bin = process.env.REGISTRY_BIN

const manifestNames = async () =>
  (await readdir(manifestDir, { withFileTypes: true }))
    .filter((e) => e.isFile() && /\.(ya?ml|json)$/.test(e.name) && !/^[_.]/.test(e.name))
    .map((e) => e.name)
    .sort()

const run = (...args: string[]) => {
  const output = spawnSync(bin!, args, { stdio: ["ignore", "ignore", "pipe"], encoding: "utf8" })
  return { success: output.status === 0, stderr: output.stderr }
}

test("Rust CLI embeds the valibot JSON Schema", async () => {
  const schema = toJsonSchema(ModManifest, { typeMode: "input", errorMode: "ignore" })
  assertEquals(
    await readFile("cli/mod_manifest.schema.json", "utf8"),
    JSON.stringify(schema, null, 2) + "\n",
  )
})

test(
  "Rust generate writes valibot-parsed JSON for exactly the valid manifests",
  { skip: !bin },
  async () => {
    const expected = new Map<string, ModManifest>()
    for (const name of await manifestNames()) {
      const raw = YAML.parse(await readFile(join(manifestDir, name), "utf8"))
      const result = v.safeParse(ModManifest, raw)
      if (result.success) expected.set(result.output.id, result.output)
    }
    const out = await mkdtemp(join(tmpdir(), "registry_parity_"))
    try {
      const { success, stderr } = run("generate", manifestDir, out)
      assertEquals(success, true, stderr)
      const files = await readdir(join(out, "mods"))
      assertEquals(files.sort(), [...expected.keys()].map((id) => `${id}.json`).sort())
      for (const [id, manifest] of expected) {
        const actual = await readFile(join(out, "mods", `${id}.json`), "utf8")
        // Manifests without last_updated get the Git commit time, which valibot does not know.
        const withTime = manifest.last_updated
          ? manifest
          : { ...manifest, last_updated: JSON.parse(actual).last_updated }
        assertEquals(actual, JSON.stringify(withTime, null, 2) + "\n", id)
      }
    } finally {
      await rm(out, { recursive: true })
    }
  },
)

test(
  "Rust validate --write formats manifests like @std/yaml stringify",
  { skip: !bin },
  async () => {
    const out = await mkdtemp(join(tmpdir(), "registry_parity_"))
    try {
      const names = await manifestNames()
      for (const name of names) await copyFile(join(manifestDir, name), join(out, name))
      const { success, stderr } = run("validate", "--write", out)
      const valid = []
      for (const name of names) {
        const original = await readFile(join(manifestDir, name), "utf8")
        const raw = YAML.parse(original)
        const isValid = v.safeParse(ModManifest, raw).success
        if (isValid) valid.push(name)
        const expected = isValid ? stringifyManifest(raw) : original
        assertEquals(await readFile(join(out, name), "utf8"), expected, name)
      }
      assertEquals(success, valid.length === names.length, stderr)
    } finally {
      await rm(out, { recursive: true })
    }
  },
)
