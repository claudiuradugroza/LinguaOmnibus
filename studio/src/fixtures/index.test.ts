import { describe, expect, it } from "vitest";
import { DEFAULT_FIXTURE, FIXTURES } from "./index";

describe("fixtures", () => {
  it("has unique ids and non-empty sources", () => {
    expect(new Set(FIXTURES.map((fixture) => fixture.id)).size).toBe(FIXTURES.length);
    for (const fixture of FIXTURES) {
      expect(fixture.source.length).toBeGreaterThan(0);
      expect(fixture.language).toMatch(/^[a-z]{2}$/);
      expect(fixture.label.length).toBeGreaterThan(0);
    }
  });

  it("includes right-to-left content", () => {
    const arabic = FIXTURES.find((fixture) => fixture.language === "ar");
    expect(arabic?.source).toContain("#lingua: AR");
  });

  it("defaults to the English hello world", () => {
    expect(DEFAULT_FIXTURE.id).toBe("hello-en");
  });
});
