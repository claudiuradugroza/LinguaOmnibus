import { describe, expect, it, vi } from "vitest";
import { isKnownComponent, parseOrNull } from "./guards";

describe("guards", () => {
  it("parses valid props", () => {
    expect(parseOrNull("RunOutput", { stdout: "hi", exitCode: 0 })).toEqual({
      stdout: "hi",
      exitCode: 0,
    });
  });

  it("applies schema defaults", () => {
    const props = parseOrNull("ASTView", { canonical: { kind: "File" }, language: "en" });
    expect(props?.collapsed).toBe(true);
  });

  it("returns null for invalid props and logs", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    expect(parseOrNull("RunOutput", { stdout: 1 })).toBeNull();
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });

  it("whitelists only registered components", () => {
    expect(isKnownComponent("CodeEditor")).toBe(true);
    expect(isKnownComponent("Script")).toBe(false);
  });
});
