<script lang="ts">
  import { icons, type IconName } from "./icons";

  /// Always next to a text, or inside a button that has a name: it says nothing
  /// on its own.
  let {
    name,
    size = 18,
    filled = false,
    draw = false,
  }: {
    name: IconName;
    size?: number;
    filled?: boolean;
    /// Its line is drawn when it appears, for something that has just ended well.
    draw?: boolean;
  } = $props();
</script>

<svg class={["icon", { filled, draw }]} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <!-- Fixed strokes of `icons.ts`, never something from outside. -->
  {@html icons[name]}
</svg>
