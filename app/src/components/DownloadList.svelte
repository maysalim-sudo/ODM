<script lang="ts">
  import { tick } from "svelte";
  import * as api from "../lib/api";
  import { downloads } from "../lib/downloads.svelte";
  import {
    groupRows,
    lineLabel,
    queueOrder,
    remaining,
    remainingLabel,
    sortQueueBySize,
    type GroupKey,
    type RowAction,
  } from "../lib/home";
  import { integration } from "../lib/integration.svelte";
  import { browserConnected, type Row } from "../lib/model";
  import { collapse, expand, moveBlock, waitingIds, type ZipSet } from "../lib/sets";
  import DownloadCard from "./DownloadCard.svelte";
  import Icon from "./Icon.svelte";
  import ProblemCard from "./ProblemCard.svelte";
  import SetCard from "./SetCard.svelte";

  let {
    onaction,
    onremove,
    onbrowser,
  }: {
    onaction: (row: Row, a: RowAction) => void;
    onremove: () => void;
    onbrowser: () => void;
  } = $props();

  const NAMES: Record<GroupKey, string> = { needs: "Needs you", active: "Downloading", next: "Up next", done: "Finished" };

  const status = $derived(downloads.filter.status);
  const flat = $derived(status === "active" || status === "completed" || status === "failed");
  const waiting = $derived(downloads.visible.filter((r) => downloads.waitsForChoice(r.id)).map((r) => r.id));
  const sets = $derived(downloads.collapsed.sets);
  /** Zip sets count as one row here. */
  const rows = $derived(downloads.collapsed.rows);
  const groups = $derived(flat ? [] : groupRows(rows, waiting));
  const shown = $derived(flat ? rows : groups.flatMap((g) => g.rows));
  const parts = (row: Row): Row[] => sets.get(row.id)?.shown ?? [row];
  const order = $derived(shown.flatMap(parts).map((r) => r.id));

  /** The whole queue, whatever the type filter hides: the order is saved for all of it. */
  const all = $derived([...downloads.rows.values()]);
  const queueIds = $derived(queueOrder(all).map((r) => r.id));
  const queue = $derived.by(() => {
    const c = collapse(all, all);
    return { rows: queueOrder(c.rows), sets: c.sets };
  });
  const lines = $derived(new Map(queue.rows.map((r, i) => [r.id, lineLabel(i)])));
  /** Up next as shown, which a type filter can make shorter than the queue. */
  const nextRows = $derived(groups.find((g) => g.key === "next")?.rows ?? []);

  let sizeDir = $state<"asc" | "desc" | null>(null);
  let dragId = $state<string | null>(null);
  let dropAt = $state<number | null>(null);
  let listEl = $state<HTMLDivElement>();

  function movesFor(i: number): RowAction[] {
    const out: RowAction[] = [];
    if (i > 0) out.push("move-top", "move-up");
    if (i < nextRows.length - 1) out.push("move-down");
    return out;
  }

  /** Above or below another row on screen; a set moves, and is passed, as a whole. */
  const above = (row: Row) => ({ before: waitingIds(row.id, sets)[0] });
  const below = (row: Row) => ({ after: waitingIds(row.id, sets).at(-1) ?? row.id });
  const at = (id: string) => listEl?.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"], [data-set="${CSS.escape(id)}"]`);

  async function move(id: string, to: Parameters<typeof moveBlock>[2], refocus = false) {
    sizeDir = null;
    await downloads.reorder(moveBlock(queueIds, waitingIds(id, sets), to));
    if (refocus) {
      await tick();
      at(id)?.focus();
    }
  }

  /** Whether `a` was one of the moves in Up next. */
  function moved(row: Row, a: RowAction, i: number): boolean {
    if (a === "move-top") void move(row.id, "top");
    else if (a === "move-up") void move(row.id, above(nextRows[i - 1]), true);
    else if (a === "move-down") void move(row.id, below(nextRows[i + 1]), true);
    else return false;
    return true;
  }

  function sortBySize() {
    const dir = sizeDir === "asc" ? "desc" : "asc";
    const sorted = expand(sortQueueBySize(queue.rows, dir), queue.sets);
    // The waiting parts of a set that is already running keep going first.
    const rest = queueIds.filter((id) => !sorted.includes(id));
    void downloads.reorder([...rest, ...sorted]).then(() => (sizeDir = dir));
  }

  /** The gap the pointer is nearest to: 0 is above the first row, length is below the last. */
  function gapAt(y: number): number {
    const cards = nextRows.map((r) => at(r.id));
    const i = cards.findIndex((c) => {
      const b = c?.getBoundingClientRect();
      return b !== undefined && y < b.top + b.height / 2;
    });
    return i === -1 ? nextRows.length : i;
  }

  function startDrag(e: PointerEvent, id: string) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    dragId = id;
    dropAt = gapAt(e.clientY);
    const moved = (ev: PointerEvent) => (dropAt = gapAt(ev.clientY));
    const finish = (commit: boolean) => {
      window.removeEventListener("pointermove", moved);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key);
      const gap = dropAt;
      dragId = null;
      dropAt = null;
      if (!commit || gap === null) return;
      const from = nextRows.findIndex((r) => r.id === id);
      if (from === -1 || gap === from || gap === from + 1) return;
      void move(id, gap < nextRows.length ? above(nextRows[gap]) : below(nextRows[gap - 1]));
    };
    const up = () => finish(true);
    const key = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.stopPropagation();
        finish(false);
      }
    };
    window.addEventListener("pointermove", moved);
    window.addEventListener("pointerup", up);
    window.addEventListener("keydown", key, true);
  }

  async function pickTorrent() {
    const path = await api.pickTorrentFile().catch(() => null);
    if (path) await downloads.run(() => api.addTorrent({ kind: "file", path }));
  }

  function removeRows(rows: Row[]) {
    downloads.selected = new Set(rows.flatMap(parts).map((r) => r.id));
    onremove();
  }
