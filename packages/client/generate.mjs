import { readFile, writeFile } from "node:fs/promises";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { compile } from "json-schema-to-typescript";

const client = new Client({ name: "generate-bedrock-tools", version: "1" });
try {
  await client.connect(
    new StdioClientTransport({
      command: process.env.BEDROCK_MCP_BIN || "bedrock-mcp",
    }),
  );
  const info = client.getServerVersion();
  if (info?.name !== "bedrock-mcp") throw Error("Expected bedrock-mcp");
  const { version } = JSON.parse(
    await readFile(new URL("package.json", import.meta.url), "utf8"),
  );
  if (info.version !== version)
    throw Error(`Package version ${version} must match server ${info.version}`);
  const tools = [];
  let cursor;
  do {
    const page = await client.listTools({ cursor });
    tools.push(...page.tools);
    cursor = page.nextCursor;
  } while (cursor);
  const source = [
    `export const serverVersion = ${JSON.stringify(info.version)}`,
  ];
  const fields = [];
  for (const { name, inputSchema } of tools) {
    if (!/^[a-z][a-z_0-9]*$/.test(name)) throw Error("Invalid tool name");
    const type = await compile(inputSchema, "Args", {
      bannerComment: "",
      format: false,
      unknownAny: true,
    });
    source.push(`declare namespace T_${name} {\n${type}\n}`);
    fields.push(`${name}: T_${name}.Args`);
  }
  source.push("export interface Arguments {\n" + fields.join("\n") + "\n}");
  await writeFile(
    new URL("src/generated.ts", import.meta.url),
    source.join("\n"),
  );
  console.log(`Generated ${tools.length} tools for ${info.version}`);
} finally {
  await client.close();
}
