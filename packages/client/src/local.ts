import { execFileSync } from "node:child_process";
import {
  mkdirSync,
  writeFileSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  mkdtempSync,
  copyFileSync,
  symlinkSync,
  existsSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { homedir } from "node:os";
import nbt from "prismarine-nbt";
import { prepareWorld } from "./world.js";
import type { Lease } from "./session.js";

// Digits remain readable on the world card when only OCR is available.
const worldTitle = "12345678";
export function flatWorld(path: string) {
  const layers = {
    biome_id: 1,
    block_layers: [
      ["bedrock", 1],
      ["dirt", 2],
      ["grass", 1],
    ].map(([name, count]) => ({ block_name: "minecraft:" + name, count })),
    encoding_version: 6,
    structure_options: null,
    world_version: "version.post_1_18",
  };
  const data = nbt.writeUncompressed(
    nbt.comp(
      {
        LevelName: nbt.string(worldTitle),
        Generator: nbt.int(2),
        GameType: nbt.int(1),
        Difficulty: nbt.int(0),
        commandsEnabled: nbt.byte(1),
        hasBeenLoadedInCreative: nbt.byte(1),
        MultiplayerGame: nbt.byte(0),
        LANBroadcast: nbt.byte(0),
        SpawnX: nbt.int(0),
        SpawnY: nbt.int(-59),
        SpawnZ: nbt.int(0),
        StorageVersion: nbt.int(10),
        NetworkVersion: nbt.int(0),
        LastPlayed: nbt.long([0, Math.floor(Date.now() / 1000)]),
        RandomSeed: nbt.long([0, 42]),
        Time: nbt.long([0, 1000]),
        FlatWorldLayers: nbt.string(JSON.stringify(layers)),
        lastOpenedWithVersion: nbt.list(nbt.int([1, 21, 60, 0, 0])),
        MinimumCompatibleClientVersion: nbt.list(nbt.int([1, 21, 0, 0, 0])),
        baseGameVersion: nbt.string("*"),
        worldStartCount: nbt.int(0),
      },
      "",
    ) as unknown as nbt.NBT,
    "little",
  );
  const header = Buffer.alloc(8);
  header.writeInt32LE(10);
  header.writeInt32LE(data.length, 4);
  mkdirSync(join(path, "db"), { recursive: true });
  writeFileSync(join(path, "level.dat"), Buffer.concat([header, data]));
  writeFileSync(join(path, "levelname.txt"), worldTitle);
}
export function local(
  base: string[],
  head: string[],
  subpacks: Record<string, string>,
): Lease {
  let root: string | undefined;
  return {
    async start() {
      if (process.platform !== "linux")
        throw Error("Use a dedicated lease outside Linux");
      const cache = join(homedir(), ".cache", "bedrock-tests");
      mkdirSync(cache, { recursive: true });
      const dir = (root = mkdtempSync(join(cache, "run-")));
      const source = realpathSync(
        process.env.MCBE_GDK_ROOT ||
          join(
            process.env.XDG_DATA_HOME || join(homedir(), ".local/share"),
            "mcbe-gdk-linux",
          ),
      );
      const launcher = join(dir, "share/mcbe-gdk-linux"),
        profile = join(launcher, "profile"),
        prefix = join(profile, "compatdata/pfx"),
        game = join(launcher, "game");
      const binary = process.env.BEDROCK_MCP_BIN || "bedrock-mcp";
      const copy = (from: string, to: string) =>
        execFileSync("cp", ["-a", "--reflink=auto", from, to], {
          timeout: 120000,
        });
      mkdirSync(profile, { recursive: true });
      for (const name of ["lib", "etc", "engine-release", "source-dir"])
        copy(join(source, name), join(launcher, name));
      symlinkSync(join(source, "engine"), join(launcher, "engine"));
      const original = realpathSync(
        process.env.BEDROCK_TEST_GAME_DIR ||
          readFileSync(join(source, "game-dir"), "utf8").trim(),
      );
      copy(original, game);
      for (const file of [
        "MicrosoftGame.Config",
        "Microsoft.WindowsAppRuntime.Bootstrap.dll",
      ]) {
        const backup = join(source, "profile/engine-state", file + ".original");
        if (!process.env.BEDROCK_TEST_GAME_DIR && existsSync(backup)) {
          if (realpathSync(game) !== game) throw Error("Invalid game copy");
          rmSync(join(game, file), { force: true });
          copyFileSync(backup, join(game, file));
        }
      }
      writeFileSync(join(launcher, "game-dir"), game + "\n");
      const settings = JSON.parse(
        readFileSync(join(source, "profile/settings.json"), "utf8"),
      );
      settings.game_dir = game;
      writeFileSync(join(profile, "settings.json"), JSON.stringify(settings));
      for (const name of ["umu", "xodus-xcurl", "last-xuid"])
        copy(join(source, "profile", name), join(profile, name));
      const src = join(source, "profile/compatdata/pfx");
      mkdirSync(prefix, { recursive: true });
      execFileSync(
        "rsync",
        [
          "-a",
          "--exclude=Minecraft Bedrock",
          "--exclude=Temp/",
          src + "/",
          prefix + "/",
        ],
        { timeout: 120000 },
      );
      const users =
        "drive_c/users/steamuser/AppData/Roaming/Minecraft Bedrock/Users";
      const shared = join(prefix, users, "Shared/games/com.mojang");
      for (const path of [
        "drive_c",
        "drive_c/users",
        "drive_c/users/steamuser",
        "drive_c/users/steamuser/AppData",
        "drive_c/users/steamuser/AppData/Roaming",
      ]) {
        const p = join(prefix, path);
        if (realpathSync(p) !== p)
          throw Error("Refusing linked profile directory " + path);
      }
      mkdirSync(join(shared, "minecraftpe"), { recursive: true });
      mkdirSync(join(shared, "minecraftWorlds"));
      const accounts = readdirSync(join(src, users)).filter((x) =>
        /^\d+$/.test(x),
      );
      for (const id of accounts) {
        const p = join(prefix, users, id, "games");
        mkdirSync(p, { recursive: true });
        symlinkSync(shared, join(p, "com.mojang"));
      }
      copyFileSync(
        join(src, users, "Shared/games/com.mojang/minecraftpe/options.txt"),
        join(shared, "minecraftpe/options.txt"),
      );
      const bridge = join(dir, "bridge"),
        template = join(dir, "flat");
      flatWorld(template);
      for (const [name, bytes] of JSON.parse(
        execFileSync(binary, ["bridge-files"], {
          encoding: "utf8",
          timeout: 10000,
          maxBuffer: 16000000,
        }),
      ) as [string, number[]][]) {
        const target = resolve(bridge, name);
        if (!target.startsWith(bridge + "/"))
          throw Error("Invalid Bridge path");
        mkdirSync(join(target, ".."), { recursive: true });
        writeFileSync(target, Buffer.from(bytes));
      }
      prepareWorld({ subpacks, shared, bridge, template, base });
      const tmp = join(dir, "tmp");
      mkdirSync(join(tmp, ".X11-unix"), { recursive: true });
      const env: Record<string, string> = {
        XDG_DATA_HOME: join(dir, "share"),
        MCBE_GDK_ROOT: launcher,
        BOL_WINEPREFIX: prefix,
        TMPDIR: tmp,
        BEDROCK_MCP_UNSTABLE: "1",
      };
      for (const key of [
        "XDG_RUNTIME_DIR",
        "USER",
        "LOGNAME",
        "XDG_SESSION_TYPE",
        "DBUS_SESSION_BUS_ADDRESS",
        "PULSE_SERVER",
        "BEDROCK_MCP_WINDOWS_DIR",
      ])
        if (process.env[key]) env[key] = process.env[key]!;
      return {
        gpu: "local",
        base,
        head,
        server: {
          command: "bwrap",
          args: [
            "--die-with-parent",
            "--bind",
            "/",
            "/",
            "--dev-bind",
            "/dev",
            "/dev",
            "--proc",
            "/proc",
            "--bind",
            tmp,
            "/tmp",
            "--ro-bind",
            source,
            source,
            "--ro-bind",
            original,
            original,
            "--",
            binary,
          ],
          env,
        },
      };
    },
    async stop() {
      // Remove only this lease's mkdtemp directory. The copied prefix can
      // contain dangling Wine links and long paths. Never follow those links.
      if (root) {
        execFileSync("rm", ["-rf", "--", root], { timeout: 120000 });
        if (existsSync(root)) throw Error("Test profile cleanup failed");
        root = undefined;
      }
      return { cost: 0 };
    },
  };
}
