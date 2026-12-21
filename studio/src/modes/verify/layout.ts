// src/modes/verify/layout.ts
import type { SlotLayout } from "@/genui/ScreenSlots";

// Verify: the dashboard is the main slot; raw details on the side.
export const verifyLayout: SlotLayout = {
  main: "min-h-[20rem]",
  side: "flex flex-col gap-4",
  bottom: "flex flex-col gap-2",
  inspector: "text-xs text-slate-500",
};
