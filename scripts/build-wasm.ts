/**
 * Builds crates/passcloud-wasm into src/wasm. The wasm-bindgen CLI has to be exactly the version of the
 * library in Cargo.lock, so it is installed into target/tools, never globally.
 */
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

process.chdir(fileURLToPath(new URL("..", import.meta.url)));

const run = (command: string, args: string[]) => execFileSync(command, args, { stdio: "inherit" });

const version = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(readFileSync("Cargo.lock", "utf8"))?.[1];
if (!version) throw new Error("wasm-bindgen is not in Cargo.lock");

const cli = "target/tools/bin/wasm-bindgen";
let installed = "";
try {
	installed = execFileSync(cli, ["--version"], { encoding: "utf8" }).trim();
} catch {
	// Not installed yet.
}
if (installed !== `wasm-bindgen ${version}`) {
	run("cargo", ["install", "wasm-bindgen-cli", "--version", version, "--root", "target/tools", "--locked", "--force"]);
}

// For this build only: smaller to download, and Argon2id is no slower for it.
const profile = ['opt-level="s"', "lto=true", "codegen-units=1", 'strip="debuginfo"'];
run("cargo", [
	"build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "-p", "passcloud-wasm",
	...profile.flatMap((setting) => ["--config", `profile.release.${setting}`]),
]);
run(cli, [
	"--target", "web", "--remove-name-section", "--remove-producers-section", "--out-dir", "src/wasm",
	"target/wasm32-unknown-unknown/release/passcloud_wasm.wasm",
]);
