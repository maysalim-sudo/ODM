import { describe, expect, it } from "vitest";
import { groupRows, sortQueueBySize } from "./home";
import { toRow, visible, type Row } from "./model";
import { canExtract, collapse, expand, missingText, moveBlock, repeatText, setHeld, setSummary, zipPart, type ZipSet } from "./sets";
import type { Download, DownloadState } from "./types";

const GB = 1024 ** 3;
const DRIVE = "drive-download-20261228T135938Z-1";

let n = 0;
function row(filename: string, state: DownloadState, patch: Partial<Download> = {}, live: Partial<Row> = {}): Row {
  n += 1;
  const size = patch.size === undefined ? 2 * GB : patch.size;
  const d = {
    id: `${filename}#${n}`,
    url: "https://e.com/a",
    filename,
    save_dir: "D:/Zips",
    size,
    bytes: state === "completed" ? (size ?? 0) : 0,
    mime: null,
    category: "compressed",
    state,
    error_code: null,
    error_message: null,
    max_connections: 8,
    kind: "file",
    page_url: null,
    page_title: null,
    created_at: n,
    priority: 0,
    started_at: null,
    finished_at: null,
    pause_reason: null,
    speed_limit_kbps: null,
    ...patch,
  } as Download;
  return { ...toRow(d), ...live };
}
const part = (i: number, state: DownloadState, patch: Partial<Download> = {}, live: Partial<Row> = {}, set = DRIVE) =>
  row(`${set}-${String(i).padStart(3, "0")}.zip`, state, patch, live);
/** `done` finished parts, then `active` running, the rest queued. */
const zips = (count: number, done: number, active = 0, set = DRIVE) =>
  Array.from({ length: count }, (_, i) =>
    i < done
      ? part(i + 1, "completed", {}, {}, set)
      : i < done + active
        ? part(i + 1, "downloading", { bytes: GB }, { bytes: GB, speed_bps: 4 * 1024 ** 2 }, set)
        : part(i + 1, "queued", {}, {}, set),
  );
const only = (rows: Row[], all = rows): ZipSet => {
  const { sets } = collapse(rows, all);
  expect(sets.size).toBe(1);
  return [...sets.values()][0];
};

describe("zipPart", () => {
  it("reads Google's names", () => {
    expect(zipPart("drive-download-20261228T135938Z-1-007.zip")).toEqual({ set: DRIVE, part: 7 });
    expect(zipPart("photos 02-20261228T142109Z-1-017.ZIP")).toEqual({ set: "photos 02-20261228T142109Z-1", part: 17 });
  });
  it("leaves look-alikes alone", () => {
    for (const name of [
      "photo-001.zip",
      "drive-download-20261228T135938Z-1-007 (1).zip",
      "drive-download-20261228T135938Z-1-07.zip",
      "drive-download-20261228T135938Z-1-007.rar",
      "-20261228T135938Z-1-007.zip",
    ])
      expect(zipPart(name), name).toBeNull();
  });
});

describe("collapse", () => {
  it("puts one row in place of a set, with its totals", () => {
    const rows = [row("a.iso", "queued"), ...zips(23, 7, 1)];
    const { rows: out, sets } = collapse(rows, rows);
    expect(out).toHaveLength(2);
    const set = only(rows);
    expect(sets.get(out[1].id)).toEqual(set);
    expect(set.name).toBe("drive-download");
    expect(set.total).toMatchObject({ size: 46 * GB, bytes: 15 * GB, speed_bps: 4 * 1024 ** 2, state: "downloading" });
    expect(set.total.eta_s).toBe((31 * GB) / (4 * 1024 ** 2));
    expect(setSummary(set)).toBe("7 of 23 done · 15.0 GB of 46.0 GB");
  });

  it("leaves a lone part as it is", () => {
    const rows = [part(1, "queued")];
    expect(collapse(rows, rows).rows).toEqual(rows);
  });

  it("keeps parts in different folders together", () => {
    const rows = [part(1, "completed", { save_dir: "C:/a" }), part(2, "queued", { save_dir: "F:/b" })];
    expect(only(rows).all).toHaveLength(2);
  });

  it("counts the whole set while a filter shows some of it", () => {
    const all = zips(23, 7);
    const set = only(all.filter((r) => r.state === "completed").slice(0, 2), all);
    expect(set.shown).toHaveLength(2);
    expect(setSummary(set)).toMatch(/^7 of 23 done/);
  });

  it("has no total size while one part has none", () => {
    const set = only([part(1, "completed"), part(2, "queued", { size: null })]);
    expect(set.total.size).toBeNull();
    expect(setSummary(set)).toBe("1 of 2 done · 2.0 GB");
  });

  it("shows its parts by number", () => {
    const set = only([part(3, "queued"), part(1, "queued"), part(2, "queued")]);
    expect(set.shown.map((r) => zipPart(r.filename)?.part)).toEqual([1, 2, 3]);
  });

  it("says when parts failed", () => {
    expect(setSummary(only([part(1, "completed"), part(2, "failed"), part(3, "failed")]))).toBe("1 of 3 done, 2 failed · 2.0 GB of 6.0 GB");
  });
});

