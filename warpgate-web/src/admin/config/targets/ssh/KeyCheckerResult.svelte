<script lang="ts" module>
    export class Key {
        constructor(
            public type: string,
            public publicKeyBase64: string,
        ) {}

        toString(): string {
            return `${this.type} ${this.publicKeyBase64}`
        }
    }

    export type CheckResult =
        | {
              state: 'key-valid'
          }
        | {
              state: 'key-invalid'
              trustedKeys: Key[]
              actualKey: Key
          }
        | {
              state: 'key-unknown'
              actualKey: Key
          }
</script>
<script lang="ts">
    import { CircleCheck, ShieldAlert, TriangleAlert } from '@lucide/svelte'
    import CopyableTextArea from 'common/CopyableTextArea.svelte'

    interface Props {
        result: CheckResult
    }

    let { result }: Props = $props()
</script>

{#if result.state === 'key-valid'}
    <div class="line ok">
        <CircleCheck size={16} />
        Remote host key is trusted
    </div>
{/if}

{#if result.state === 'key-unknown'}
    <div class="line warn">
        <TriangleAlert size={16} />
        Remote host key is not trusted yet
    </div>
    <div class="keys">
        <CopyableTextArea
            label="Remote key"
            value={`${result.actualKey.type} ${result.actualKey.publicKeyBase64}`}
        />
    </div>
{/if}

{#if result.state === 'key-invalid'}
    <div class="line danger">
        <ShieldAlert size={16} />
        Remote host key has changed!
    </div>
    <div class="keys">
        {#each result.trustedKeys as key (key)}
            <CopyableTextArea
                label="Known trusted key"
                value={`${key.type} ${key.publicKeyBase64}`}
            />
        {/each}
        <CopyableTextArea
            label="Current remote key"
            value={`${result.actualKey.type} ${result.actualKey.publicKeyBase64}`}
        />
    </div>
{/if}

<style lang="scss">
    .line {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 30px;
        font: 500 13px var(--wg-sans);

        :global(svg) {
            flex: none;
        }

        &.ok {
            color: var(--wg-ok);
        }

        &.warn {
            color: var(--wg-warn);
        }

        &.danger {
            color: var(--wg-danger);
        }
    }

    .keys {
        margin-top: 8px;
        min-width: 0;

        :global(.form-floating:last-child) {
            margin-bottom: 0;
        }
    }
</style>
