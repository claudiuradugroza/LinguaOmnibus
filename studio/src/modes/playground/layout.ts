// src/modes/playground/layout.ts
import type { SlotLayout } from "@/genui/ScreenSlots";

// Playground: editor on the left, run/AST output on the right,
// explanations at the bottom.
export const playgroundLayout: SlotLayout = {
  main: "min-h-[24rem]",
  side: "flex flex-col gap-4",
  bottom: "flex flex-col gap-2",
  inspector: "text-xs text-slate-500",
};
