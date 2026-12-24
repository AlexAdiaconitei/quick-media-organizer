<script lang="ts">
  import type { Snippet } from "svelte";

  /// Order matters: shared pieces first, so an area can refine them.
  import "../app.css";
  import "$lib/styles/controls.css";
  import "$lib/styles/dialogs.css";
  import "$lib/styles/shell.css";
  import "$lib/styles/home.css";
  import "$lib/styles/workspace.css";
  import "$lib/styles/preview.css";
  import "$lib/styles/shortcuts.css";
  import "$lib/styles/trim.css";
  import "$lib/styles/support.css";
  import "$lib/styles/batch.css";
  import "$lib/styles/batch-run.css";
  import "$lib/styles/demo.css";

  let { children }: { children: Snippet } = $props();
</script>

{@render children()}
