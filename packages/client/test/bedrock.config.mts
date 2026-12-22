import { defineConfig } from "../dist/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";
import { Server } from "@modelcontextprotocol/sdk/server/index.js";
import {
  ListToolsRequestSchema,
  CallToolRequestSchema,
} from "@modelcontextprotocol/sdk/types.js";
import { appendFileSync } from "node:fs";
import { PNG } from "pngjs";
export default defineConfig({
  testMatch: "**/virtual.mts",
  use: {
    record: false,
    host: {
      lease(attempt, budget) {
        const [client, transport] = InMemoryTransport.createLinkedPair();
        const server = new Server(
          { name: "bedrock-mcp", version: "0.5.0" },
          { capabilities: { tools: {} } },
        );
        let head = false;
        const calls: Record<string, () => unknown> = {
          game_status: () => ({ running: true, pid: 12 }),
          game_launch: () => ({ pid: 12, already_running: true }),
          world_open: () => ({}),
          automation_connect: () => ({}),
          world_leave: () => ({}),
          game_reload: () => ({ world_back: true }),
          content_log_read: () => ({ entries: [], cursor: "1" }),
          scene_reset: () => ({ ok: true, warm_up: { done: true } }),
          input_send: () => ({}),
          command_execute: () => ({
            ok: true,
            status_message: JSON.stringify({
              player: {
                dimension: "overworld",
                location: { x: 0, y: 0, z: 0 },
                yaw: 0,
                pitch: 0,
                mountId: null,
                riding: null,
              },
              entities: [],
            }),
          }),
          inventory_get: () => ({ slots: [] }),
          frame_capture: () => ({}),
          block_inspect: () => ({ id: head ? "diamond" : "gold", states: {} }),
        };
        server.setRequestHandler(ListToolsRequestSchema, async () => ({
          tools: Object.keys(calls).map((name) => ({
            name,
            inputSchema: { type: "object" as const },
          })),
        }));
        server.setRequestHandler(CallToolRequestSchema, async ({ params }) => {
          if (params.name === "game_reload")
            head = params.arguments?.packs?.toString() === "head";
          if (
            params.name === "frame_capture" &&
            params.arguments?.inline === false
          )
            return {
              content: [
                { type: "text", text: JSON.stringify({ size: [1280, 720] }) },
              ],
            };
          if (params.name === "frame_capture") {
            const png = new PNG({ width: 1280, height: 720 });
            png.data.fill(255);
            return {
              content: [
                {
                  type: "image",
                  mimeType: "image/png",
                  data: PNG.sync.write(png).toString("base64"),
                },
              ],
            };
          }
          return {
            content: [
              { type: "text", text: JSON.stringify(calls[params.name]()) },
            ],
          };
        });
        return {
          async start() {
            if (process.env.FAIL_HOST || budget !== 0.5)
              throw Error("Host unavailable");
            await server.connect(transport);
            return {
              server: client,
              gpu: "simulated",
              menu: { pid: 12, world: "Scenario" },
              base: ["base"],
              head: [process.env.CONTROL ? "base" : "head"],
            };
          },
          async stop() {
            appendFileSync(process.env.STOP_LOG!, String(attempt));
            await server.close();
            return { cost: 0 };
          },
        };
      },
    },
  },
});
