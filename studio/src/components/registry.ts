// src/components/registry.ts
// The single place where component names, Zod schemas and React
// implementations are joined. The GenUI layer can only compose what
// exists here.
import type { ComponentType } from "react";
import { componentSchemas, type ComponentName } from "./schemas";
import { CodeEditor } from "./CodeEditor";
import { RunOutput } from "./RunOutput";
import { ASTView } from "./ASTView";
import { LIRView } from "./LIRView";
import { GroupDetail } from "./GroupDetail";
import { HistoryList } from "./HistoryList";
import { ParityMatrix } from "./ParityMatrix";
import { TestStatus } from "./TestStatus";
import { BackendEquivalence } from "./BackendEquivalence";
import { ExplanationCard } from "./ExplanationCard";

export { componentSchemas };
export type { ComponentName };

// The props of every component are schema-validated before render, so the
// registry can erase them to a common type here.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export const componentMap: Record<ComponentName, ComponentType<any>> = {
  CodeEditor,
  RunOutput,
  ASTView,
  LIRView,
  GroupDetail,
  HistoryList,
  ParityMatrix,
  TestStatus,
  BackendEquivalence,
  ExplanationCard,
};
