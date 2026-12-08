---
layout: base.tsx
title: Submit a Mod
id: docs-submit
lang: en
url: /docs/submit/
---

# Submit Your Mod to the Registry

Adding your mod to the registry is easy! Follow these steps:

## Prerequisites

- Your mod must be hosted on GitHub (or another git host)
- You need a GitHub account

## Quick Submission

No fork or pull request of your own is needed.

1. Fill in the [Manifest Generator](/docs/generator/).
2. Click **Submit**, next to **Copy**. A new tab opens the `registry-index` issue form on GitHub with your manifest already filled in. Sign in if asked.
3. Click **Create**. The issue is public. A bot validates the manifest and its URLs, then opens a pull request that closes the issue.
4. Maintainers review and merge the pull request. The mod appears on the site after the next site build.

If validation fails, the bot comments on the issue with the errors. Edit the issue's manifest to fix them; the bot retries on every edit.

If the manifest is too long for the link, the issue form opens empty. Click **Copy** and paste the manifest into the **Manifest** field.

The steps below are for opening the pull request yourself.

## Step 1: Fork registry-index

1. Go to
   [github.com/cataclysmbn/registry-index](https://github.com/cataclysmbn/registry-index)
2. Click "Fork" to create your own copy

## Step 2: Create a Manifest File

You can create a manifest file in one of three ways:

### Option A: Web Generator (Recommended)

Use the [Manifest Generator](/docs/generator/) to create your manifest file interactively.
It can automatically fetch mod information from your GitHub repository.

### Option B: CLI Fetch Command

If you prefer working from the command line, clone the tooling repo and write output to your `registry-index` fork:

```bash
git clone https://github.com/cataclysmbn/registry.git
git clone https://github.com/YOUR_USERNAME/registry-index.git
cd registry

# Requires Rust: https://rustup.rs
cargo run --release -- fetch https://github.com/yourname/your-mod -o ../registry-index/manifests

# Or use the shorthand format
cargo run --release -- fetch yourname/your-mod -o ../registry-index/manifests
```

The CLI will:

1. Scan the repository for `modinfo.json` files
2. Let you select which mods to generate registry-index/manifests for
3. Create/update YAML manifest files in the `registry-index/manifests/` folder
4. Automatically detect parent mods for patchmods

**Fetch Options:**

| Option                | Description                                            |
| --------------------- | ------------------------------------------------------ |
| `-o, --output <dir>`  | Output directory (default: `registry-index/manifests`) |
| `-a, --all`           | Generate all mods without prompting                    |
| `--filter <pattern>`  | Filter mods by path (regex)                            |
| `--exclude <pattern>` | Exclude mods by path (regex)                           |
| `--dry-run`           | Preview without writing files                          |

**Example: Fetch all mods from a repository:**

```bash
cargo run --release -- fetch --all https://github.com/Chaosvolt/Cataclysm-BN-Modular-Mods
```

**Example: Filter for a specific mod:**

```bash
cargo run --release -- fetch --filter "arcana" https://github.com/Chaosvolt/Cataclysm-BN-Modular-Mods
```

### Option C: Manual Creation

Create a new YAML file in your `registry-index/manifests/` folder named after your mod ID:

```yaml
# registry-index/manifests/your_mod_id.yaml
schema_version: "1.0"

id: your_mod_id
display_name: "Your Mod Name"
short_description: "A brief description of your mod (max 200 chars)"

author: "Your Name"
license: "MIT" # Use SPDX identifier
homepage: "https://github.com/yourname/your-mod"

version: "1.0.0"

dependencies:
  - bn: ">=0.9.1"

categories:
  - content

source:
  type: github_archive
  url: "https://github.com/yourname/your-mod/archive/refs/tags/v1.0.0.zip"
```

## Step 3: Validate Your Manifest

Run the validation tool to check your manifest:

```bash
cargo run --release -- validate registry-index/manifests/your_mod_id.yaml
cargo run --release -- check-urls registry-index/manifests/your_mod_id.yaml
```

## Step 4: Submit a Pull Request

1. Commit your manifest file in your `registry-index` fork
2. Push to your fork
3. Open a pull request to `cataclysmbn/registry-index`

## Manifest Fields Reference

### Required Fields

| Field               | Description                                               |
| ------------------- | --------------------------------------------------------- |
| `schema_version`    | Always `"1.0"`                                            |
| `id`                | Unique identifier (lowercase, underscores)                |
| `display_name`      | Human-readable name                                       |
| `short_description` | Brief description (max 200 chars)                         |
| `author`            | Mod author(s)                                             |
| `license`           | SPDX license ID or `"ALL-RIGHTS-RESERVED"`                |
| `version`           | Current version                                           |
| `source.type`       | `"github_archive"`, `"gitlab_archive"`, or `"direct_url"` |
| `source.url`        | Direct download URL for the mod archive                   |

### Optional Fields

| Field                 | Description                                                       |
| --------------------- | ----------------------------------------------------------------- |
| `description`         | Full mod description                                              |
| `homepage`            | Link to repo or documentation                                     |
| `dependencies`        | List of required mod IDs                                          |
| `conflicts`           | List of incompatible mod IDs                                      |
| `categories`          | Organization categories                                           |
| `tags`                | Search tags                                                       |
| `icon_url`            | Icon URL (`.png`, `.svg`, `.webp`, `.avif`, `.jpg/.jpeg`, `.gif`) |
| `source.extract_path` | Path inside archive for modpacks                                  |
| `source.commit_sha`   | Git commit SHA for verification                                   |

## Modpack Extraction

If your mod is part of a larger modpack, use `extract_path`:

```yaml
source:
  type: github_archive
  url: "https://github.com/user/modpack/archive/abc123.zip"
  extract_path: "modpack-abc123/Mods/YourMod"
```

## Auto-Updates

To enable automatic version updates:

```yaml
autoupdate:
  type: tag # or "commit"
  url: "https://github.com/user/repo/archive/$version.zip"
```
