import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

function packageVersion(lockfile, name) {
  const escapedName = name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const match = lockfile.match(
    new RegExp(`\\[\\[package\\]\\]\\r?\\nname = "${escapedName}"\\r?\\nversion = "([^"]+)"`),
  );
  assert.ok(match, `Cargo.lock must contain ${name}`);
  return match[1];
}

function compareVersions(left, right) {
  const a = left.split(".").map(Number);
  const b = right.split(".").map(Number);
  for (let index = 0; index < Math.max(a.length, b.length); index += 1) {
    const difference = (a[index] ?? 0) - (b[index] ?? 0);
    if (difference !== 0) return difference;
  }
  return 0;
}

async function main() {
  const lockfile = await readFile(
    resolve(repositoryRoot, "apps/desktop/src-tauri/Cargo.lock"),
    "utf8",
  );
  const tao = packageVersion(lockfile, "tao");
  const runtimeWry = packageVersion(lockfile, "tauri-runtime-wry");
  const wry = packageVersion(lockfile, "wry");

  assert.ok(
    compareVersions(tao, "0.37.0") >= 0,
    `Tao ${tao} can deadlock the UI thread when PeekMessageW re-enters keyboard handling; use Tao >= 0.37.0`,
  );
  assert.ok(
    compareVersions(runtimeWry, "2.12.0") >= 0,
    `tauri-runtime-wry ${runtimeWry} must use the Tao 0.37 dependency line`,
  );
  assert.ok(
    compareVersions(wry, "0.57.0") >= 0,
    `wry ${wry} must match the upgraded Tauri runtime`,
  );
}

main().catch((error) => {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
});