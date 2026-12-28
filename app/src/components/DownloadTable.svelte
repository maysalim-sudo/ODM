<script lang="ts">
  import { downloads } from "../lib/downloads.svelte";
  import { formatBytes, formatDate, formatEta, formatSpeed } from "../lib/format";
  import { progressPct, rowStatus, type Row, type SortKey } from "../lib/model";
  import { queueSchedule } from "../lib/queueSchedule.svelte";
  import { hasNotes, setHeld, setSummary, type ZipSet } from "../lib/sets";
  import { space } from "../lib/space.svelte";
  import Icon from "./Icon.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import SetNotes from "./SetNotes.svelte";

  let { onopen }: { onopen: (id: string) => void } = $props();

  const columns: { key: SortKey | null; label: string; cls: string }[] = [
    { key: "filename", label: "Name", cls: "name" },
    { key: "size", label: "Size", cls: "num" },
    { key: "progress", label: "Progress", cls: "progress" },
    { key: "speed_bps", label: "Speed", cls: "num c-speed" },
    { key: null, label: "Time left", cls: "num c-eta" },
    { key: "state", label: "Status", cls: "status" },
    { key: "created_at", label: "Added", cls: "num added c-added" },
  ];

  const mode = (e: MouseEvent) => (e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "one");
  const sets = $derived(downloads.collapsed.sets);
  /** Every download in the order on screen, those of closed sets included. */
  const order = $derived(downloads.collapsed.rows.flatMap((r) => sets.get(r.id)?.shown.map((p) => p.id) ?? [r.id]));

  function click(e: MouseEvent, id: string) {
    downloads.select(id, mode(e), order);
  }

  function clickSet(e: MouseEvent, set: ZipSet) {
    downloads.selectMany(set.shown.map((r) => r.id), mode(e), order);
  }

  function keySet(e: KeyboardEvent, set: ZipSet) {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter") downloads.toggleSet(set.key);
    else if (e.key === "ArrowRight") downloads.toggleSet(set.key, true);
    else if (e.key === "ArrowLeft") downloads.toggleSet(set.key, false);
    else if (e.key === " ") {
      e.preventDefault();
      downloads.selectMany(set.shown.map((r) => r.id), "toggle", order);
    }
  }

  /** The column is narrow; the full sentence is its tooltip. */
  const NEEDS_SPACE = "Needs space";

  /** "Status" of a whole set: what holds it back, else how far it is. */
  function setStatus(set: ZipSet): string {
    if (set.total.state === "queued" && setHeld(set, space.report)) return NEEDS_SPACE;
    if (set.total.state === "queued" && queueSchedule.wait) return queueSchedule.wait;
    return set.failed > 0 ? `${set.failed} failed` : `${set.done} of ${set.all.length} done`;
  }

  function key(e: KeyboardEvent, id: string) {
    if (e.key === "Enter") onopen(id);
    if (e.key === " ") {
      e.preventDefault();
      downloads.select(id, "toggle");
    }
  }
</script>

