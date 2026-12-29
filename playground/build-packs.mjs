// Generate playground/packs.json from the repository's language packs and
// hello-world examples. Run: node playground/build-packs.mjs
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const packs = {};

for (const code of readdirSync(join(root, "langpacks")).sort()) {
  const dir = join(root, "langpacks", code);
  if (!statSync(dir).isDirectory()) continue;
  const keywords = readFileSync(join(dir, "keywords.json"), "utf8");
  const grammarPath = join(dir, "grammar.json");
  const errorsPath = join(dir, "errors.json");
  packs[code] = {
    keywords,
    grammar: existsSync(grammarPath) ? readFileSync(grammarPath, "utf8") : null,
    errors: existsSync(errorsPath) ? readFileSync(errorsPath, "utf8") : null,
  };
}

const examples = {};
for (const code of Object.keys(packs)) {
  const path = join(root, "examples", "hello-world", `hello-${code}.lo`);
  if (existsSync(path)) examples[code] = readFileSync(path, "utf8");
}

writeFileSync(join(here, "packs.json"), JSON.stringify({ packs, examples }));
console.log(
  `wrote packs.json (${Object.keys(packs).length} packs, ${Object.keys(examples).length} hello-world examples)`,
);
