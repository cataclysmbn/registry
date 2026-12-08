/**
 * Tests for shared GitHub utilities.
 */

import { assertEquals } from "@std/assert"
import { buildArchiveUrl, decodeBase64Utf8, getModDirectory, parseGitHubUrl } from "./github.ts"

// parseGitHubUrl tests

Deno.test("parseGitHubUrl - full HTTPS URL", () => {
  const result = parseGitHubUrl("https://github.com/owner/repo")
  assertEquals(result, { owner: "owner", repo: "repo" })
})

Deno.test("parseGitHubUrl - HTTPS URL with trailing slash", () => {
  const result = parseGitHubUrl("https://github.com/owner/repo/")
  assertEquals(result, { owner: "owner", repo: "repo" })
})

Deno.test("parseGitHubUrl - HTTPS URL with .git", () => {
  const result = parseGitHubUrl("https://github.com/owner/repo.git")
  assertEquals(result, { owner: "owner", repo: "repo" })
})

Deno.test("parseGitHubUrl - URL with branch path", () => {
  const result = parseGitHubUrl("https://github.com/owner/repo/tree/main/path")
  assertEquals(result, { owner: "owner", repo: "repo" })
})

Deno.test("parseGitHubUrl - shorthand format", () => {
  const result = parseGitHubUrl("owner/repo")
  assertEquals(result, { owner: "owner", repo: "repo" })
})

Deno.test("parseGitHubUrl - invalid URL returns null", () => {
  const result = parseGitHubUrl("not-a-url")
  assertEquals(result, null)
})

Deno.test("parseGitHubUrl - GitLab URL returns null", () => {
  const result = parseGitHubUrl("https://gitlab.com/owner/repo")
  assertEquals(result, null)
})

// decodeBase64Utf8 tests

Deno.test("decodeBase64Utf8 - simple ASCII", () => {
  const base64 = btoa("Hello, World!")
  const result = decodeBase64Utf8(base64)
  assertEquals(result, "Hello, World!")
})

Deno.test("decodeBase64Utf8 - handles newlines in base64", () => {
  // Base64 content with newlines (as GitHub API returns)
  const properBase64 = "SGVs\nbG8s\nIFdv\ncmxk\nIQ=="
  const result = decodeBase64Utf8(properBase64)
  assertEquals(result, "Hello, World!")
})

Deno.test("decodeBase64Utf8 - UTF-8 characters", () => {
  // "日本語" in UTF-8 base64
  const base64 = "5pel5pys6Kqe"
  const result = decodeBase64Utf8(base64)
  assertEquals(result, "日本語")
})

// getModDirectory tests

Deno.test("getModDirectory - extracts directory from path", () => {
  const result = getModDirectory("mods/test_mod/modinfo.json")
  assertEquals(result, "mods/test_mod")
})

Deno.test("getModDirectory - handles root level file", () => {
  const result = getModDirectory("modinfo.json")
  assertEquals(result, "")
})

Deno.test("getModDirectory - handles nested path", () => {
  const result = getModDirectory("data/mods/deep/path/modinfo.json")
  assertEquals(result, "data/mods/deep/path")
})

// buildArchiveUrl tests

Deno.test("buildArchiveUrl - builds correct URL", () => {
  const result = buildArchiveUrl("owner", "repo", "main")
  assertEquals(result, "https://github.com/owner/repo/archive/refs/heads/main.zip")
})

Deno.test("buildArchiveUrl - handles different branch", () => {
  const result = buildArchiveUrl("user", "project", "develop")
  assertEquals(result, "https://github.com/user/project/archive/refs/heads/develop.zip")
})
