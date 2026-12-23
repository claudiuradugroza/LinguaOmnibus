// src/components/schemas.ts
// Zod schemas for every component the GenUI layer may compose.
// The composer MUST validate every ComponentSpec against these before
// it reaches React.
import { z } from "zod";

export const componentSchemas = {
  CodeEditor: z.object({
    // Language-pack code the source is written in (en, ro, ar, ...).
    language: z.string().min(1),
    source: z.string(),
    readOnly: z.boolean().default(false),
    highlightLines: z.array(z.number()).optional(),
  }),
  RunOutput: z.object({
    stdout: z.string(),
    stderr: z.string().optional(),
    exitCode: z.number(),
    durationMs: z.number().optional(),
  }),
  ASTView: z.object({
    canonical: z.unknown(), // from loc dump-ast --canonical
    language: z.string(),
    collapsed: z.boolean().default(true),
  }),
  LIRView: z.object({
    lir: z.string(), // from loc emit-lir
    language: z.string(),
    collapsed: z.boolean().default(true),
  }),
  GroupDetail: z.object({
    id: z.string(),
    languages: z.array(z.string()),
    status: z.enum(["pass", "fail", "skip"]),
  }),
  HistoryList: z.object({
    entries: z.array(
      z.object({
        id: z.number(),
        action: z.string(),
        language: z.string(),
        createdAt: z.string(),
        summary: z.string().optional(),
      }),
    ),
  }),
  ParityMatrix: z.object({
    title: z.string().default(""),
    groups: z.array(
      z.object({
        id: z.string(),
        languages: z.array(z.string()),
        status: z.enum(["pass", "fail", "skip"]),
      }),
    ),
    filter: z.string().optional(),
  }),
  TestStatus: z.object({
    total: z.number(),
    passed: z.number(),
    failed: z.number(),
    byCategory: z.record(z.string(), z.object({ passed: z.number(), total: z.number() })),
  }),
  BackendEquivalence: z.object({
    pairs: z.array(
      z.object({
        source: z.enum(["C", "LLVM", "x86_64", "WASM", "ARM64", "RISC-V", "PowerPC64"]),
        target: z.enum(["C", "LLVM", "x86_64", "WASM", "ARM64", "RISC-V", "PowerPC64"]),
        agreed: z.number(),
        skipped: z.number(),
        disagreed: z.number(),
      }),
    ),
  }),
  ExplanationCard: z.object({
    topic: z.string(),
    body: z.string(), // may come from the LLM, but always validated
    level: z.enum(["beginner", "intermediate", "advanced"]),
    citations: z.array(z.string()).optional(), // references to docs/proof.md
    provider: z.string().optional(), // e.g. ollama:qwen3.5:4b
  }),
} as const;

export type ComponentName = keyof typeof componentSchemas;
