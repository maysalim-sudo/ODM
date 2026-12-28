import * as api from "./api";
import type { Row } from "./model";
import { bannerVisible, heldStatus, missingBytes, movedText } from "./space";
import type { SpaceReport } from "./types";

/** The queue against the free space on its drives: the banner and the held rows share this. */
class SpaceStore {
  report = $state<SpaceReport>({ drives: [], held: [] });
  /** How much was missing when the banner was closed with ×. */
  private hiddenAt = $state<number | null>(null);
  /** What "Save on another drive" did, until the banner is closed. */
  note = $state<string | null>(null);
  error = $state<string | null>(null);
  moving = $state(false);
  visible = $derived(bannerVisible(this.report, this.hiddenAt));

  private started = false;

  async init(): Promise<void> {
    if (this.started) return;
    this.started = true;
    await api.onEvent((ev) => {
      if (ev.type === "space") this.set(ev.report);
      // Events were missed; this one may be among them.
      if (ev.type === "resync") void this.refresh();
    });
    await this.refresh();
  }

  private async refresh(): Promise<void> {
    try {
      this.set(await api.spaceStatus());
    } catch {
      // Held rows then just say "Queued".
    }
  }

  private set(r: SpaceReport): void {
    this.report = r;
    if (r.drives.length === 0) this.hiddenAt = null;
  }

  wait(row: Row): string | null {
    return row.state === "queued" ? heldStatus(row, this.report) : null;
  }

  hide(): void {
    this.hiddenAt = missingBytes(this.report);
    this.note = null;
    this.error = null;
  }

  /** "Save on another drive", for the drive the banner is about. */
  async move(): Promise<void> {
    const drive = this.report.drives[0];
    if (!drive || this.moving) return;
    const dir = await api.pickFolder(null).catch(() => null);
    if (!dir) return;
    this.moving = true;
    this.note = null;
    this.error = null;
    try {
      this.note = movedText(await api.moveWaiting(drive.key, dir), drive.label);
    } catch (e) {
      this.error = api.errorText(e);
    }
    this.moving = false;
  }
}

export const space = new SpaceStore();