</script>

{#snippet card(row: Row)}
  {@const set = sets.get(row.id)}
  {#if set}
    <SetCard {set} onremove={() => removeRows([row])} onselect={(mode) => downloads.selectMany(set.shown.map((r) => r.id), mode, order)} />
    {@render opened(set)}
  {:else if status === "failed"}
    {@render problem(row)}
  {:else}
    {@render file(row)}
  {/if}
{/snippet}

{#snippet file(row: Row)}
  <DownloadCard
    {row}
    onaction={(a) => onaction(row, a)}
    onselect={(mode) => downloads.select(row.id, mode, order)}
  />
{/snippet}

{#snippet problem(row: Row)}
  <ProblemCard {row} onaction={(a) => onaction(row, a)} onselect={(mode) => downloads.select(row.id, mode, order)} />
{/snippet}

<!-- The zips of an open set, under its card. -->
{#snippet opened(set: ZipSet)}
  {#if downloads.openSets.has(set.key)}
    <li class="opened">
      <ul aria-label={`The zips of ${set.name}`}>
        {#each set.shown as p (p.id)}{#if status === "failed"}{@render problem(p)}{:else}{@render file(p)}{/if}{/each}
      </ul>
    </li>
  {/if}
{/snippet}

{#snippet queued(row: Row, i: number)}
  {@const set = sets.get(row.id)}
  {@const dropEdge = dropAt === i ? "top" : dropAt === i + 1 && i === nextRows.length - 1 ? "bottom" : null}
  {#if set}
    <SetCard
      {set}
      line={lines.get(row.id)}
      moves={movesFor(i)}
      grip={(e) => startDrag(e, row.id)}
      dragging={dragId === row.id}
      {dropEdge}
      onmove={(a) => moved(row, a, i)}
      onremove={() => removeRows([row])}
      onselect={(mode) => downloads.selectMany(set.shown.map((r) => r.id), mode, order)}
    />
    {@render opened(set)}
  {:else}
    <DownloadCard
      {row}
      line={lines.get(row.id)}
      moves={movesFor(i)}
      grip={(e) => startDrag(e, row.id)}
      dragging={dragId === row.id}
      {dropEdge}
      onaction={(a) => moved(row, a, i) || onaction(row, a)}
      onselect={(mode) => downloads.select(row.id, mode, order)}
    />
  {/if}
{/snippet}

<div class="list" bind:this={listEl}>
  {#if downloads.loaded && downloads.rows.size === 0}
    <div class="first">
      <h1>Paste a link to start</h1>
      <p>ODM reads the link, shows you what it found and saves it to your download folder.</p>
      <div class="ways">
        <section>
          <span class="tile" aria-hidden="true"><Icon name="download" /></span>
          <h3>Any file</h3>
          <p>Paste a link above, or press Ctrl V anywhere in ODM.</p>
        </section>
        <section>
          <span class="tile" aria-hidden="true"><Icon name="globe" /></span>
          <h3>From your browser</h3>
          <p>Downloads and videos come here on their own.</p>
          {#if !browserConnected(integration.status)}<button class="next" onclick={onbrowser}>Connect browser</button>{/if}
        </section>
        <section>
          <span class="tile" aria-hidden="true"><Icon name="magnet" /></span>
          <h3>Torrents</h3>
          <p>Paste a magnet link, or drop a .torrent file on this window.</p>
          <button class="next" onclick={pickTorrent}>Choose a .torrent file</button>
        </section>
      </div>
    </div>
  {:else if shown.length === 0}
    <p class="empty">Nothing here right now.</p>
  {:else if flat}
    <ul>
      {#each shown as row (row.id)}
        {@render card(row)}
      {/each}
    </ul>
  {:else}
    {#each groups as g (g.key)}
      {@const left = g.key === "active" || g.key === "next" ? remainingLabel(remaining(g.rows)) : null}
      <section aria-label={NAMES[g.key]}>
        <h2>
          <span>{NAMES[g.key]}</span>
          <span class="n">{g.rows.flatMap(parts).length}</span>
          {#if left}<span class="n">· {left}</span>{/if}
          {#if g.key === "active"}
            <button class="link" onclick={() => downloads.run(api.pauseAll)}>Pause all</button>
          {:else if g.key === "next" && g.rows.length > 1}
            <button class="link" onclick={sortBySize}>
              Sort by size{sizeDir === "asc" ? " ↑" : sizeDir === "desc" ? " ↓" : ""}
            </button>
          {:else if g.key === "done"}
            <button class="link" onclick={() => removeRows(g.rows)}>Clear</button>
          {/if}
        </h2>
        <ul>
          {#each g.rows as row, i (row.id)}
            {#if g.key === "next"}{@render queued(row, i)}{:else}{@render card(row)}{/if}
          {/each}
        </ul>
      </section>
    {/each}
  {/if}
</div>

<style>
  .opened {
    list-style: none;
  }
  .opened ul {
    margin-left: 34px;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 20px 12px;
  }
  .empty {
    margin: 80px auto;
    color: var(--muted);
    text-align: center;
  }
  .first {
    max-width: 924px;
    margin: 64px auto 0;
    text-align: center;
  }
  h1 {
    margin: 0;
    font-size: 28px;
    font-weight: 700;
  }
  .first > p {
    margin: 8px 0 24px;
    color: var(--muted);
    font-size: 14px;
  }
  .ways {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 12px;
    text-align: left;
  }
  .ways section {
    padding: 18px;
    border-radius: var(--radius-xl);
    background: var(--surface);
  }
  .tile {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--accent);
  }
  h3 {
    margin: 10px 0 4px;
    font-size: 15px;
    font-weight: 600;
  }
  .ways p {
    margin: 0;
    color: var(--muted);
  }
  .next {
    margin-top: 8px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: var(--accent);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0;
    padding: 0;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 12px 2px 8px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  section:first-child h2 {
    margin-top: 4px;
  }
  .n {
    font-weight: 400;
  }
  .link {
    margin-left: auto;
    padding: 0 2px;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
    font-size: 12px;
  }
</style>
