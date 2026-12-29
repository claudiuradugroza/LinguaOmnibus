import type { ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { composeScreen } from "./composer";
import { MAX_COMPONENTS_PER_SCREEN } from "./guards";
import type { ScreenSpec } from "./schema";

const spec: ScreenSpec = {
  mode: "playground",
  components: [
    { component: "CodeEditor", slot: "main", props: { language: "en", source: "x" } },
    { component: "RunOutput", slot: "side", props: { stdout: "ok", exitCode: 0 } },
  ],
};

describe("composeScreen", () => {
  it("renders valid specs into their slots", () => {
    const slots = composeScreen(spec);
    expect(slots.main).toHaveLength(1);
    expect(slots.side).toHaveLength(1);
    expect(slots.bottom).toHaveLength(0);
    expect(slots.inspector).toHaveLength(0);
  });

  it("skips invalid components instead of crashing", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const slots = composeScreen({
      mode: "playground",
      components: [{ component: "RunOutput", slot: "side", props: {} }],
    });
    expect(slots.side).toHaveLength(0);
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });

  it("caps the number of components per screen", () => {
    const components = Array.from({ length: MAX_COMPONENTS_PER_SCREEN + 5 }, () => ({
      component: "RunOutput" as const,
      slot: "side" as const,
      props: { stdout: "x", exitCode: 0 },
    }));
    const slots = composeScreen({ mode: "playground", components });
    expect(slots.side).toHaveLength(MAX_COMPONENTS_PER_SCREEN);
  });

  it("lets bindings override validated props", () => {
    const slots = composeScreen(spec, { CodeEditor: { source: "live" } });
    const element = slots.main[0] as ReactElement<{ source: string }>;
    expect(element.props.source).toBe("live");
  });
});
