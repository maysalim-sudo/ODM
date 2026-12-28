<script lang="ts">
  import * as api from "../lib/api";
  import { downloads } from "../lib/downloads.svelte";
  import { deleteQuestion, withoutText } from "../lib/extract";
  import { extraction } from "../lib/extract.svelte";
  import { canExtract, missingText, repeatText, type ZipSet } from "../lib/sets";
  import Icon from "./Icon.svelte";

  /** What there is to say or do about a zip set, under its name in both views. */
  let { set }: { set: ZipSet } = $props();

  const missing = $derived(missingText(set));
  const repeat = $derived(downloads.quietRepeats.has(set.key) ? null : repeatText(set, downloads.collapsed.sets.values()));
  const ready = $derived(canExtract(set));
  const e = $derived(extraction.state[set.key]);

  function showOther() {
    const other = repeat?.other;
    if (!other) return;
    const ids = other.all.map((r) => r.id);
    downloads.setStatus("all");
    downloads.selectMany(ids, "one", ids);
    requestAnimationFrame(() => document.querySelector(`[data-set="${CSS.escape(other.key)}"]`)?.scrollIntoView({ block: "center" }));
  }
</script>

{#snippet act(label: string, action: () => void, strong = false)}
  <button
    class:link={!strong}
    class:primary={strong}
    onclick={(ev) => {
      ev.stopPropagation();
      action();
    }}
    ondblclick={(ev) => ev.stopPropagation()}>{label}</button
  >
{/snippet}

{#snippet hide(label: string, action: () => void)}
  <button
    class="link x"
    aria-label={label}
    title="Hide"
    onclick={(ev) => {
      ev.stopPropagation();
      action();
    }}><Icon name="x" size={14} /></button
  >
{/snippet}

{#if missing && e?.phase !== "ask"}<div class="note">{missing}.</div>{/if}
{#if repeat}
  <div class="note">
    <span>{repeat.text}</span>
    {@render act("Show it", showOther)}
    {@render hide("Hide this note", () => downloads.quietRepeat(set.key))}
  </div>
{/if}
{#if ready}
  <div class="note" role="status">
    {#if !e}
      {@render act("Extract", () => void extraction.start(set), true)}
      <span>Puts everything into one folder.</span>
    {:else if e.phase === "ask"}
      <span>{withoutText(set)}</span>
      {@render act("Extract", () => void extraction.start(set, true))}
      {@render act("Not now", () => extraction.clear(set.key))}
    {:else if e.phase === "no-space"}
      <span class="bad">{e.text}</span>
      {@render act("Choose another folder", () => void extraction.elsewhere(set))}
      {@render act("Not now", () => extraction.clear(set.key))}
    {:else if e.phase === "running"}
      <span class="run">Extracting {e.pct}%</span>
      <span class="bar" aria-hidden="true"><span style:transform={`scaleX(${e.pct / 100})`}></span></span>
      {@render act("Cancel", () => extraction.cancel())}
    {:else if e.phase === "done"}
      <span>{e.text}</span>
      {@render act("Open folder", () => void downloads.run(() => api.openExtracted(set.key)))}
      {@render act("Delete the zips", () => extraction.askDelete(set.key, e.text))}
    {:else if e.phase === "delete"}
      <span>{deleteQuestion(set)}</span>
      {@render act("Delete", () => void extraction.deleteZips(set))}
      {@render act("Keep", () => extraction.keepZips(set.key, e.text))}
    {:else}
      <span class="bad">{e.text}</span>
      {@render act("Try again", () => void extraction.start(set, true))}
      {@render hide("Hide this message", () => extraction.clear(set.key))}
    {/if}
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
  .bad {
    color: var(--error);
  }
  .link {
    padding: 2px 6px;
    border-color: transparent;
    background: none;
    color: var(--accent);
  }
  .primary {
    padding: 4px 12px;
  }
  .x {
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .run {
    min-width: 92px;
    font-variant-numeric: tabular-nums;
  }
  .bar {
    width: 160px;
    height: 4px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--surface-2);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
    transform-origin: left;
    transition: transform 0.3s linear;
  }
  @media (prefers-reduced-motion: reduce) {
    .bar span {
      transition: none;
    }
  }
</style>
