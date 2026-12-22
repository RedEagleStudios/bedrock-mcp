import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { run } from "@redeaglestudios/bedrock-mcp-test";
import marker from "./marker.test.ts";

const [out, template, bridge, ...profiles] = process.argv.slice(2);
if (profiles.length !== 2)
  throw Error(
    "Pass output directory, template, Bridge and two unused profile roots",
  );
// The SDK leaves desktop sockets out of its default child environment.
const env: Record<string, string> = {};
for (const key of [
  "XDG_RUNTIME_DIR",
  "XDG_SESSION_TYPE",
  "DBUS_SESSION_BUS_ADDRESS",
  "PULSE_SERVER",
]) {
  const value = process.env[key];
  if (value) env[key] = value;
}
const base = [resolve("examples/base")];
const head = process.env.CONTROL ? base : [resolve("examples/head")];
const entry = await run(marker, {
  out,
  repo: "example",
  refs: ["base", process.env.CONTROL ? "base" : "head"],
  noise: true,
  ledger: resolve(out, "runs.jsonl"),
  lease(attempt) {
    return {
      async start() {
        const root = resolve(profiles[attempt]);
        return {
          gpu: "local",
          base,
          head,
          profile: {
            shared: readFileSync(resolve(root, "shared-path"), "utf8").trim(),
            template,
            bridge,
          },
          server: { command: resolve(root, "start-server"), env },
        };
      },
      async stop() {
        return { cost: 0 };
      },
    };
  },
});
console.log(entry);
process.exitCode = { pass: 0, regression: 1, neutral: 2 }[entry.result];
