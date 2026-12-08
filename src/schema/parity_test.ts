/**
 * Checks that the Rust registry CLI agrees with the valibot schema and `@std/yaml` formatting the
 * site uses. Tests that run the CLI need `REGISTRY_BIN`; run them with `deno task test:parity`.
 */

import { assertEquals } from "@std/assert"
import { join } from "@std/path"
import * as YAML from "@std/yaml"
import { toJsonSchema } from "@valibot/to-json-schema"
import * as v from "valibot"
import { stringifyManifest } from "../utils/stringify.ts"
import { ModManifest } from "./manifest.ts"

const manifestDir = "registry-index/manifests"
const bin = Deno.env.get("REGISTRY_BIN")

const manifestNames = async () =>
  (await Array.fromAsync(Deno.readDir(manifestDir)))
    .filter((e) => e.isFile && /\.(ya?ml|json)$/.test(e.name) && !/^[_.]/.test(e.name))
    .map((e) => e.name)
    .sort()

const run = async (...args: string[]) => {
  const output = await new Deno.Command(bin!, { args, stdout: "null", stderr: "piped" }).output()
  return { success: output.success, stderr: new TextDecoder().decode(output.stderr) }
}

Deno.test("Rust CLI embeds the valibot JSON Schema", async () => {
  const schema = toJsonSchema(ModManifest, { typeMode: "input", errorMode: "ignore" })
  assertEquals(
    await Deno.readTextFile("cli/mod_manifest.schema.json"),
    JSON.stringify(schema, null, 2) + "\n",
  )
})

Deno.test({
  name: "Rust generate writes valibot-parsed JSON for exactly the valid manifests",
  ignore: !bin,
  async fn() {
    const expected = new Map<string, ModManifest>()
    for (const name of await manifestNames()) {
      const raw = YAML.parse(await Deno.readTextFile(join(manifestDir, name)))
      const result = v.safeParse(ModManifest, raw)
      if (result.success) expected.set(result.output.id, result.output)
    }
    const out = await Deno.makeTempDir({ prefix: "registry_parity_" })
    try {
      const { success, stderr } = await run("generate", manifestDir, out)
      assertEquals(success, true, stderr)
      const files = (await Array.fromAsync(Deno.readDir(join(out, "mods")))).map((e) => e.name)
      assertEquals(files.sort(), [...expected.keys()].map((id) => `${id}.json`).sort())
      for (const [id, manifest] of expected) {
        const actual = await Deno.readTextFile(join(out, "mods", `${id}.json`))
        // Manifests without last_updated get the Git commit time, which valibot does not know.
        const withTime = manifest.last_updated
          ? manifest
          : { ...manifest, last_updated: JSON.parse(actual).last_updated }
        assertEquals(actual, JSON.stringify(withTime, null, 2) + "\n", id)
      }
    } finally {
      await Deno.remove(out, { recursive: true })
    }
  },
})

Deno.test({
  name: "Rust validate --write formats manifests like @std/yaml stringify",
  ignore: !bin,
  async fn() {
    const out = await Deno.makeTempDir({ prefix: "registry_parity_" })
    try {
      const names = await manifestNames()
      for (const name of names) await Deno.copyFile(join(manifestDir, name), join(out, name))
      const { success, stderr } = await run("validate", "--write", out)
      const valid = []
      for (const name of names) {
        const original = await Deno.readTextFile(join(manifestDir, name))
        const raw = YAML.parse(original)
        const isValid = v.safeParse(ModManifest, raw).success
        if (isValid) valid.push(name)
        const expected = isValid ? stringifyManifest(raw) : original
        assertEquals(await Deno.readTextFile(join(out, name)), expected, name)
      }
      assertEquals(success, valid.length === names.length, stderr)
    } finally {
      await Deno.remove(out, { recursive: true })
    }
  },
})
