// src/genui/router.ts
// UserAction -> ScreenSpec. Deterministic first: every case below maps to
// real data already in the session. The LLM is only used for the
// ExplanationCard in Playground mode (feature-flagged) and never in Verify.
import type { ComponentSpec, ScreenSpec, UserAction } from "./schema";
import { translate } from "@/lib/i18n";
import type { HistoryEntry } from "@/lib/db";
import type {
  BackendEquivalenceResult,
  ExplanationResult,
  LocCheckResult,
  LocRunResult,
  ParityResult,
  TestStatusResult,
} from "@/lib/types";

export interface SessionSnapshot {
  source: string;
  language: string;
  uiLanguage: string;
  explanationLevel: "beginner" | "intermediate" | "advanced";
  lastCheck?: LocCheckResult;
  lastRun?: LocRunResult;
  lastAST?: unknown;
  lastLIR?: string;
  parityCache?: ParityResult;
  semanticCache?: ParityResult;
  testCache?: TestStatusResult;
  backendCache?: BackendEquivalenceResult;
  explainCache?: ExplanationResult;
  history?: HistoryEntry[];
}

function editorSpec(session: SessionSnapshot): ComponentSpec {
  return {
    component: "CodeEditor",
    slot: "main",
    // `language` is the language the source is written in (a language-pack
    // code), not the language of the Studio chrome.
    props: { language: session.language, source: session.source },
  };
}

function runOutputSpec(run: LocRunResult): ComponentSpec {
  return {
    component: "RunOutput",
    slot: "side",
    props: {
      stdout: run.stdout,
      stderr: run.stderr || undefined,
      exitCode: run.exitCode,
      durationMs: run.durationMs,
    },
  };
}

function checkOutputSpec(check: LocCheckResult): ComponentSpec {
  return {
    component: "RunOutput",
    slot: "side",
    props: {
      stdout: check.ok ? "check: OK" : "",
      stderr: check.ok
        ? undefined
        : check.diagnostics.map((d) => `${d.file}:${d.line}:${d.column} ${d.message}`).join("\n"),
      exitCode: check.ok ? 0 : 1,
    },
  };
}

function astSpec(session: SessionSnapshot): ComponentSpec {
  return {
    component: "ASTView",
    slot: "side",
    props: { canonical: session.lastAST ?? null, language: session.language },
  };
}

function lirSpec(session: SessionSnapshot): ComponentSpec {
  return {
    component: "LIRView",
    slot: "side",
    props: { lir: session.lastLIR ?? "", language: session.language },
  };
}

function historySpec(history: HistoryEntry[]): ComponentSpec {
  return {
    component: "HistoryList",
    slot: "side",
    props: {
      entries: history.map(({ id, action, language, createdAt, summary }) => ({
        id,
        action,
        language,
        createdAt,
        summary,
      })),
    },
  };
}

function paritySpec(parity: ParityResult, title: string): ComponentSpec {
  return {
    component: "ParityMatrix",
    slot: "main",
    props: {
      title,
      groups: parity.groups.map((g) => ({ id: g.id, languages: g.languages, status: g.status })),
    },
  };
}

function testSpec(tests: TestStatusResult): ComponentSpec {
  return {
    component: "TestStatus",
    slot: "main",
    props: {
      total: tests.total,
      passed: tests.passed,
      failed: tests.failed,
      byCategory: tests.byCategory,
    },
  };
}

function backendSpec(backend: BackendEquivalenceResult): ComponentSpec {
  return {
    component: "BackendEquivalence",
    slot: "main",
    // The registry schema restricts the pair names to the known backends.
    props: { pairs: backend.pairs },
  };
}

export function defaultLayoutFor(mode: "playground" | "verify", session: SessionSnapshot): ScreenSpec {
  if (mode === "playground") {
    const components = [editorSpec(session)];
    if (session.lastRun) {
      components.push(runOutputSpec(session.lastRun));
    } else if (session.lastCheck) {
      components.push(checkOutputSpec(session.lastCheck));
    }
    components.push(historySpec(session.history ?? []));
    return { mode, components };
  }
  const components: ComponentSpec[] = [];
  if (session.parityCache) {
    components.push(paritySpec(session.parityCache, translate(session.uiLanguage, "verify.lirParity")));
  }
  if (session.semanticCache) {
    components.push(paritySpec(session.semanticCache, translate(session.uiLanguage, "verify.semanticParity")));
  }
  if (session.testCache) {
    components.push(testSpec(session.testCache));
  }
  if (session.backendCache) {
    components.push(backendSpec(session.backendCache));
  }
  return { mode, components };
}

/**
 * Route one user action to a ScreenSpec.
 * Precondition: the caller has already executed the side effect (e.g. run
 * loc) and refreshed the session snapshot.
 */
export async function routeIntent(
  mode: "playground" | "verify",
  userAction: UserAction,
  session: SessionSnapshot,
): Promise<ScreenSpec> {
  switch (userAction.kind) {
    case "run":
      return {
        mode,
        components: [
          editorSpec(session),
          ...(session.lastRun ? [runOutputSpec(session.lastRun)] : []),
          historySpec(session.history ?? []),
        ],
      };
    case "check":
      return {
        mode,
        components: [
          editorSpec(session),
          ...(session.lastCheck ? [checkOutputSpec(session.lastCheck)] : []),
          historySpec(session.history ?? []),
        ],
      };
    case "dump_ast":
      return {
        mode,
        components: [
          editorSpec(session),
          astSpec(session),
          historySpec(session.history ?? []),
        ],
      };
    case "emit_lir":
      return {
        mode,
        components: [
          editorSpec(session),
          lirSpec(session),
          historySpec(session.history ?? []),
        ],
      };
    case "check_parity":
    case "check_semantic_parity":
    case "run_tests":
    case "backend_equivalence":
      // Refresh the dashboard: keep every result already loaded instead of
      // replacing the screen with only the most recent one.
      return defaultLayoutFor(mode, session);
    case "explain": {
      // Static fallback, always available; the LLM-backed variant is
      // feature-flagged and never active in Verify mode.
      const screen = defaultLayoutFor(mode, session);
      const cached =
        session.explainCache?.topic === userAction.topic
          ? session.explainCache
          : undefined;
      screen.components.push({
        component: "ExplanationCard",
        slot: "bottom",
        props: {
          topic: userAction.topic,
          body: cached?.body ?? translate(session.uiLanguage, "explain.staticBody"),
          level: cached?.level ?? session.explanationLevel,
          citations: cached?.citations ?? ["docs/proof.md"],
          provider: cached?.provider,
        },
      });
      return screen;
    }
    case "select": {
      const screen = defaultLayoutFor(mode, session);
      const group = session.parityCache?.groups.find((g) => g.id === userAction.rowId);
      if (group) {
        screen.components.push({
          component: "GroupDetail",
          slot: "bottom",
          props: { id: group.id, languages: group.languages, status: group.status },
        });
      }
      return screen;
    }
  }
}
