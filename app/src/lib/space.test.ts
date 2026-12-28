import { describe, expect, it } from "vitest";
import { bannerVisible, heldStatus, movedText, spaceText } from "./space";
import type { Shortage, SpaceReport } from "./types";

const GB = 1024 ** 3;

const drive = (over: Partial<Shortage> = {}): Shortage => ({
  key: "c:",
  label: "C:",
  waiting: 34 * GB,
  free: 2.6 * GB,
  missing: 31.9 * GB,
  unknown: 0,
  held: ["a"],
  ...over,
});
const report = (...drives: Shortage[]): SpaceReport => ({ drives, held: drives.flatMap((d) => d.held) });

describe("spaceText", () => {
  it("says which drive is too full, and by how much", () => {
    expect(spaceText(report(drive()))).toEqual({
      title: "C: is too full for the queue.",
      detail: "34.0 GB waiting, 2.6 GB free.",
    });
  });

  it("names every drive and details the shortest", () => {
    const r = report(drive(), drive({ key: "f:", label: "F:", waiting: GB, held: ["b"] }));
    expect(spaceText(r)).toEqual({ title: "C: and F: are too full for the queue.", detail: "34.0 GB waiting, 2.6 GB free." });
    const three = report(drive(), drive({ label: "D:" }), drive({ label: "F:" }));
    expect(spaceText(three)?.title).toBe("C:, D: and F: are too full for the queue.");
  });

  it("counts what has no size", () => {
    expect(spaceText(report(drive({ unknown: 2 })))?.detail).toBe("34.0 GB waiting + 2 of unknown size, 2.6 GB free.");
  });

  it("says nothing while everything fits", () => {
    expect(spaceText(report())).toBeNull();
  });
});

describe("bannerVisible", () => {
  it("stays hidden until more is missing than when it was closed", () => {
    const r = report(drive({ missing: 5 * GB }));
    expect(bannerVisible(r, null)).toBe(true);
    expect(bannerVisible(r, 5 * GB)).toBe(false);
    expect(bannerVisible(r, 6 * GB)).toBe(false);
    expect(bannerVisible(r, 5 * GB - 1)).toBe(true);
    expect(bannerVisible(report(), null)).toBe(false);
  });
});

describe("movedText", () => {
  it("says what moved and what stayed", () => {
    expect(movedText({ moved: 16, stayed: 1 }, "C:")).toBe("16 moved. 1 has already started and stays on C:.");
    expect(movedText({ moved: 1, stayed: 2 }, "C:")).toBe("1 moved. 2 have already started and stay on C:.");
    expect(movedText({ moved: 16, stayed: 0 }, "C:")).toBe("16 moved.");
    expect(movedText({ moved: 0, stayed: 1 }, "C:")).toBe("Nothing moved. 1 has already started and stays on C:.");
  });
});

describe("heldStatus", () => {
  const r = report(drive(), drive({ key: "f:", label: "F:", held: ["b"] }));
  it("names what a held download needs, and on which drive", () => {
    expect(heldStatus({ id: "a", size: 2 * GB, bytes: 0 }, r)).toBe("Waiting for space: needs 2.0 GB on C:");
    expect(heldStatus({ id: "b", size: 2 * GB, bytes: GB }, r)).toBe("Waiting for space: needs 1.0 GB on F:");
    expect(heldStatus({ id: "x", size: 2 * GB, bytes: 0 }, r)).toBeNull();
  });
});
