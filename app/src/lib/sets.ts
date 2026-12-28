import { queueOrder, shortBytes } from "./home";
import { isActive, type Row } from "./model";
import type { DownloadState, SpaceReport } from "./types";

/** Google Drive and Takeout split a big download into zips named like this; nothing looser counts. */
const PART = /^(.+)-(\d{8}T\d{6}Z)-(\d+)-(\d{3,})\.zip$/i;

/** The set a zip belongs to, and its number in it. */
export function zipPart(filename: string): { set: string; part: number } | null {
  const m = PART.exec(filename);
  return m && { set: `${m[1]}-${m[2]}-${m[3]}`, part: Number(m[4]) };
}

export interface ZipSet {
  /** Also the id of its stand-in row. */
  key: string;
  /** What the user called it: the name without Google's date and numbers. */
  name: string;
  /** Every part in the list, by number. */
  all: Row[];
  /** Those the current tab and type show. */
  shown: Row[];
  done: number;
  failed: number;
  /** Numbers below the highest one that aren't in the list. */
  missing: number[];
  /** Stands in for the set wherever a row is sorted, grouped or drawn. */
  total: Row;
}

const isWaiting = (r: Row) => r.state === "queued" || r.state === "paused";

function stateOf(rows: Row[]): DownloadState {
  const has = (s: DownloadState) => rows.some((r) => r.state === s);
  if (has("failed")) return "failed";
  if (rows.some((r) => isActive(r.state))) return "downloading";
  return has("queued") ? "queued" : has("paused") ? "paused" : "completed";
}

function makeSet(set: string, shown: Row[], all: Row[]): ZipSet {
  const number = (r: Row) => zipPart(r.filename)?.part ?? 0;
  const byNumber = (rows: Row[]) => [...rows].sort((a, b) => number(a) - number(b));
  const parts = byNumber(all);
  const numbers = new Set(parts.map(number));
  const size = parts.some((r) => r.size === null) ? null : parts.reduce((n, r) => n + (r.size ?? 0), 0);
  const bytes = parts.reduce((n, r) => n + r.bytes, 0);
  const speed = parts.reduce((n, r) => n + r.speed_bps, 0);
  // In the queue it stands where its first waiting part does.
  const first = queueOrder(parts)[0] ?? parts[0];
  const key = `set:${set}`;
  const name = set.replace(/-\d{8}T\d{6}Z-\d+$/i, "");
  return {
    key,
    name,
    all: parts,
    shown: byNumber(shown),
    done: parts.filter((r) => r.state === "completed").length,
    failed: parts.filter((r) => r.state === "failed").length,
    missing: Array.from({ length: Math.max(...numbers) }, (_, i) => i + 1).filter((i) => !numbers.has(i)),
    total: {
      ...first,
      id: key,
      filename: name,
      size,
      bytes,
      state: stateOf(parts),
      speed_bps: speed,
      eta_s: size !== null && speed > 0 ? (size - bytes) / speed : null,
      created_at: isWaiting(first) ? first.created_at : Math.max(...parts.map((r) => r.created_at)),
      pause_reason: null,
      error_code: null,
      error_message: null,
      chunks: null,
      segments: null,
      torrent: null,
    },
  };
}

/** `shown` with one stand-in row in place of each set, where its first part was. */
export function collapse(shown: Row[], all: Iterable<Row>): { rows: Row[]; sets: Map<string, ZipSet> } {
  const parts = new Map<string, Row[]>();
  for (const r of all) {
    const set = zipPart(r.filename)?.set;
    if (set) parts.set(set, [...(parts.get(set) ?? []), r]);
  }
  const sets = new Map<string, ZipSet>();
  const rows: Row[] = [];
  for (const r of shown) {
    const name = zipPart(r.filename)?.set;
    const members = name ? parts.get(name) : undefined;
    if (!name || !members || members.length < 2) {
      rows.push(r);
      continue;
    }
    if (sets.has(`set:${name}`)) continue;
    const set = makeSet(name, shown.filter((x) => zipPart(x.filename)?.set === name), members);
    sets.set(set.key, set);
    rows.push(set.total);
  }
  return { rows, sets };
}

/** The ids behind a set's stand-in that wait in the queue, in queue order; a plain id as it is. */
export function waitingIds(id: string, sets: Map<string, ZipSet>): string[] {
  const set = sets.get(id);
  return set ? queueOrder(set.all).map((r) => r.id) : [id];
}

export function expand(ids: string[], sets: Map<string, ZipSet>): string[] {
  return ids.flatMap((id) => waitingIds(id, sets));
}

/** "7 of 23 done, 2 failed · 14.9 GB of 48.2 GB" */
export function setSummary(s: ZipSet): string {
  const done = `${s.done} of ${s.all.length} done${s.failed > 0 ? `, ${s.failed} failed` : ""}`;
  const bytes = shortBytes(s.total.bytes);
  return `${done} · ${s.total.size === null ? bytes : `${bytes} of ${shortBytes(s.total.size)}`}`;
}

/** A gap in the numbers. Google doesn't say how many zips there are, so a missing last one can't show. */
export function missingText(s: ZipSet): string | null {
  const m = s.missing;
  if (m.length === 0) return null;
  if (m.length === 1) return `Part ${m[0]} isn't in the list`;
  if (m.length > 5) return `${m.length} parts aren't in the list`;
  return `Parts ${m.slice(0, -1).join(", ")} and ${m.at(-1)} aren't in the list`;
}

/** Whether a set has something to say under its name. */
export function hasNotes(s: ZipSet, sets: Iterable<ZipSet>, quiet: Set<string>): boolean {
  return canExtract(s) || s.missing.length > 0 || (!quiet.has(s.key) && repeatText(s, sets) !== null);
}

export function canExtract(s: ZipSet): boolean {
  return s.done === s.all.length;
}

const added = (s: ZipSet) => Math.min(...s.all.map((r) => r.created_at));

/** On the newer of two unfinished Google sets: it may hold the same files. Nothing can prove it. */
export function repeatText(s: ZipSet, sets: Iterable<ZipSet>): { other: ZipSet; text: string } | null {
  if (canExtract(s)) return null;
  const other = [...sets].find((o) => o.key !== s.key && !canExtract(o) && added(o) < added(s));
  if (!other) return null;
  const size = other.total.size === null ? "" : `, ${shortBytes(other.total.size)}`;
  return { other, text: `You already have a Google Drive set waiting (${other.all.length} zips${size}). This may be the same files.` };
}

/** What the parts held back for space need together; null when none is. */
export function setHeld(s: ZipSet, r: SpaceReport): string | null {
  const drive = r.drives.find((d) => s.all.some((x) => d.held.includes(x.id)));
  if (!drive) return null;
  const need = s.all.filter((x) => drive.held.includes(x.id)).reduce((n, x) => n + Math.max(0, (x.size ?? 0) - x.bytes), 0);
  return `Waiting for space: needs ${shortBytes(need)} on ${drive.label}`;
}

/** The queue with `block` moved together. A target that has gone changes nothing. */
export function moveBlock(ids: string[], block: string[], to: "top" | { before: string } | { after: string }): string[] {
  const moving = block.filter((id) => ids.includes(id));
  const rest = ids.filter((id) => !moving.includes(id));
  let at = 0;
  if (to !== "top") {
    const i = rest.indexOf("before" in to ? to.before : to.after);
    if (i === -1) return ids;
    at = "before" in to ? i : i + 1;
  }
  return [...rest.slice(0, at), ...moving, ...rest.slice(at)];
}
