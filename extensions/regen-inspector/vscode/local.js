// SPDX-License-Identifier: MIT
"use strict";
const fs = require("node:fs/promises");
const path = require("node:path");
const { createHash } = require("node:crypto");

// Only these fixed, actionable messages may cross the editor/browser boundary.
class Refusal extends Error {
  constructor(message, status = 409) {
    super(message);
    this.status = status;
  }
}

function requireThat(condition, message, status) {
  if (!condition) throw new Refusal(message, status);
}

function digest(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

const badPath = "Choose an absolute local path without links, parent steps or network shares.";
function localPath(value, platform = path) {
  requireThat(typeof value === "string" && value.length <= 32768 && platform.isAbsolute(value) &&
    !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(value) && !value.startsWith("//"), badPath);
  if (platform === path.win32) {
    // fsPath lowercases the drive; realpath and the Rust catalog need not.
    requireThat(/^[a-zA-Z]:[\\/]/.test(value) && !value.slice(2).includes(":"), badPath);
    value = value[0].toUpperCase() + value.slice(1).replaceAll("/", "\\");
    requireThat(!value.slice(3).split("\\").some(part =>
      /[<>:"|?*]|[. ]$/.test(part) || /^(?:con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])(?:\.|$)/i.test(part)), badPath);
  }
  requireThat(!value.split(platform.sep).some(part => part === ".." || part === "."), badPath);
  const normalized = platform.normalize(value);
  return normalized.length > platform.parse(normalized).root.length && normalized.endsWith(platform.sep)
    ? normalized.slice(0, -1) : normalized;
}

function inside(root, file, platform = path) {
  return file === root || file.startsWith(root.endsWith(platform.sep) ? root : root + platform.sep);
}

// Logical paths have already passed the Rust reader. Check their native resolution too.
function below(root, key) {
  const file = localPath(path.resolve(root, key));
  requireThat(file !== root && inside(root, file), badPath);
  return file;
}

async function directory(folder) {
  try {
    requireThat(localPath(await fs.realpath(folder)) === folder && (await fs.stat(folder)).isDirectory(), badPath);
    return folder;
  } catch {
    throw new Refusal("Open the real local folders, check their permissions and attach again.");
  }
}

async function capture(file, limit, message, expected) {
  try {
    const stat = await fs.lstat(file);
    requireThat(stat.isFile() && localPath(await fs.realpath(file)) === file, message);
    requireThat(stat.size <= limit,
      `The file is ${stat.size} bytes; the inspector limit is ${limit} bytes. Split the input and rebuild the preview.`);
    requireThat(expected === undefined || stat.size === expected, message);
    const handle = await fs.open(file, "r");
    try {
      // A file can grow during a rebuild. Bound the actual read, not only the initial stat.
      const bytes = Buffer.allocUnsafe(stat.size + 1);
      let used = 0;
      while (used < bytes.length) {
        const { bytesRead } = await handle.read(bytes, used, bytes.length - used);
        if (bytesRead === 0) break;
        used += bytesRead;
      }
      requireThat(used === stat.size, message);
      return bytes.subarray(0, used);
    } finally {
      await handle.close();
    }
  } catch (error) {
    if (error instanceof Refusal) throw error;
    throw new Refusal(message);
  }
}

module.exports = { Refusal, requireThat, digest, localPath, inside, below, directory, capture };
