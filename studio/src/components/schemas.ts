// src/components/schemas.ts
// Zod schemas for every component the GenUI layer may compose.
// The composer MUST validate every ComponentSpec against these before
// it reaches React.
import { z } from "zod";

const languageEnum = z.enum(["en", "ro", "de", "ja", "es", "ru", "fr", "ar", "zh"]);

export const componentSchemas = {
  CodeEditor: z.object({
    language: languageEnum,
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
  ParityMatrix: z.object({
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
  }),
} as const;

export type ComponentName = keyof typeof componentSchemas;