describe("a set in the existing views", () => {
  const group = (rows: Row[]) => groupRows(collapse(rows, rows).rows).map((g) => g.key);
  it("sits in one group", () => {
    expect(group([part(1, "failed"), part(2, "downloading"), part(3, "queued")])).toEqual(["needs"]);
    expect(group([part(1, "completed"), part(2, "downloading"), part(3, "queued")])).toEqual(["active"]);
    expect(group([part(1, "completed"), part(2, "queued")])).toEqual(["next"]);
    expect(group([part(1, "completed"), part(2, "paused")])).toEqual(["next"]);
    expect(group([part(1, "completed"), part(2, "completed")])).toEqual(["done"]);
  });

  it("waits at the place of its first waiting part", () => {
    const [a, b, c] = [part(1, "queued", { priority: 1 }), row("x.iso", "queued", { priority: 5 }), part(2, "queued", { priority: 9 })];
    const next = groupRows(collapse([a, b, c], [a, b, c]).rows)[0].rows;
    expect(next.map((r) => r.id.startsWith("set:"))).toEqual([true, false]);
  });

  it("sorts by its totals", () => {
    const rows = [row("big.iso", "queued", { size: 5 * GB }), ...zips(3, 0), row("huge.iso", "queued", { size: 7 * GB })];
    const out = collapse(rows, rows);
    const sorted = visible(new Map(out.rows.map((r) => [r.id, r])), { status: "all", category: null }, "size", "asc");
    expect(sorted.map((r) => r.filename)).toEqual(["big.iso", "drive-download", "huge.iso"]);
  });

  it("turns back into its waiting parts to save a queue order", () => {
    const rows = [part(1, "completed"), part(2, "queued"), part(3, "queued"), row("a.iso", "queued", { size: GB })];
    const out = collapse(rows, rows);
    const waiting = out.rows.filter((r) => r.state === "queued");
    expect(expand(sortQueueBySize(waiting, "asc"), out.sets)).toEqual([rows[3].id, rows[1].id, rows[2].id]);
  });
});

describe("missingText", () => {
  const set = (...parts: number[]) => only(parts.map((i) => part(i, "completed")));
  it("names the gaps", () => {
    expect(missingText(set(1, 2, 3))).toBeNull();
    expect(missingText(set(1, 2, 4))).toBe("Part 3 isn't in the list");
    expect(missingText(set(1, 2, 4, 6))).toBe("Parts 3 and 5 aren't in the list");
    expect(missingText(set(1, 3, 5, 7))).toBe("Parts 2, 4 and 6 aren't in the list");
    expect(missingText(set(1, 9))).toBe("7 parts aren't in the list");
  });
});

describe("repeatText", () => {
  const second = "photos 02-20261228T142109Z-1";
  it("warns on the newer set while the older one isn't finished", () => {
    const old = zips(23, 7);
    const fresh = zips(17, 0, 0, second);
    const sets = [...collapse([...old, ...fresh], [...old, ...fresh]).sets.values()];
    const [a, b] = [sets.find((s) => s.name === "drive-download")!, sets.find((s) => s.name === "photos 02")!];
    expect(repeatText(b, sets)).toEqual({ other: a, text: "You already have a Google Drive set waiting (23 zips, 46.0 GB). This may be the same files." });
    expect(repeatText(a, sets)).toBeNull();
  });
  it("says nothing once the older set is finished", () => {
    const rows = [...zips(3, 3), ...zips(3, 0, 0, second)];
    const sets = [...collapse(rows, rows).sets.values()];
    expect(sets.map((s) => repeatText(s, sets))).toEqual([null, null]);
  });
});

describe("canExtract", () => {
  it("needs every part finished", () => {
    expect(canExtract(only(zips(3, 3)))).toBe(true);
    expect(canExtract(only(zips(3, 2)))).toBe(false);
  });
});

describe("setHeld", () => {
  it("adds up what the held parts need", () => {
    const rows = zips(3, 1);
    const report = { held: [rows[1].id, rows[2].id], drives: [{ key: "c:", label: "C:", waiting: 0, free: 0, missing: 0, unknown: 0, held: [rows[1].id, rows[2].id] }] };
    expect(setHeld(only(rows), report)).toBe("Waiting for space: needs 4.0 GB on C:");
    expect(setHeld(only(rows), { held: [], drives: [] })).toBeNull();
  });
});

describe("moveBlock", () => {
  const ids = ["a", "b", "c", "d", "e"];
  it("moves several together, in their own order", () => {
    expect(moveBlock(ids, ["b", "d"], "top")).toEqual(["b", "d", "a", "c", "e"]);
    expect(moveBlock(ids, ["b", "d"], { before: "e" })).toEqual(["a", "c", "b", "d", "e"]);
    expect(moveBlock(ids, ["b", "d"], { after: "e" })).toEqual(["a", "c", "e", "b", "d"]);
    expect(moveBlock(ids, ["d"], { before: "b" })).toEqual(["a", "d", "b", "c", "e"]);
  });
  it("leaves the list alone when the target has gone", () => {
    expect(moveBlock(ids, ["b"], { before: "z" })).toEqual(ids);
    expect(moveBlock(ids, ["z"], "top")).toEqual(ids);
  });
});
