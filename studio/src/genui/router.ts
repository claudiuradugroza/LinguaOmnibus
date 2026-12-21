// src/genui/router.ts
// UserAction -> ScreenSpec. Deterministic first: every case below maps to
// real data already in the session. The LLM is only used for the
// ExplanationCard in Playground mode (feature-flagged) and never in Verify.
import type { ComponentSpec, ScreenSpec, UserAction } from "./schema";
import type {
  BackendEquivalenceResult,
  LocCheckResult,
  LocRunResult,
  ParityResult,
  TestStatusResult,
} from "@/lib/types";

export interface SessionSnapshot {
  source: string;
  language: string;
  lastCheck?: LocCheckResult;
  lastRun?: LocRunResult;
  lastAST?: unknown;
  parityCache?: ParityResult;
  testCache?: TestStatusResult;
  backendCache?: BackendEquivalenceResult;
}

const SUPPORTED_UI_LANGUAGES = ["en", "ro", "de", "ja", "es", "ru", "fr", "ar", "zh"];

function uiLanguage(language: string): string {
  return SUPPORTED_UI_LANGUAGES.includes(language) ? language : "en";
}

function editorSpec(session: SessionSnapshot): ComponentSpec {
  return {
    component: "CodeEditor",
    slot: "main",
    props: { language: uiLanguage(session.language), source: session.source },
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
    props: { canonical: session.lastAST ?? null, language: uiLanguage(session.language) },
  };
}

function paritySpec(parity: ParityResult): ComponentSpec {
  return {
    component: "ParityMatrix",
    slot: "main",
    props: {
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
    return { mode, components };
  }
  return { mode, components: [] };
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
        ],
      };
    case "check":
      return {
        mode,
        components: [
          editorSpec(session),
          ...(session.lastCheck ? [checkOutputSpec(session.lastCheck)] : []),
        ],
      };
    case "dump_ast":
      return { mode, components: [editorSpec(session), astSpec(session)] };
    case "check_parity":
      return {
        mode,
        components: session.parityCache ? [paritySpec(session.parityCache)] : [],
      };
    case "run_tests":
      return {
        mode,
        components: session.testCache ? [testSpec(session.testCache)] : [],
      };
    case "backend_equivalence":
      return {
        mode,
        components: session.backendCache ? [backendSpec(session.backendCache)] : [],
      };
    case "explain":
      // Static fallback, always available; the LLM-backed variant is
      // feature-flagged and never active in Verify mode.
      return {
        mode,
        components: [
          {
            component: "ExplanationCard",
            slot: "bottom",
            props: {
              topic: userAction.topic,
              body:
                "Deterministic explanation (LLM disabled). Lingua Omnibus compiles the same program " +
                "written in different human languages to the same canonical AST and the same LIR " +
                "structure; only the string data differs. See docs/proof.md for the measured evidence.",
              level: "intermediate",
              citations: ["docs/proof.md"],
            },
          },
        ],
      };
    case "select":
      return defaultLayoutFor(mode, session);
  }
}
