<script lang="ts">
    // API tokens now live on the combined profile page; this route keeps old
    // links (including `?create=true&label=…&expiry=…`) working.
    import Profile from './Profile.svelte'
</script>

<Profile focus="api-tokens" />
