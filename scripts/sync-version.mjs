// Copies the version from package.json into src-tauri/Cargo.toml and Cargo.lock.
// The release workflow runs this after stamping the release version into package.json.
// tauri.conf.json reads its version straight from package.json.
import { readFileSync, writeFileSync } from "node:fs";

const { version } = JSON.parse(readFileSync("package.json", "utf8"));

const replaceOnce = (file, pattern, replacement) => {
  const text = readFileSync(file, "utf8");
  if (!pattern.test(text)) throw new Error(`version not found in ${file}`);
  writeFileSync(file, text.replace(pattern, replacement));
};

replaceOnce(
  "src-tauri/Cargo.toml",
  /(\[package\]\s*\nname = "crosszones"\s*\nversion = )"[^"]*"/,
  `$1"${version}"`,
);
replaceOnce(
  "src-tauri/Cargo.lock",
  /(name = "crosszones"\s*\nversion = )"[^"]*"/,
  `$1"${version}"`,
);

console.log(`Synced version ${version}`);
