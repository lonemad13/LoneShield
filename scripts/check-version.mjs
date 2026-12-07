// Fails when a v* tag does not match the version in Cargo.toml.
import { readFileSync } from "node:fs";

const version = readFileSync("Cargo.toml", "utf8").match(/^version\s*=\s*"([^"]+)"/m)?.[1];
if (!version) {
  console.error("No version in Cargo.toml");
  process.exit(1);
}
const ref = process.env.GITHUB_REF ?? "";
if (ref.startsWith("refs/tags/v")) {
  const tag = ref.slice("refs/tags/v".length);
  if (tag !== version) {
    console.error(`Tag v${tag} does not match Cargo.toml version ${version}`);
    process.exit(1);
  }
}
console.log(`Version ${version}`);
