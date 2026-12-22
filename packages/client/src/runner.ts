import {
  test as base,
  defineConfig as config,
  type PlaywrightTestConfig,
  type TestInfo,
  type TestType,
} from "@playwright/test";
import { fileURLToPath } from "node:url";
import { Screen } from "./screen.js";
import { Session, type Settings } from "./session.js";
import { Game, SetupError } from "./game.js";
import { Player, World } from "./actors.js";
import type { Tools } from "./client.js";
type Fixtures = {
  screen: Screen;
  game: Game;
  tools: Tools;
  world: World;
  player: Player;
};
type Internal = Settings & Fixtures & { session: Session };
const extended = (base as unknown as TestType<{}, {}>).extend<Internal>({
  subpacks: [{}, { option: true }],
  clean: [true, { option: true }],
  record: [true, { option: true }],
  warmUp: [true, { option: true }],
  noise: [true, { option: true }],
  time: ["noon", { option: true }],
  weather: ["clear", { option: true }],
  spawnPoint: [[0.5, -60, 0.5], { option: true }],
  gamerules: [{}, { option: true }],
  mode: ["compare", { option: true }],
  host: [undefined, { option: true }],
  base: [[], { option: true }],
  head: [[], { option: true }],
  costCap: [1, { option: true }],
  session: async (
    {
      subpacks,
      clean,
      record,
      warmUp,
      noise,
      time,
      weather,
      spawnPoint,
      gamerules,
      mode,
      host,
      base,
      head,
      costCap,
    },
    use,
    info,
  ) => {
    const options: Settings = {
      subpacks,
      clean,
      record,
      warmUp,
      noise,
      time,
      weather,
      spawnPoint,
      gamerules,
      mode,
      host,
      base: process.env.BEDROCK_TEST_BASE
        ? JSON.parse(process.env.BEDROCK_TEST_BASE)
        : base,
      head: process.env.BEDROCK_TEST_HEAD
        ? JSON.parse(process.env.BEDROCK_TEST_HEAD)
        : head,
      costCap,
    };
    const session = new Session(info, options);
    try {
      await session.open();
      await use(session);
    } finally {
      await session.stop();
    }
  },
  screen: async ({ game }, use) => use(new Screen(game)),
  game: async ({ session }, use) => use(session.game),
  tools: async ({ game }, use) => use(game.tools),
  player: async ({ game }, use) => use(new Player(game)),
  world: async ({ game }, use) => use(new World(game)),
});
// Playwright owns discovery, fixtures, timeouts, steps and reporting. Only
// replay the test callback, keeping the same fixture session for all builds.
const registration: ProxyHandler<typeof extended> = {
  get(target, key, receiver) {
    const member = Reflect.get(target, key, receiver);
    if (["only", "skip", "fixme", "fail"].includes(String(key)))
      return new Proxy(member, registration);
    return member;
  },
  apply(target, self, args) {
    if (typeof args[0] !== "string" || typeof args.at(-1) !== "function")
      return Reflect.apply(target, self, args);
    const body = args.pop();
    return Reflect.apply(target, self, [
      ...args,
      async (
        { session, game, tools, player, world, screen }: Internal,
        info: TestInfo,
      ) => {
        for (;;) {
          try {
            return await session.play(() =>
              body({ game, tools, player, world, screen }, info),
            );
          } catch (e) {
            if (!(e instanceof SetupError)) throw e;
            await session.retry(e);
            game = session.game;
            tools = game.tools;
            player = new Player(game);
            world = new World(game);
            screen = new Screen(game);
          }
        }
      },
    ]);
  },
};
export const test = new Proxy(extended, registration);
export function defineConfig(options: PlaywrightTestConfig<Settings> = {}) {
  return config<Settings>({
    timeout: 480000,
    reporter: [
      ["list"],
      ["html", { open: "never" }],
      [fileURLToPath(new URL("./reporter.js", import.meta.url))],
    ],
    ...options,
    ...(process.env.BEDROCK_TEST_FILES
      ? {
          respectGitIgnore: false,
          testMatch: JSON.parse(process.env.BEDROCK_TEST_FILES),
        }
      : {}),
    workers: 1,
    retries: 0,
    fullyParallel: false,
  });
}
