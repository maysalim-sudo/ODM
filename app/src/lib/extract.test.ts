import { describe, expect, it } from "vitest";
import { deleteQuestion, doneText, noSpaceText, percent, withoutText } from "./extract";
import type { ZipSet } from "./sets";

const GB = 1024 ** 3;
const set = (missing: number[] = []) => ({ all: Array(23).fill(null), missing, total: { size: 48.2 * GB } }) as unknown as ZipSet;

describe("extracting, in words", () => {
  it("shows progress", () => {
    expect(percent(0, 0)).toBe(0);
    expect(percent(38, 100)).toBe(38);
    expect(percent(999, 1000)).toBe(99);
    expect(percent(5, 5)).toBe(100);
  });
  it("counts the files", () => {
    expect(doneText(440, 0)).toBe("440 files extracted.");
    expect(doneText(1, 0)).toBe("1 file extracted.");
    expect(doneText(440, 2)).toBe("440 files extracted. 2 links were skipped.");
    expect(doneText(440, 1)).toBe("440 files extracted. 1 link was skipped.");
  });
  it("says how much space is needed", () => {
    expect(noSpaceText(48.5 * GB, 12 * GB)).toBe("Not enough space: 48.5 GB needed, 12.0 GB free.");
  });
  it("asks before going on without a part", () => {
    expect(withoutText(set([5]))).toBe("Part 5 isn't in the list. Extract without it?");
    expect(withoutText(set([5, 9]))).toBe("Parts 5 and 9 aren't in the list. Extract without them?");
  });
  it("asks before deleting", () => {
    expect(deleteQuestion(set())).toBe("Delete the 23 zips (48.2 GB)? The extracted files stay.");
  });
});
