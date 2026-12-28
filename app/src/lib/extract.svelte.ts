import * as api from "./api";
import { downloads } from "./downloads.svelte";
import { doneText, noSpaceText, percent } from "./extract";
import type { ZipSet } from "./sets";

/** Where a set's extraction stands. A set without one just offers Extract. */
export type Extraction =
  | { phase: "ask" }
  | { phase: "no-space"; text: string }
  | { phase: "running"; pct: number }
  | { phase: "done"; text: string }
  /** "Delete the zips?"; `text` is what "Keep" goes back to. */
  | { phase: "delete"; text: string }
  | { phase: "error"; text: string };

class ExtractStore {
  state = $state<Record<string, Extraction>>({});
  private started = false;

  async init(): Promise<void> {
    if (this.started) return;
    this.started = true;
    await api.onEvent((ev) => {
      if (ev.type === "extract_progress") this.set(ev.key, { phase: "running", pct: percent(ev.done, ev.total) });
      if (ev.type !== "extract_done") return;
      if (ev.folder !== null) this.set(ev.key, { phase: "done", text: doneText(ev.files, ev.links_skipped) });
      else if (ev.error !== null) this.set(ev.key, { phase: "error", text: ev.error });
      else this.clear(ev.key);
    });
  }

  private set(key: string, e: Extraction): void {
    this.state = { ...this.state, [key]: e };
  }

  clear(key: string): void {
    const { [key]: _, ...rest } = this.state;
    this.state = rest;
  }

  /** `sure`: go on although parts are missing from the list. */
  async start(s: ZipSet, sure = false, parent: string | null = null): Promise<void> {
    if (s.missing.length > 0 && !sure) return this.set(s.key, { phase: "ask" });
    this.set(s.key, { phase: "running", pct: 0 });
    try {
      const r = await api.extractStart(s.key, s.all.map((x) => x.id), parent);
      if (r.status === "no_space") this.set(s.key, { phase: "no-space", text: noSpaceText(r.needed, r.free) });
    } catch (e) {
      this.set(s.key, { phase: "error", text: api.errorText(e) });
    }
  }

  async elsewhere(s: ZipSet): Promise<void> {
    const dir = await api.pickFolder(null).catch(() => null);
    if (dir) await this.start(s, true, dir);
  }

  cancel(): void {
    void api.extractCancel().catch(() => {});
  }

  askDelete(key: string, text: string): void {
    this.set(key, { phase: "delete", text });
  }

  keepZips(key: string, text: string): void {
    this.set(key, { phase: "done", text });
  }

  /** The zips only: files and list entries. */
  async deleteZips(s: ZipSet): Promise<void> {
    if (await downloads.run(() => api.remove(s.all.map((x) => x.id), true))) this.clear(s.key);
  }
}

export const extraction = new ExtractStore();
