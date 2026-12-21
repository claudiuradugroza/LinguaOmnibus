// src/genui/guards.ts
// Whitelist + limits + parse-or-fallback. No ComponentSpec may reach React
// without passing through here.
import type { z } from "zod";
import { componentSchemas, type ComponentName } from "@/components/schemas";

// Hard limits so a misbehaving router cannot flood a screen.
export const MAX_COMPONENTS_PER_SCREEN = 12;
export const MAX_SOURCE_BYTES = 1_000_000;

export function isKnownComponent(name: string): name is ComponentName {
  return name in componentSchemas;
}

/**
 * Validate `props` against the component's schema.
 * Returns the parsed props, or null when invalid (the caller skips the
 * component and logs a warning instead of crashing the screen).
 */
export function parseOrNull<N extends ComponentName>(
  name: N,
  props: unknown,
): z.infer<(typeof componentSchemas)[N]> | null {
  const schema = componentSchemas[name] as z.ZodTypeAny;
  const parsed = schema.safeParse(props);
  if (!parsed.success) {
    console.warn(`[genui] skipped invalid ${name}:`, parsed.error.flatten());
    return null;
  }
  return parsed.data;
}
