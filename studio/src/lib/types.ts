// Shared result types between the Tauri commands and the UI.
// Keep in sync with studio/src-tauri/src/commands/*.rs

export interface Diagnostic {
  file: string;
  line: number;
  column: number;
  severity: "error" | "warning" | "info";
  message: string;
}

export interface LocCheckResult {
  ok: boolean;
  diagnostics: Diagnostic[];
  fileCount: number;
}

export interface LocRunResult {
  stdout: string;
  stderr: string;
  exitCode: number;
  durationMs: number;
}

export interface LocAstResult {
  canonical: unknown;
}

export interface ParityGroup {
  id: string;
  languages: string[];
  status: "pass" | "fail" | "skip";
}

export interface ParityResult {
  groups: ParityGroup[];
  totalGroups: number;
  totalVariants: number;
  identicalGroups: number;
  rawOutput?: string;
}

export interface CategoryResult {
  passed: number;
  total: number;
}

export interface TestStatusResult {
  total: number;
  passed: number;
  failed: number;
  byCategory: Record<string, CategoryResult>;
  rawOutput?: string;
}

export interface EquivalencePair {
  source: string;
  target: string;
  agreed: number;
  skipped: number;
  disagreed: number;
}

export interface BackendEquivalenceResult {
  pairs: EquivalencePair[];
  rawOutput?: string;
}

export interface PackInfo {
  name: string;
  code: string;
  keywordCount: number;
  exercised: boolean;
}

export interface Collision {
  pack: string;
  keyword: string;
  note: string;
}

export interface ToolchainStatus {
  repoRoot: string;
  loc: string;
  lotest: string;
  python: string;
  locAvailable: boolean;
  lotestAvailable: boolean;
  pythonAvailable: boolean;
}

export interface ExplanationResult {
  topic: string;
  body: string;
  level: "beginner" | "intermediate" | "advanced";
  citations: string[];
  provider: string;
}
