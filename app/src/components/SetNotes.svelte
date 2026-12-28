<script lang="ts">
  import { downloads } from "../lib/downloads.svelte";
  import { missingText, repeatText, type ZipSet } from "../lib/sets";
  import Icon from "./Icon.svelte";

  /** What there is to say about a zip set, under its name in both views. */
  let { set }: { set: ZipSet } = $props();

  const missing = $derived(missingText(set));
  const repeat = $derived(downloads.quietRepeats.has(set.key) ? null : repeatText(set, downloads.collapsed.sets.values()));

  function press(e: MouseEvent, action: () => void) {
    e.stopPropagation();
    action();
  }

  function showOther() {
    const other = repeat?.other;
    if (!other) return;
    const ids = other.all.map((r) => r.id);
    downloads.setStatus("all");
    downloads.selectMany(ids, "one", ids);
    requestAnimationFrame(() => document.querySelector(`[data-set="${CSS.escape(other.key)}"]`)?.scrollIntoView({ block: "center" }));
  }
</script>

{#if missing}<div class="note">{missing}.</div>{/if}
{#if repeat}
  <div class="note">
    <span>{repeat.text}</span>
    <button class="link" onclick={(e) => press(e, showOther)} ondblclick={(e) => e.stopPropagation()}>Show it</button>
    <button class="link x" aria-label="Hide this note" title="Hide" onclick={(e) => press(e, () => downloads.quietRepeat(set.key))}><Icon name="x" size={14} /></button>
  </div>
{/if}

<style>
  .note {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    margin-top: 6px;
    font-size: 12px;
    white-space: normal;
  }
  .link {
    padding: 2px 6px;
    border-color: transparent;
    background: none;
    color: var(--accent);
  }
  .x {
    display: grid;
    place-items: center;
    color: var(--muted);
  }
</style>
