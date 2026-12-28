import { shortBytes } from "./home";
import { missingText, type ZipSet } from "./sets";

/** 100 only once everything is written. */
export function percent(done: number, total: number): number {
  return total > 0 ? Math.floor((done / total) * 100) : 0;
}

export function doneText(files: number, links: number): string {
  const text = `${files} ${files === 1 ? "file" : "files"} extracted.`;
  return links === 0 ? text : `${text} ${links} ${links === 1 ? "link was" : "links were"} skipped.`;
}

export function noSpaceText(needed: number, free: number): string {
  return `Not enough space: ${shortBytes(needed)} needed, ${shortBytes(free)} free.`;
}

export function withoutText(s: ZipSet): string {
  return `${missingText(s)}. Extract without ${s.missing.length === 1 ? "it" : "them"}?`;
}

export function deleteQuestion(s: ZipSet): string {
  return `Delete the ${s.all.length} zips (${shortBytes(s.total.size ?? 0)})? The extracted files stay.`;
}
