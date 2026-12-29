import {
  readFileSync as read,
  readdirSync,
  mkdirSync,
  copyFileSync,
  writeFileSync,
} from "node:fs";
import { basename, join } from "node:path";
import assert from "node:assert/strict";

const json = (file) => JSON.parse(read(file, "utf8"));
const { version } = json("package.json");
const tag = "v" + version;
assert.match(version, /^\d+\.\d+\.\d+$/);
assert.equal(
  process.env.GITHUB_REF_NAME,
  tag,
  "Tag does not match package.json",
);
assert.equal(json("package-lock.json").version, version);
assert.equal(json("src-tauri/tauri.conf.json").version, version);
assert.equal(
  read("src-tauri/Cargo.toml", "utf8").match(/^version\s*=\s*"(.+)"/m)?.[1],
  version,
);
const notes = read("releases/" + tag + ".md", "utf8").trim();
assert(notes);
if (process.argv[2] === "check") process.exit(0);
assert.equal(process.argv[2], "manifest");
const files = readdirSync("artifacts", { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => join(entry.parentPath, entry.name));
mkdirSync("publish");
function asset(suffix) {
  const matches = files.filter((file) => file.endsWith(suffix));
  assert.equal(matches.length, 1, "Expected exactly one " + suffix);
  const file = matches[0];
  assert.match(basename(file), /^[a-zA-Z0-9_.-]+$/);
  copyFileSync(file, join("publish", basename(file)));
  return file;
}
function platform(suffix) {
  const file = asset(suffix);
  const sig = asset(suffix + ".sig");
  assert.equal(sig, file + ".sig");
  const signature = read(sig, "utf8").trim();
  assert(signature);
  return {
    signature,
    url:
      "https://github.com/" +
      process.env.GITHUB_REPOSITORY +
      "/releases/download/" +
      tag +
      "/" +
      basename(file),
  };
}
asset("_aarch64.dmg");
const platforms = {
  "darwin-aarch64": platform(".app.tar.gz"),
  "windows-x86_64": platform("_x64-setup.exe"),
};
writeFileSync(
  "publish/latest.json",
  JSON.stringify(
    { version, notes, pub_date: new Date().toISOString(), platforms },
    null,
    2,
  ),
);
