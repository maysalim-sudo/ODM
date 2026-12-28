import { describe, expect, it } from "vitest";
import { shouldReload } from "./selfUpdate";

describe("shouldReload", () => {
  it("reloads an unpacked extension older than ODM", () => {
    expect(shouldReload("0.5.0", "development", { version: "0.5.1" }, undefined)).toBe(true);
  });
  it("reloads only once per ODM version, so a stale folder can't loop", () => {
    expect(shouldReload("0.5.0", "development", { version: "0.5.1" }, "0.5.1")).toBe(false);
  });
  it("leaves a current extension alone", () => {
    expect(shouldReload("0.5.1", "development", { version: "0.5.1" }, undefined)).toBe(false);
  });
  it("never reloads a store install", () => {
    expect(shouldReload("0.5.0", "normal", { version: "0.5.1", reload: true }, undefined)).toBe(false);
  });
  it("follows the user's request even when versions match", () => {
    expect(shouldReload("0.5.1", "development", { version: "0.5.1", reload: true }, "0.5.1")).toBe(true);
  });
  it("does nothing without a reply", () => {
    expect(shouldReload("0.5.0", "development", null, undefined)).toBe(false);
  });
});
