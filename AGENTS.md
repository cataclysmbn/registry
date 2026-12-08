# Cataclysm: Bright Nights Mod Registry Agent Instruction

## Tasks

- [x] Update workflows and docs for registry-index syncing
- [ ] TASK: improve and refactor code according to coding standards

## Skills

- Add registry manifest skill: `.agents/skills/add-registry/SKILL.md`

## Registry publishing

- For registry entries expected on `https://mods.cataclysmbn.org`, do not describe the mod as visible on the live site until the manifest commit is pushed to `cataclysmbn/registry-index`, the registry site deploy succeeds, and the canonical live URL is checked.
- If work stops at a local manifest/submodule commit, say exactly that it is local-only and not live.
- When changing `registry-index`, keep generated file noise separate; commit only the intended manifest/source files unless the task explicitly requires generated outputs.

- **Tick the checkbox** in AGENTS.md when you finish a task, and commit (follow conventional commit).
  - **if all subtasks are ticked, erase task checkbox section and update this file accordingly from knowledge gained from session, then amend it**
- Don't `sed`, just edit the file normally.
- Do not commit `registry-index` submodule pointer changes from local testing. CI syncs generated registry data separately.

if you're github copilot AND NOT claude code:

- **Always re-read AGENTS.md after completing each step** as this is the only way user can asynchronously communicate with ongoing agent session.
- **Even when task is done, forever add TASK to improve and refactor code according to coding standards until user ends session.**
  - User will manually kill session when no longer needed.
- If stuck on issue, first check AGENTS.md for updates from user.

## Coding Standards

- **PARSE, DON'T VALIDATE.** DO NOT EVER CREATE `validate*` FUNCTIONS. Parse unknown data into types: serde types in Rust, valibot schemas in TypeScript.
- **NEVER, EVER CREATE POINTLESS WRAPPER FUNCTIONS**
- keep the LOC low, do not let duplicate code creep in

### Registry CLI (Rust, `cli/`)

- Run `validate`, `generate`, `check-urls`, `autoupdate` and `fetch` with the `registry` binary: `cargo run --release -- <command>`. The `pnpm` scripts with the same names call it.
- Parse manifests with the serde types in `cli/manifest.rs`: checked newtypes (`TryFrom<String>`) for constrained strings, `#[serde(default)]` instead of duplicated fields, `TryFrom` for cross-field rules.
- Functions with 3 or more parameters take one options struct.
- Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` on Rust changes.
- The Rust manifest types mirror the valibot schema in `src/schema/manifest.ts`, which the site still uses. Change both together and run `pnpm test:parity`: it checks the embedded `cli/mod_manifest.schema.json`, byte-identical `generate` output for every manifest, and `validate --write` YAML formatting against `@std/yaml`.
- Mock GitHub and HTTP in tests with `mockito`, using response shapes from real responses.

### Site (Node + TypeScript)

- use TypeScript on Node.js 24 or later with pnpm. Lume 4 and `pnpm test` load `.ts` and `.tsx` files with tsx.
- for typescript, use dependencies and prefer `@std/{name}` modules (`pnpm add jsr:@std/{name}`).
- create tests with `node:test` and run `pnpm test`, `pnpm fmt` and `pnpm lint` on typescript changes.
- use https://github.com/lumeland/lume for static site generation.
- use https://valibot.dev for schema generation and validation.
- follow https://docs.deno.com/runtime/contributing/style_guide/, except use arrow functions for all functions, and prefer FP.
- **ALWAYS USE VALIBOT FOR PARSING AND VALIDATING UNKNOWN DATA** in TypeScript
- Use `@lumeland/ds` design system for styling (CSS variables: `--color-*`, `--font-*`, etc.)
- Use single shared schema definitions with `v.fallback()` for defaults - no duplicating field definitions
- Use playwright MCP for style-related tasks
- For deployed UI behavior, verify with browser automation on the canonical deployed URL, not static HTML inspection.
- Do not add animation unless absolutely necessary
- DO NOT run `pnpm serve`, wait for user to run web server on `:3000`
- only rebuild when regenerating manifests (lume has hot reload)
- do not add pointless comments like `// =================================`, banned
- Use Octicons SVG icons for UI elements (hamburger menu uses three-bars icon)
- Use build-time content fingerprints for cache-busted assets: add a `hash` attribute to the `<link>` or `<script>` and `_config.ts` renames the file to `name-<hash>.ext`. Do not bump stylesheet query strings by hand.
- Mobile nav uses reduced gap (0.5rem) for compact icon spacing
- Disable sticky positioning on mobile for info/aside sections
- **Never add statistics/summary sections (total counts, category breakdowns) to homepage** - keep homepage clean and simple
- make site a11y friendly, e.g no hover menu
- For user-facing mod timestamps, show upstream mod/source update dates, not manifest file metadata.

## Tech Stack

- registry CLI: Rust (clap, serde, serde-saphyr, ureq)
- site schema generation and validation: https://valibot.dev
- docs site generation: https://github.com/lumeland/lume
  - for reference, read https://github.com/lumeland/lume.land
