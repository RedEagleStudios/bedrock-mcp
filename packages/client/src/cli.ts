#!/usr/bin/env node
import { createRequire } from "node:module";
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { existsSync, writeFileSync, unlinkSync } from "node:fs";
import { randomUUID } from "node:crypto";
const args = process.argv.slice(2);
if (args.shift() !== "run")
  throw Error("Use bedrock-mcp-test run [files] [--base DIR --head DIR]");
for (const name of ["base", "head"]) {
  const values = [];
  while (args.includes("--" + name)) {
    const value = args.splice(args.indexOf("--" + name), 2)[1];
    if (!value || value.startsWith("-"))
      throw Error("Missing " + name + " directory");
    values.push(resolve(value));
  }
  if (values.length)
    process.env["BEDROCK_TEST_" + name.toUpperCase()] = JSON.stringify(values);
}
const files = args.filter((arg) => /\.[cm]?[jt]s$/.test(arg));
if (files.length) {
  process.env.BEDROCK_TEST_FILES = JSON.stringify(
    files.map((file) => resolve(file)),
  );
  for (const file of files) args.splice(args.indexOf(file), 1);
}
const custom = ["ts", "mts", "js", "mjs"]
  .map((s) => "bedrock.config." + s)
  .find((f) => existsSync(f));
const file = custom ?? ".bedrock-" + randomUUID() + ".mjs";
if (!custom)
  writeFileSync(
    file,
    "import { defineConfig } from " +
      JSON.stringify(new URL("./index.js", import.meta.url).href) +
      ";export default defineConfig();",
    { flag: "wx" },
  );
try {
  const result = spawnSync(
    process.execPath,
    [
      createRequire(import.meta.url).resolve("@playwright/test/cli"),
      "test",
      ...args,
      "--config",
      file,
      "--workers=1",
    ],
    { stdio: "inherit" },
  );
  process.exitCode = result.status ?? 1;
} finally {
  if (!custom) unlinkSync(file);
}
