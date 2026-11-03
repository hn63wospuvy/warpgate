<script lang="ts">
    // Credentials now live on the combined profile page; this route keeps
    // old links working and scrolls to the sign-in section.
    import Profile from './Profile.svelte'
</script>

<Profile focus="credentials" />
