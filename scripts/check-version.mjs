// Fails the build when the app version differs between package.json, Cargo.toml and
// tauri.conf.json, or when a v* tag does not match them.
import { readFileSync } from "node:fs";

const pkg = JSON.parse(readFileSync("package.json", "utf8")).version;
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version;
const cargo = readFileSync("src-tauri/Cargo.toml", "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1];

const versions = { "package.json": pkg, "src-tauri/tauri.conf.json": conf, "src-tauri/Cargo.toml": cargo };
const unique = new Set(Object.values(versions));
if (unique.size !== 1) {
  console.error("Version mismatch:", versions);
  process.exit(1);
}
const ref = process.env.GITHUB_REF ?? "";
if (ref.startsWith("refs/tags/v")) {
  const tag = ref.slice("refs/tags/v".length);
  if (tag !== pkg) {
    console.error(`Tag v${tag} does not match app version ${pkg}`);
    process.exit(1);
  }
}
console.log(`Version ${pkg} is consistent`);
