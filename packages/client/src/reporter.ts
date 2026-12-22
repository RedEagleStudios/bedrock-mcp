import type { Reporter, TestCase, TestResult } from "@playwright/test/reporter";
import { appendFileSync } from "node:fs";
export default class Ledger implements Reporter {
  onTestEnd(t: TestCase, r: TestResult) {
    const note = (name: string) =>
      r.annotations.filter((a) => a.type === name).map((a) => a.description);
    for (
      let attempt = 0;
      attempt < Math.max(1, note("gpu").length);
      attempt++
    ) {
      const failedSetup = note("setup failure")[attempt];
      const cause = failedSetup ?? r.error?.message;
      const result = note("setup failure")[attempt]
        ? "setup failure"
        : note("changed").length
          ? "regression"
          : r.status === "passed" && note("flaky").length
            ? "flaky"
            : r.status;
      appendFileSync(
        process.env.BEDROCK_LEDGER ?? "bedrock-runs.jsonl",
        JSON.stringify({
          time: r.startTime,
          repo: process.cwd(),
          refs: JSON.parse(note("packs")[attempt] ?? "[[],[]]"),
          test: t.title,
          attempt,
          gpu: note("gpu")[attempt],
          seconds: Number(note("elapsed")[attempt] ?? r.duration / 1000),
          result,
          changed: failedSetup ? [] : note("changed"),
          flaky: failedSetup ? [] : note("flaky"),
          cause,
          cost: Number(note("cost")[attempt] ?? 0),
        }) + "\n",
      );
    }
  }
}
