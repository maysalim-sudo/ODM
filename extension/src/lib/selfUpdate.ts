import { olderThan } from "./protocol";

/** How often the extension asks ODM whether it should reload itself. */
export const CHECK_MINUTES = 1;
export const ALARM_NAME = "odm-self-update";
/** Storage key: the ODM version this extension last reloaded for, so a stale folder can't loop. */
export const RELOADED_FOR_KEY = "reloadedFor";

export interface PingReply {
  version?: string;
  reload?: boolean;
}

/**
 * Whether to reload from disk. Only an unpacked ("development") extension reads its files from
 * ODM's folder; a store copy updates through its store. A version mismatch reloads once per ODM
 * version; the user's "Update extension" request always does.
 */
export function shouldReload(
  mine: string,
  installType: string | undefined,
  reply: PingReply | null,
  reloadedFor: string | undefined,
): boolean {
  if (installType !== "development" || !reply) return false;
  if (reply.reload) return true;
  return !!reply.version && olderThan(mine, reply.version) && reloadedFor !== reply.version;
}
