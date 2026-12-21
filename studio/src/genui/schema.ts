// src/genui/schema.ts
// The GenUI contract: the composer may ONLY render ComponentSpecs that
// validate against the registry's Zod schemas.
import type { ComponentName } from "@/components/registry";

export type SlotName = "main" | "side" | "bottom" | "inspector";

export interface ComponentSpec {
  component: ComponentName;
  props: Record<string, unknown>;
  slot: SlotName;
  priority?: number;
}

export interface ScreenSpec {
  mode: "playground" | "verify";
  components: ComponentSpec[];
}

// A user action that the router turns into a ScreenSpec.
export type UserAction =
  | { kind: "run" }
  | { kind: "check" }
  | { kind: "dump_ast" }
  | { kind: "emit_lir" }
  | { kind: "check_parity" }
  | { kind: "check_semantic_parity" }
  | { kind: "run_tests" }
  | { kind: "backend_equivalence" }
  | { kind: "explain"; topic: string }
  | { kind: "select"; rowId: string };
