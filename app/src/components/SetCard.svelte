<script lang="ts">
  import * as api from "../lib/api";
  import { downloads } from "../lib/downloads.svelte";
  import { formatEta, formatSpeed } from "../lib/format";
  import type { RowAction } from "../lib/home";
  import { canPause, canResume, isActive, progressPct } from "../lib/model";
  import { queueSchedule } from "../lib/queueSchedule.svelte";
  import { setHeld, setSummary, type ZipSet } from "../lib/sets";
  import { space } from "../lib/space.svelte";
  import Icon from "./Icon.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import RowMenu from "./RowMenu.svelte";
  import SetNotes from "./SetNotes.svelte";

  let {
    set,
    line = null,
    moves = [],
    grip,
    dragging = false,
    dropEdge = null,
    onmove,
    onremove,
    onselect,
  }: {
    set: ZipSet;
    /** Its place in the queue; only in Up next. */
    line?: string | null;
    moves?: RowAction[];
    grip?: (e: PointerEvent) => void;
    dragging?: boolean;
    dropEdge?: "top" | "bottom" | null;
    onmove?: (a: RowAction) => void;
    onremove: () => void;
    onselect: (mode: "one" | "toggle" | "range") => void;
  } = $props();

  const row = $derived(set.total);
  const open = $derived(downloads.openSets.has(set.key));
  const picked = $derived(set.shown.every((r) => downloads.selected.has(r.id)));
  const running = $derived(isActive(row.state));
  const held = $derived(row.state === "queued" ? (setHeld(set, space.report) ?? queueSchedule.wait) : null);
  const summary = $derived(
    [setSummary(set), row.eta_s === null ? null : `${formatEta(row.eta_s)} left`, held, line].filter(Boolean).join(" · "),
  );
  const pausable = $derived(set.all.filter(canPause));
  const resumable = $derived(set.all.filter((r) => canResume(r, queueSchedule.wait !== null)));

  function click(e: MouseEvent) {
    onselect(e.shiftKey ? "range" : e.ctrlKey || e.metaKey ? "toggle" : "one");
  }

  function key(e: KeyboardEvent) {
    if (e.target !== e.currentTarget) return;
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
      e.preventDefault();
      const move = e.key === "ArrowUp" ? "move-up" : "move-down";
      if (moves.includes(move)) onmove?.(move);
    } else if (e.key === "Enter") downloads.toggleSet(set.key);
    else if (e.key === "ArrowRight") downloads.toggleSet(set.key, true);
    else if (e.key === "ArrowLeft") downloads.toggleSet(set.key, false);
    else if (e.key === " ") {
      e.preventDefault();
      onselect("toggle");
    }
  }

  function press(e: MouseEvent, action: () => void) {
    e.stopPropagation();
    action();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<li
  class="card"
  class:selected={picked}
  class:bad={set.failed > 0}
  class:dragging
  class:drop-top={dropEdge === "top"}
  class:drop-bottom={dropEdge === "bottom"}
  data-set={set.key}
  tabindex="0"
  aria-label={`${set.name}, ${set.all.length} zips. ${summary}`}
  onclick={click}
  ondblclick={() => downloads.toggleSet(set.key)}
  onkeydown={key}
>
  {#if grip}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <span class="grip" title="Drag to change the order" onpointerdown={grip} onclick={(e) => e.stopPropagation()}>
      <Icon name="grip" />
    </span>
  {/if}
  <button
    class="arrow"
    class:open
    aria-expanded={open}
    aria-label={`${open ? "Hide" : "Show"} the ${set.shown.length} zips of ${set.name}`}
    onclick={(e) => press(e, () => downloads.toggleSet(set.key))}
    ondblclick={(e) => e.stopPropagation()}
  >
    <Icon name="chevron" />
  </button>
  <span class="tile" class:live={running} class:bad={set.failed > 0} aria-hidden="true"><Icon name="archive" size={20} /></span>
  <div class="text">
    <div class="name" title={set.name}>{set.name}<span class="count">{set.all.length} zips</span></div>
    <div class="summary" title={summary}>{summary}</div>
    {#if row.state !== "completed" && row.size}<div class="progress"><ProgressBar value={progressPct(row)} state={row.state} /></div>{/if}
    <SetNotes {set} />
  </div>
  {#if row.speed_bps > 0}<span class="speed">{formatSpeed(row.speed_bps)}</span>{/if}
  <div class="actions">
    {#if pausable.length > 0}
      <button class="icon" title="Pause all its zips" aria-label={`Pause ${set.name}`} onclick={(e) => press(e, () => void downloads.run(() => api.pause(pausable.map((r) => r.id))))}><Icon name="pause" /></button>
    {:else if resumable.length > 0}
      <button aria-label={`Resume ${set.name}`} onclick={(e) => press(e, () => void downloads.run(() => api.resume(resumable.map((r) => r.id))))}>Resume</button>
    {/if}
    <RowMenu actions={[...moves, "remove"]} name={set.name} onchoose={(a) => (a === "remove" ? onremove() : onmove?.(a))} />
  </div>
</li>

<style>
  .card {
    display: flex;
    align-items: center;
    gap: 14px;
    min-height: 68px;
    padding: 10px 14px;
    border: 1px solid transparent;
    border-radius: var(--radius-lg);
    background: var(--surface);
    cursor: pointer;
    list-style: none;
  }
  .card.bad {
    border-color: var(--error);
  }
  .card.dragging {
    opacity: 0.5;
  }
  .card.drop-top {
    box-shadow: 0 -2px 0 var(--accent);
  }
  .card.drop-bottom {
    box-shadow: 0 2px 0 var(--accent);
  }
  .card.selected {
    background: var(--selected);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  @media (forced-colors: active) {
    .card.selected {
      outline: 2px solid Highlight;
    }
  }
  .grip {
    display: grid;
    place-items: center;
    flex: none;
    margin: -10px -8px -10px -6px;
    padding: 10px 2px;
    color: var(--muted);
    cursor: grab;
    touch-action: none;
  }
  .arrow,
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
  .arrow {
    margin: 0 -8px 0 -6px;
    transform: rotate(-90deg);
  }
  .arrow.open {
    transform: none;
  }
  .tile {
    display: grid;
    place-items: center;
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-lg);
    background: var(--surface-2);
  }
  .tile.live {
    color: var(--accent);
  }
  .tile.bad {
    background: var(--error-tint);
    color: var(--error);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .name {
    overflow: hidden;
    font-size: 14px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    margin-left: 8px;
    color: var(--muted);
    font-weight: 400;
  }
  .summary {
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .progress {
    margin-top: 6px;
    max-width: 90%;
  }
  .speed {
    flex: none;
    font-weight: 600;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    align-items: center;
    flex: none;
    gap: 6px;
    margin-top: 0;
  }
</style>
