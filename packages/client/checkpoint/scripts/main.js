import {
  system,
  CommandPermissionLevel,
  CustomCommandStatus,
  Player,
  EntityComponentTypes,
} from "@minecraft/server";
const ok = (value) => ({
  status: CustomCommandStatus.Success,
  message: JSON.stringify(value),
});
const fail = (message) => ({ status: CustomCommandStatus.Failure, message });
system.beforeEvents.startup.subscribe((event) => {
  // Sample moving actors together. Separate WebSocket reads can span several ticks.
  event.customCommandRegistry.registerCommand(
    {
      name: "scenario:checkpoint",
      description: "Read scenario state within 32 blocks",
      permissionLevel: CommandPermissionLevel.GameDirectors,
    },
    ({ sourceEntity: player }) => {
      if (!(player instanceof Player)) return fail("Run as a player");
      const entities = player.dimension.getEntities({
        location: player.location,
        maxDistance: 32,
        excludeTypes: ["minecraft:player"],
        closest: 257,
      });
      if (entities.length > 256)
        return fail("Too many entities for a checkpoint");
      const rotation = player.getRotation();
      return ok({
        player: {
          location: player.location,
          dimension: player.dimension.id,
          yaw: rotation.y,
          pitch: rotation.x,
          mountId:
            player.getComponent(EntityComponentTypes.Riding)?.entityRidingOn
              .id ?? null,
          riding:
            player.getComponent(EntityComponentTypes.Riding)?.entityRidingOn
              .typeId ?? null,
        },

        entities: entities.map((entity) => ({
          drop: describeDrop(entity),
          type: entity.typeId,
          location: entity.location,
        })),
      });
    },
  );
});

function describeDrop(entity) {
  const stack = entity.getComponent(EntityComponentTypes.Item)?.itemStack;
  return stack ? { id: stack.typeId, amount: stack.amount } : null;
}
