<script lang="ts">
  import { onMount } from "svelte";

  import { removeSplash } from "$lib/splash";

  let { data } = $props();

  onMount(removeSplash);
</script>

<data.Demo />
