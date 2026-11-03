<script lang="ts">
    import { onMount, type Snippet } from 'svelte'

    interface Props {
        class?: string
        children?: Snippet
    }

    const props: Props = $props()

    interface Section {
        id: string
        title: string
        element: HTMLElement | null
    }

    let sections: Section[] = $state([])
    let activeSection = $state<string | null>(null)
    let showSectionLinks = $state(false)
    let containerElement: HTMLElement | null = $state(null)
    let tabsElement: HTMLElement | null = $state(null)

    // The app shell's topbar is sticky, so the section tabs stick below it
    function stickyOffset(): number {
        const value = getComputedStyle(document.documentElement)
            .getPropertyValue('--wg-topbar-height')
            .trim()
        return Number.parseFloat(value) || 0
    }

    function updateActiveSectionFromScroll() {
        if (!containerElement || !tabsElement) {
            return
        }

        showSectionLinks =
            tabsElement.getBoundingClientRect().top <= stickyOffset() + 1

        const tabsBottomInViewport = showSectionLinks
            ? tabsElement.getBoundingClientRect().bottom
            : 0
        let closestSection: Section | null = null
        let closestDistance = Infinity

        sections.forEach(section => {
            if (!section.element) {
                return
            }

            const rect = section.element.getBoundingClientRect()
            // Distance from section top to the bottom of the sticky tabs
            const distanceFromTabs = rect.top - tabsBottomInViewport

            // Find the section closest to (just below) the sticky tabs
            if (
                rect.top < window.innerHeight &&
                distanceFromTabs >= -100 &&
                distanceFromTabs < closestDistance
            ) {
                closestDistance = distanceFromTabs
                closestSection = section
            }
        })

        // If nothing found, use the last section that has scrolled past the tabs
        if (!closestSection) {
            for (let i = sections.length - 1; i >= 0; i--) {
                const section = sections[i]
                if (!section) {
                    continue
                }
                if (section.element) {
                    const rect = section.element.getBoundingClientRect()
                    if (rect.top < tabsBottomInViewport) {
                        closestSection = section
                        break
                    }
                }
            }
        }

        if (closestSection && closestSection.id !== activeSection) {
            activeSection = closestSection.id
        }
    }

    onMount(() => {
        // Find all section elements
        const sectionElements = containerElement?.querySelectorAll(
            '[data-section]',
        ) as NodeListOf<HTMLElement>
        if (sectionElements) {
            sections = Array.from(sectionElements).map(el => ({
                // biome-ignore lint/style/noNonNullAssertion: x
                id: el.dataset.section!,
                // biome-ignore lint/style/noNonNullAssertion: x
                title: el.dataset.sectionTitle!,
                element: el,
            }))
            const firstSection = sections[0]
            if (firstSection) {
                activeSection = firstSection.id
            }
        }

        // Scroll event listener for responsive section tracking
        const handleScroll = () => {
            updateActiveSectionFromScroll()
        }

        window.addEventListener('scroll', handleScroll, { passive: true })
        window.addEventListener('resize', handleScroll)

        // Initial update
        updateActiveSectionFromScroll()

        return () => {
            window.removeEventListener('scroll', handleScroll)
            window.removeEventListener('resize', handleScroll)
        }
    })

    function scrollToSection(sectionId: string) {
        const headingElement = document.getElementById(`${sectionId}-heading`)
        if (headingElement) {
            activeSection = sectionId
            headingElement.scrollIntoView({
                behavior: 'smooth',
                block: 'start',
            })
        }
    }
</script>

<div class="sectioned-form-container {props.class ?? ''}">
    {#if sections.length > 0}
        <div
            class="sectioned-form-tabs-slot {showSectionLinks
                ? 'is-visible'
                : 'is-hidden'}"
        >
            <nav class="sectioned-form-tabs" bind:this={tabsElement}>
                <div class="tabs-inner">
                    {#each sections as section (section.id)}
                        <a
                            href={`#${section.id}-heading`}
                            class:active={activeSection === section.id}
                            onclick={event => {
                                event.preventDefault()
                                scrollToSection(section.id)
                            }}
                        >
                            {section.title}
                        </a>
                    {/each}
                </div>
            </nav>
        </div>
    {/if}

    <!-- Content -->
    <div class="sectioned-form-content" bind:this={containerElement}>
        {@render props.children?.()}
    </div>
</div>

<style lang="scss">
    .sectioned-form-container {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .sectioned-form-tabs-slot {
        position: sticky;
        top: var(--wg-topbar-height, 0px);
        z-index: 10;
        height: 52px;
        margin-bottom: -52px;
        transition: opacity 120ms ease-out;
    }

    .sectioned-form-tabs-slot.is-hidden {
        opacity: 0;
        pointer-events: none;
    }

    .sectioned-form-tabs-slot.is-visible {
        opacity: 1;
        pointer-events: auto;
    }

    .sectioned-form-tabs {
        padding: 8px 0;
        background: color-mix(in oklch, var(--wg-bg) 85%, transparent);
        backdrop-filter: blur(10px);
    }

    .tabs-inner {
        display: flex;
        gap: 4px;
        padding: 4px;
        width: fit-content;
        max-width: 100%;
        overflow-x: auto;
        white-space: nowrap;
        background: var(--wg-surface2);
        border-radius: 11px;
        scrollbar-width: none;

        a {
            display: inline-flex;
            align-items: center;
            height: 28px;
            padding: 0 12px;
            border-radius: 8px;
            color: var(--wg-muted);
            font: 500 13px var(--wg-sans);
            text-decoration: none;
            flex: none;

            &:hover {
                color: var(--wg-text);
            }

            &.active {
                background: var(--wg-surface);
                color: var(--wg-text);
                box-shadow:
                    0 1px 2px rgba(0, 0, 0, 0.08),
                    0 0 0 1px var(--wg-line);
            }
        }
    }

    .sectioned-form-content {
        flex: 1;
        min-width: 0;
    }
</style>
