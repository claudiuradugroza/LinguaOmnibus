// src/genui/composer.ts
// ScreenSpec -> validated React tree.
// For every ComponentSpec:
//   1. Validate props with the registry schema (guards.parseOrNull)
//   2. On failure: skip that component and log (never crash the screen)
//   3. Render into the slot defined by the active mode's layout
import { createElement, type ReactNode } from "react";
import { componentMap, type ComponentName } from "@/components/registry";
import type { ComponentSpec, ScreenSpec, SlotName } from "./schema";
import { MAX_COMPONENTS_PER_SCREEN, parseOrNull } from "./guards";

export type ComposedScreen = Record<SlotName, ReactNode[]>;

export function composeScreen(
  spec: ScreenSpec,
  bindings: Partial<Record<ComponentName, Record<string, unknown>>> = {},
): ComposedScreen {
  const slots: ComposedScreen = { main: [], side: [], bottom: [], inspector: [] };
  const limited = spec.components
    .slice()
    .sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0))
    .slice(0, MAX_COMPONENTS_PER_SCREEN);

  limited.forEach((component: ComponentSpec, i) => {
    const props = parseOrNull(component.component, component.props);
    if (props === null) {
      return; // skipped; already logged
    }
    const Component = componentMap[component.component];
    slots[component.slot].push(
      createElement(Component, {
        key: `${component.component}-${i}`,
        ...props,
        ...(bindings[component.component] ?? {}),
      }),
    );
  });

  return slots;
}
