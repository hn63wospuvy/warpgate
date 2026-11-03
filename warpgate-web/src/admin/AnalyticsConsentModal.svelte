<script lang="ts">
    import {
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import { AnalyticsConsent, api } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { reloadServerInfo } from 'gateway/lib/store'
    import AnalyticsPreview from './AnalyticsPreview.svelte'
    import HelpText from './lib/HelpText.svelte'

    interface Props {
        isOpen?: boolean
        initialConsent?: AnalyticsConsent
        initialNormal?: boolean
        onsaved?: () => void
    }

    let {
        isOpen = $bindable(false),
        initialConsent,
        initialNormal = false,
        onsaved,
    }: Props = $props()

    type Choice = 'normal' | 'reduced' | 'off'

    function initialChoice(): Choice {
        if (initialConsent === AnalyticsConsent.Off) {
            return 'off'
        }
        if (initialConsent === AnalyticsConsent.On) {
            return initialNormal ? 'normal' : 'reduced'
        }
        return 'normal'
    }

    let choice = $state<Choice>(initialChoice())

    // Reset the selection each time the modal is (re)opened.
    let wasOpen = false
    $effect(() => {
        if (isOpen && !wasOpen) {
            choice = initialChoice()
        }
        wasOpen = isOpen
    })

    async function save() {
        const consent =
            choice === 'off' ? AnalyticsConsent.Off : AnalyticsConsent.On
        await api.updateParameters({
            parameterUpdate: {
                analyticsConsent: consent,
                analyticsNormal: choice === 'normal',
            },
        })
        await reloadServerInfo()
        isOpen = false
        onsaved?.()
    }
</script>

<Modal class="wg-config" {isOpen} size="lg">
    <ModalHeader>Installation counter</ModalHeader>
    <ModalBody>
        <div class="intro">
            <p>
                Warpgate can send a heartbeat request so that the project can
                count active installations and their sizes. It's off unless you
                enable it.
            </p>
            <p>
                Below, you can see the exact payload that would get sent -
                nothing more.
            </p>
        </div>

        <div class="layout">
            <div class="choices">
                <label class="choice" class:active={choice === 'normal'}>
                    <input type="radio" bind:group={choice} value="normal">
                    <div>Version + approximate stats</div>
                </label>
                <label class="choice" class:active={choice === 'reduced'}>
                    <input type="radio" bind:group={choice} value="reduced">
                    <div>Version only</div>
                </label>
                <label class="choice" class:active={choice === 'off'}>
                    <input type="radio" bind:group={choice} value="off">
                    <div>Nothing at all</div>
                </label>
                <HelpText class="mt-2">
                    You can change this later under <em>Global Parameters</em>.
                </HelpText>
                {#if choice !== 'off'}
                    <HelpText>
                        Warpgate uses OpenPanel, which is an open-source
                        statistics platform. It is hosted in the EU, does not
                        store IP addresses and is GDPR compliant.
                    </HelpText>
                    <HelpText>
                        The instance ID is random and is not derived from the
                        environment.
                    </HelpText>
                    <HelpText>
                        Only a single heartbeat is sent per day.
                    </HelpText>
                {/if}
            </div>

            {#if choice !== 'off'}
                <div class="preview">
                    <AnalyticsPreview normal={choice === 'normal'} />
                </div>
            {/if}
        </div>
    </ModalBody>
    <ModalFooter>
        <AsyncButton
            type="button"
            color="primary"
            class="modal-button"
            click={save}
        >
            Save selection
        </AsyncButton>
    </ModalFooter>
</Modal>

<style lang="scss">
    .intro p {
        margin: 0 0 8px;
        font-size: 14px;
        line-height: 1.5;
    }

    .layout {
        display: flex;
        flex-wrap: wrap;
        gap: 20px;
        margin-top: 16px;
    }

    .choices {
        flex: 1 1 240px;
        display: flex;
        flex-direction: column;
        gap: 8px;
        min-width: 0;
    }

    .preview {
        flex: 1 1 280px;
        min-width: 0;
    }

    .choice {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 10px 12px;
        border: 1px solid var(--wg-line-strong);
        border-radius: var(--wg-radius);
        font: 500 14px var(--wg-sans);
        cursor: pointer;

        input {
            accent-color: var(--wg-accent);
        }

        &.active {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);
        }
    }
</style>
