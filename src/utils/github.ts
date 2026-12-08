/**
 * Shared GitHub utilities for both CLI and web.
 * Contains common logic for parsing GitHub URLs, fetching content,
 * and converting modinfo to manifest format.
 */

/**
 * Parsed GitHub repository info
 */
export interface GitHubRepoInfo {
  owner: string
  repo: string
}

/**
 * Parse a GitHub URL to extract owner and repository name.
 * Supports various GitHub URL formats:
 * - https://github.com/owner/repo
 * - https://github.com/owner/repo.git
 * - https://github.com/owner/repo/tree/branch/path
 * - owner/repo (shorthand)
 *
 * @param url - GitHub URL or owner/repo shorthand
 * @returns Parsed repo info or null if invalid
 */
export const parseGitHubUrl = (url: string): GitHubRepoInfo | null => {
  const patterns = [
    /^https?:\/\/github\.com\/([^\/]+)\/([^\/]+?)(?:\.git)?(?:\/|$)/i,
    /^([^\/]+)\/([^\/]+)$/,
  ]

  for (const pattern of patterns) {
    const match = url.match(pattern)
    if (match) {
      return {
        owner: match[1],
        repo: match[2].replace(/\.git$/, ""),
      }
    }
  }
  return null
}

/**
 * Decode base64 string to UTF-8 text.
 * Properly handles multi-byte characters.
 *
 * @param base64 - Base64 encoded string (may contain newlines)
 * @returns Decoded UTF-8 string
 */
export const decodeBase64Utf8 = (base64: string): string => {
  // Remove newlines from base64 string
  const cleaned = base64.replace(/\n/g, "")
  // Decode base64 to binary string
  const binaryString = atob(cleaned)
  // Convert binary string to Uint8Array
  const bytes = Uint8Array.from(binaryString, (c) => c.charCodeAt(0))
  // Decode as UTF-8
  return new TextDecoder("utf-8").decode(bytes)
}

// Re-export color utilities for backwards compatibility
export { colorCodesToHtml, stripColorCodes } from "./color.ts"

// Re-export DiscoveredMod from github_fetch for backwards compatibility
export type { DiscoveredMod } from "./github_fetch.ts"

/**
 * Get the directory containing the modinfo.json file.
 * Used to determine the extract path for archives.
 *
 * @param modinfoPath - Path to modinfo.json
 * @returns Directory path (empty string if root)
 */
export const getModDirectory = (modinfoPath: string): string => {
  const lastSlash = modinfoPath.lastIndexOf("/")
  if (lastSlash === -1) return ""
  return modinfoPath.substring(0, lastSlash)
}

/**
 * Build a GitHub archive URL for a repository.
 *
 * @param owner - Repository owner
 * @param repo - Repository name
 * @param branch - Branch name
 * @returns Archive download URL
 */
export const buildArchiveUrl = (owner: string, repo: string, branch: string): string =>
  `https://github.com/${owner}/${repo}/archive/refs/heads/${branch}.zip`