{#snippet line(row: Row, part: boolean)}
  {@const pct = row.segments || row.size ? progressPct(row) : null}
  <tr
    class:selected={downloads.selected.has(row.id)}
    class:part
    data-row={row.id}
    tabindex="0"
    aria-selected={downloads.selected.has(row.id)}
    onclick={(e) => click(e, row.id)}
    ondblclick={() => onopen(row.id)}
    onkeydown={(e) => key(e, row.id)}
  >
    <td class="name" title={row.filename}>{row.filename}</td>
    <td class="num">{row.size === null ? "Unknown" : formatBytes(row.size)}</td>
    <td class="progress">
      <div class="progress-cell">
        <ProgressBar value={pct} state={row.state} />
        <span>{pct === null ? formatBytes(row.bytes) : `${pct.toFixed(pct < 100 ? 1 : 0)}%`}</span>
      </div>
    </td>
    <td class="num c-speed">{row.state === "downloading" ? formatSpeed(row.speed_bps) : "—"}</td>
    <td class="num c-eta">{row.state === "downloading" ? formatEta(row.eta_s) : "—"}</td>
    <td class="status" class:bad={row.state === "failed"} title={row.error_message ?? rowStatus(row, downloads.confirms.includes(row.id), space.wait(row) ?? queueSchedule.wait)}>
      {space.wait(row) ? NEEDS_SPACE : rowStatus(row, downloads.confirms.includes(row.id), queueSchedule.wait)}
    </td>
    <td class="num added c-added">{formatDate(row.created_at)}</td>
  </tr>
{/snippet}

{#snippet setRow(set: ZipSet)}
  {@const row = set.total}
  {@const pct = row.size ? progressPct(row) : null}
  {@const open = downloads.openSets.has(set.key)}
  {@const picked = set.shown.every((r) => downloads.selected.has(r.id))}
  <tr
    class="set"
    class:selected={picked}
    data-set={set.key}
    tabindex="0"
    aria-selected={picked}
    aria-expanded={open}
    onclick={(e) => clickSet(e, set)}
    ondblclick={() => downloads.toggleSet(set.key)}
    onkeydown={(e) => keySet(e, set)}
  >
    <td class="name" title={`${set.name}: ${setSummary(set)}`}>
      <button
        class="arrow"
        class:open
        aria-label={`${open ? "Hide" : "Show"} the ${set.shown.length} zips of ${set.name}`}
        aria-expanded={open}
        onclick={(e) => {
          e.stopPropagation();
          downloads.toggleSet(set.key);
        }}
        ondblclick={(e) => e.stopPropagation()}
      >
        <Icon name="chevron" size={14} />
      </button>
      {set.name}
      <span class="count">{set.all.length} zips</span>
    </td>
    <td class="num">{row.size === null ? "Unknown" : formatBytes(row.size)}</td>
    <td class="progress">
      <div class="progress-cell">
        <ProgressBar value={pct} state={row.state} />
        <span>{pct === null ? formatBytes(row.bytes) : `${pct.toFixed(pct < 100 ? 1 : 0)}%`}</span>
      </div>
    </td>
    <td class="num c-speed">{row.state === "downloading" ? formatSpeed(row.speed_bps) : "—"}</td>
    <td class="num c-eta">{row.state === "downloading" ? formatEta(row.eta_s) : "—"}</td>
    <td class="status" class:bad={set.failed > 0} title={setHeld(set, space.report) ?? setStatus(set)}>{setStatus(set)}</td>
    <td class="num added c-added">{formatDate(row.created_at)}</td>
  </tr>
{/snippet}

<div class="wrap">
  {#if downloads.visible.length === 0}
    <p class="empty">
      {downloads.rows.size === 0 ? "No downloads yet. Paste a link to start one." : "Nothing matches this filter."}
    </p>
  {:else}
    <table role="grid">
      <thead>
        <tr>
          {#each columns as c (c.label)}
            <th class={c.cls} aria-sort={c.key === downloads.sortKey ? (downloads.sortDir === "asc" ? "ascending" : "descending") : undefined}>
              {#if c.key}
                {@const k = c.key}
                <button onclick={() => downloads.toggleSort(k)}>
                  {c.label}{downloads.sortKey === k ? (downloads.sortDir === "asc" ? " ↑" : " ↓") : ""}
                </button>
              {:else}
                {c.label}
              {/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each downloads.collapsed.rows as row (row.id)}
          {@const set = sets.get(row.id)}
          {#if set}
            {@render setRow(set)}
            {#if hasNotes(set, sets.values(), downloads.quietRepeats)}
              <tr class="notes" class:selected={set.shown.every((r) => downloads.selected.has(r.id))} data-set={set.key} onclick={(e) => clickSet(e, set)}>
                <td colspan="7"><SetNotes {set} /></td>
              </tr>
            {/if}
            {#if downloads.openSets.has(set.key)}
              {#each set.shown as p (p.id)}{@render line(p, true)}{/each}
            {/if}
          {:else}
            {@render line(row, false)}
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
</div>

<style>
  .wrap {
    flex: 1;
    min-width: 0;
    overflow: auto;
    container-type: inline-size;
  }
  .empty {
    margin: 80px auto;
    text-align: center;
    color: var(--muted);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
    min-width: 616px;
  }
  th {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 0;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
    color: var(--muted);
    font-weight: 700;
    text-align: left;
  }
  th button {
    width: 100%;
    padding: 8px;
    border: none;
    border-radius: 0;
    background: none;
    text-align: inherit;
    color: inherit;
  }
  /* Sorting is a frequent click: no press motion. */
  th button {
    font-weight: inherit;
    transition: none;
  }
  th button:active:not(:disabled) {
    transform: none;
  }
  th:not(:has(button)) {
    padding: 8px;
  }
  td {
    padding: 7px 8px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .arrow {
    display: inline-grid;
    place-items: center;
    width: 22px;
    height: 22px;
    margin: -3px 4px -3px -4px;
    padding: 0;
    border-color: transparent;
    background: none;
    color: var(--muted);
    vertical-align: middle;
    transform: rotate(-90deg);
  }
  .arrow.open {
    transform: none;
  }
  .count {
    margin-left: 6px;
    color: var(--muted);
  }
  tr.set .name {
    font-weight: 600;
  }
  tr.set .count {
    font-weight: 400;
  }
  tr.set:has(+ .notes) td {
    border-bottom-color: transparent;
  }
  tr.notes {
    cursor: default;
  }
  tr.notes td {
    padding: 0 8px 8px 32px;
    color: var(--muted);
  }
  tr.part .name {
    padding-left: 34px;
  }
  tr.selected td {
    background: var(--selected);
  }
  /* An edge marker, so selection does not rest on a tint that is darker than hover. */
  tr.selected td:first-child {
    box-shadow: inset 3px 0 0 var(--accent);
  }
  tbody tr:hover td {
    background: var(--surface-2);
  }
  tbody tr.selected:hover td {
    background: var(--selected-hover);
  }
  tbody tr:focus-visible {
    outline: 2px solid var(--accent-light);
    outline-offset: -2px;
  }
  .name {
    width: auto;
  }
  .num.added {
    width: 132px;
  }
  /*
   * Column widths and breakpoints, mirrored from COL / visibleColumns in lib/model.ts:
   * always shown 96 + 190 + 110 = 396; plus name 220 = 616 (table min-width);
   * speed +96 = 712, time left +96 = 808, added +132 = 940. The hide rules are max-width = threshold - 1.
   */
  @container (max-width: 939px) {
    .c-added {
      display: none;
    }
  }
  @container (max-width: 807px) {
    .c-eta {
      display: none;
    }
  }
  @container (max-width: 711px) {
    .c-speed {
      display: none;
    }
  }
  .num {
    width: 96px;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .status {
    width: 110px;
  }
  .status.bad {
    color: var(--error);
  }
  .progress {
    width: 190px;
  }
  .progress-cell {
    display: grid;
    grid-template-columns: 1fr 52px;
    align-items: center;
    gap: 8px;
  }
  .progress-cell span {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
</style>
