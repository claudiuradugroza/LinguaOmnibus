import { describe, expect, it } from "vitest";
import { defaultLayoutFor, routeIntent, type SessionSnapshot } from "./router";
import type { ScreenSpec } from "./schema";
import type { ParityResult, TestStatusResult } from "@/lib/types";

const base: SessionSnapshot = {
  source: "#lingua: EN\nfunction main() returns Unit:\n    return ()\n",
  language: "en",
  uiLanguage: "en",
  explanationLevel: "intermediate",
  history: [],
};

const parity: ParityResult = {
  groups: [{ id: "hello", languages: ["en", "ro"], status: "pass" }],
  totalGroups: 1,
  totalVariants: 2,
  identicalGroups: 1,
};

const tests: TestStatusResult = {
  total: 2,
  passed: 2,
  failed: 0,
  byCategory: { conformance: { passed: 2, total: 2 } },
};

const names = (spec: ScreenSpec) => spec.components.map((component) => component.component);

describe("defaultLayoutFor", () => {
  it("keeps the editor and history in the Playground", () => {
    expect(names(defaultLayoutFor("playground", base))).toEqual(["CodeEditor", "HistoryList"]);
  });

  it("shows every loaded result in Verify", () => {
    const spec = defaultLayoutFor("verify", { ...base, parityCache: parity, testCache: tests });
    expect(names(spec)).toEqual(["ParityMatrix", "TestStatus"]);
  });

  it("is empty in Verify before anything is loaded", () => {
    expect(defaultLayoutFor("verify", base).components).toHaveLength(0);
  });
});

describe("routeIntent", () => {
  it("keeps the editor when explaining", async () => {
    const spec = await routeIntent("playground", { kind: "explain", topic: "closures" }, base);
    expect(names(spec)).toEqual(["CodeEditor", "HistoryList", "ExplanationCard"]);
  });

  it("keeps the editor for run and check", async () => {
    for (const kind of ["run", "check"] as const) {
      const spec = await routeIntent("playground", { kind }, base);
      expect(names(spec)[0]).toBe("CodeEditor");
    }
  });

  it("shows LIR and AST views on demand", async () => {
    expect(names(await routeIntent("playground", { kind: "emit_lir" }, base))).toContain("LIRView");
    expect(names(await routeIntent("playground", { kind: "dump_ast" }, base))).toContain("ASTView");
  });

  it("localizes parity titles from the UI language", async () => {
    const spec = await routeIntent(
      "verify",
      { kind: "check_parity" },
      { ...base, uiLanguage: "ro", parityCache: parity },
    );
    expect(spec.components[0].props.title).toBe("Paritate LIR");
  });

  it("adds the selected group detail", async () => {
    const spec = await routeIntent(
      "verify",
      { kind: "select", rowId: "hello" },
      { ...base, parityCache: parity },
    );
    expect(names(spec)).toContain("GroupDetail");
  });

  it("ignores a selection that is not in the matrix", async () => {
    const spec = await routeIntent(
      "verify",
      { kind: "select", rowId: "missing" },
      { ...base, parityCache: parity },
    );
    expect(names(spec)).not.toContain("GroupDetail");
  });

  it("uses the explanation level from preferences", async () => {
    const spec = await routeIntent(
      "playground",
      { kind: "explain", topic: "closures" },
      { ...base, explanationLevel: "advanced" },
    );
    const card = spec.components.find((component) => component.component === "ExplanationCard");
    expect(card?.props.level).toBe("advanced");
  });

  it("prefers a cached LLM explanation for the same topic", async () => {
    const spec = await routeIntent(
      "playground",
      { kind: "explain", topic: "closures" },
      {
        ...base,
        explainCache: {
          topic: "closures",
          body: "LLM body",
          level: "advanced",
          citations: ["docs/proof.md"],
          provider: "ollama:test",
        },
      },
    );
    const card = spec.components.find((component) => component.component === "ExplanationCard");
    expect(card?.props.body).toBe("LLM body");
    expect(card?.props.level).toBe("advanced");
    expect(card?.props.provider).toBe("ollama:test");
  });
});
