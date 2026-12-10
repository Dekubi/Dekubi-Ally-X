import { defineConfig, bindings, exports } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

export default defineConfig({
  worker: {
    name: "dekubi-online",
    compatibilityDate: "2026-12-01",
    entrypoint,
    exports: {
      Room: exports.durableObject({ storage: "sqlite" }),
      Lobby: exports.durableObject({ storage: "sqlite" }),
    },
    env: {
      ROOM: bindings.durableObject({ worker: "dekubi-online", exportName: "Room" }),
      LOBBY: bindings.durableObject({ worker: "dekubi-online", exportName: "Lobby" }),
    },
    // No request logs: player addresses are never stored.
    observability: { enabled: false },
  },
});
