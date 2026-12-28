import { shortBytes } from "./home";
import type { Row } from "./model";
import type { Moved, SpaceReport } from "./types";

/** "C:", "C: and F:", "C:, D: and F:". */
function list(names: string[]): string {
  return names.length < 2 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** The banner's two lines, or null while everything fits. The figures are the shortest drive's. */
export function spaceText(r: SpaceReport): { title: string; detail: string } | null {
  const worst = r.drives[0];
  if (!worst) return null;
  const unknown = worst.unknown > 0 ? ` + ${worst.unknown} of unknown size` : "";
  return {
    title: `${list(r.drives.map((d) => d.label))} ${r.drives.length === 1 ? "is" : "are"} too full for the queue.`,
    detail: `${shortBytes(worst.waiting)} waiting${unknown}, ${shortBytes(worst.free)} free.`,
  };
}

export const missingBytes = (r: SpaceReport): number => r.drives.reduce((n, d) => n + d.missing, 0);

/** Closed with ×, the banner stays away until more is missing than at that moment. */
export function bannerVisible(r: SpaceReport, hiddenAt: number | null): boolean {
  return r.drives.length > 0 && (hiddenAt === null || missingBytes(r) > hiddenAt);
}

export function movedText(m: Moved, label: string): string {
  const moved = m.moved === 0 ? "Nothing moved." : `${m.moved} moved.`;
  if (m.stayed === 0) return moved;
  const stayed = m.stayed === 1 ? "has already started and stays" : "have already started and stay";
  return `${moved} ${m.stayed} ${stayed} on ${label}.`;
}

/** What a held download waits for; null when it isn't held. */
export function heldStatus(row: Pick<Row, "id" | "size" | "bytes">, r: SpaceReport): string | null {
  const drive = r.drives.find((d) => d.held.includes(row.id));
  if (!drive || row.size === null) return null;
  return `Waiting for space: needs ${shortBytes(Math.max(0, row.size - row.bytes))} on ${drive.label}`;
}
