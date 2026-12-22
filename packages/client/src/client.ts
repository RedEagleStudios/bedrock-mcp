import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import {
  StdioClientTransport,
  type StdioServerParameters,
} from "@modelcontextprotocol/sdk/client/stdio.js";
import type { Transport } from "@modelcontextprotocol/sdk/shared/transport.js";
import { serverVersion, type Arguments } from "./generated.js";

export type { Arguments };
export { serverVersion };
import { schemas } from "./schema.js";
import { z } from "zod";
type Output<K> = K extends keyof typeof schemas
  ? z.output<(typeof schemas)[K]>
  : { [key: string]: z.infer<ReturnType<typeof z.json>> };
export type Reply<K extends keyof Arguments> = {
  data: Output<K>;
  images: Buffer[];
};
export type Tools = {
  [K in keyof Arguments]: (
    ...args: {} extends Arguments[K]
      ? [args?: Arguments[K]]
      : [args: Arguments[K]]
  ) => Promise<Reply<K>>;
};

export async function connect(
  server: StdioServerParameters | Transport = { command: "bedrock-mcp" },
) {
  const client = new Client({
    name: "bedrock-scenarios",
    version: serverVersion,
  });
  try {
    await client.connect(
      "command" in server ? new StdioClientTransport(server) : server,
    );
    const info = client.getServerVersion();
    if (info?.name !== "bedrock-mcp" || info.version !== serverVersion)
      throw Error(
        `Expected bedrock-mcp ${serverVersion}, got ${info?.name} ${info?.version}`,
      );
    const tools = {} as Tools;
    let cursor: string | undefined;
    do {
      const page = await client.listTools({ cursor });
      for (const { name } of page.tools) {
        Object.defineProperty(tools, name, {
          enumerable: true,
          value: async (args = {}) => {
            const reply = await client.callTool(
              { name, arguments: args },
              undefined,
              { timeout: 360_000 },
            );
            if (!Array.isArray(reply.content))
              throw Error(`Invalid reply from ${name}`);
            const message = reply.content.find(
              (part) => part.type === "text",
            )?.text;
            if (reply.isError) throw Error(`${name} failed. ${message}`);
            return {
              data: (Object.hasOwn(schemas, name)
                ? schemas[name as keyof typeof schemas]
                : z.record(z.string(), z.json())
              ).parse(message ? JSON.parse(message) : {}),
              images: reply.content
                .filter((part) => part.type === "image")
                .map((part) => Buffer.from(part.data, "base64")),
            };
          },
        });
      }
      cursor = page.nextCursor;
    } while (cursor);
    return { tools, close: () => client.close() };
  } catch (error) {
    await client.close();
    throw error;
  }
}
