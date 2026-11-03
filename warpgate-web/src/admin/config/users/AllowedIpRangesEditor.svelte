<script lang="ts">
    import { Plus, X } from '@lucide/svelte'
    import { Input } from '@sveltestrap/sveltestrap'

    interface Props {
        ranges: string[] | null | undefined
    }

    let { ranges = $bindable() }: Props = $props()

    const cidrRegex =
        /^(\d{1,3}\.){3}\d{1,3}\/\d{1,2}$|^[0-9a-fA-F:]+\/\d{1,3}$/
    function isValidCidr(value: string | undefined | null): boolean {
        if (!value?.trim()) {
            return true
        }
        return cidrRegex.test(value.trim())
    }

    function addIpRange() {
        if (!ranges) {
            ranges = []
        }
        ranges = [...ranges, '']
    }

    function removeIpRange(index: number) {
        if (!ranges) {
            return
        }
        ranges = ranges.filter((_, i) => i !== index)
    }
</script>

<div class="ip-ranges">
    <!-- svelte-ignore a11y_label_has_associated_control -->
    <label class="form-label">Allowed IP ranges (CIDR)</label>
    {#if ranges?.length}
        <div class="rows">
            {#each ranges as range, index (index)}
                <div class="range-row">
                    <Input
                        class="mono"
                        placeholder="e.g. 192.168.1.0/24"
                        value={range}
                        on:input={e => {
                            if (ranges) {
                                ranges[index] = e.target.value
                                ranges = [...ranges]
                            }
                        }}
                        invalid={!!range?.trim() && !isValidCidr(range)}
                    />
                    <button
                        type="button"
                        class="btn btn-ghost btn-icon"
                        aria-label="Remove IP range"
                        title="Remove"
                        onclick={() => removeIpRange(index)}
                    >
                        <X size={16} />
                    </button>
                </div>
                {#if range?.trim() && !isValidCidr(range)}
                    <small class="invalid">
                        Invalid CIDR notation. Use a format like 192.168.1.0/24
                        or 10.0.0.1/32.
                    </small>
                {/if}
            {/each}
        </div>
    {/if}
    <button
        type="button"
        class="btn btn-secondary btn-sm add"
        onclick={addIpRange}
    >
        <Plus size={14} />
        Add IP range
    </button>
    <small class="form-text">
        If set, only connections from these IP ranges will be allowed. Use CIDR
        notation (e.g. 10.0.0.0/8, 192.168.1.0/24, or a single IP like
        1.2.3.4/32). Leave empty to allow all IPs.
    </small>
</div>

<style lang="scss">
    .ip-ranges {
        display: flex;
        flex-direction: column;
        gap: 8px;
        min-width: 0;

        .form-label {
            margin-bottom: 0;
        }
    }

    .rows {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .range-row {
        display: flex;
        align-items: center;
        gap: 8px;
        max-width: 420px;
    }

    .invalid {
        color: var(--wg-danger);
        font-size: 12px;
    }

    .add {
        align-self: flex-start;
    }
</style>
