#!/usr/bin/env node
// Build the Lingua Omnibus toolchain and install Studio's dependencies.
//
//   node scripts/setup.mjs            # build + install, print next steps
//   node scripts/setup.mjs --run      # then launch the Tauri desktop app
//   node scripts/setup.mjs --browser  # then launch the browser preview
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const studio = dirname(dirname(fileURLToPath(import.meta.url)));
const root = dirname(studio);

if (!existsSync(join(root, "langpacks")) || !existsSync(join(root, "spec"))) {
  console.error(`Cannot find the Lingua Omnibus repository root above ${studio}.`);
  process.exit(1);
}

function quoteForShell(value) {
  return /[\s"]/.test(value) ? `"${value.replace(/"/g, '\\"')}"` : value;
}

function run(command, args, cwd = root) {
  console.log(`\n> ${command} ${args.join(" ")}`);
  // npm is a .cmd shim on Windows, so it needs cmd.exe; cargo is an .exe.
  const result =
    process.platform === "win32" && command === "npm"
      ? spawnSync(`npm ${args.map(quoteForShell).join(" ")}`, {
          cwd,
          stdio: "inherit",
          shell: true,
        })
      : spawnSync(command, args, { cwd, stdio: "inherit" });
  if (result.error) {
    console.error(`Failed to start ${command}: ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}

run("cargo", ["build", "--release", "--manifest-path", join(root, "impl", "loc", "Cargo.toml")]);
run("cargo", ["build", "--release", "--manifest-path", join(root, "impl", "lotest", "Cargo.toml")]);
run("npm", ["install"], studio);

const mode = process.argv[2];
if (mode === "--run") {
  run("npm", ["run", "tauri", "dev"], studio);
} else if (mode === "--browser") {
  run("npm", ["run", "dev"], studio);
} else {
  console.log("\nSetup complete. Next:");
  console.log("  npm run tauri dev   # desktop app");
  console.log("  npm run dev         # browser preview");
}
