// src/components/registry-types.ts
import type { z } from "zod";
import type { componentSchemas, ComponentName } from "./schemas";

// Props type of a registry component, inferred from its Zod schema.
export type ComponentProps<N extends ComponentName> = z.infer<(typeof componentSchemas)[N]>;
