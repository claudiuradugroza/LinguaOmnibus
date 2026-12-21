import { describe, expect, it } from "vitest";
import en from "@/i18n/en.json";
import ro from "@/i18n/ro.json";
import { STATUS_KEYS, UI_LANGUAGES, translate } from "./i18n";

describe("translate", () => {
  it("returns the English source text", () => {
    expect(translate("en", "playground.check")).toBe("Check");
  });

  it("returns the Romanian translation", () => {
    expect(translate("ro", "playground.check")).toBe("Verifică");
  });

  it("falls back to English for an unknown language", () => {
    expect(translate("xx", "playground.check")).toBe("Check");
  });

  it("interpolates parameters", () => {
    expect(translate("en", "common.groups", { count: 3 })).toBe("3 groups");
    expect(translate("ro", "common.groups", { count: 3 })).toBe("3 grupuri");
  });

  it("keeps both dictionaries in sync", () => {
    const enKeys = Object.keys(en).sort();
    const roKeys = Object.keys(ro).sort();
    expect(roKeys).toEqual(enKeys);
  });

  it("lists the available UI languages", () => {
    expect(UI_LANGUAGES.map((language) => language.code)).toEqual(["en", "ro"]);
  });

  it("maps every parity status to a translation key", () => {
    expect(STATUS_KEYS.pass).toBe("status.pass");
    expect(STATUS_KEYS.fail).toBe("status.fail");
    expect(STATUS_KEYS.skip).toBe("status.skip");
  });
});
