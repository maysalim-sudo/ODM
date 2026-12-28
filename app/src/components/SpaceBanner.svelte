<script lang="ts">
  import { space } from "../lib/space.svelte";
  import { spaceText } from "../lib/space";
  import Icon from "./Icon.svelte";

  const text = $derived(space.visible ? spaceText(space.report) : null);
</script>

{#if text || space.note || space.error}
  <div class="space">
    <div class="text" role="status">
      {#if text}<p><strong>{text.title}</strong> {text.detail}</p>{/if}
      {#if space.note}<p>{space.note}</p>{/if}
    </div>
    {#if space.error}<p class="bad" role="alert">{space.error}</p>{/if}
    {#if text}<button onclick={() => void space.move()} disabled={space.moving}>Save on another drive</button>{/if}
    <button class="x" aria-label="Hide" title="Hide" onclick={() => space.hide()}><Icon name="x" size={16} /></button>
  </div>
{/if}

<style>
  .space {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0 20px 10px;
    padding: 8px 8px 8px 14px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-lg);
    background: var(--selected);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  p {
    margin: 0;
    user-select: text;
  }
  .bad {
    flex: 1;
    color: var(--error);
  }
  button {
    flex: none;
  }
  .x {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    border-color: transparent;
    background: none;
    color: var(--muted);
  }
</style>
