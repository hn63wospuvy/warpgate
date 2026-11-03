import type { Terminal } from '@xterm/xterm'
import { encodeKey, type SpecialKey } from './keys'

const NO_MODS = { ctrl: false, alt: false, shift: false }
/** Finger travel before a touch counts as a swipe rather than a tap */
const SLOP_PX = 8
/** Stop the inertial scroll below this speed (px/ms) */
const MIN_VELOCITY = 0.05
const FRICTION = 0.94

/**
 * Touch scrolling for an xterm.js terminal. xterm 6 only scrolls on wheel
 * events, so swipes did nothing on phones.
 *
 * - Normal buffer (shell): vertical swipes scroll the scrollback, with inertia.
 * - Alternate buffer (less, vim, htop, man…): there is no scrollback, so like a
 *   desktop terminal's mouse wheel, vertical swipes send ↑/↓ and horizontal
 *   swipes send ←/→ (e.g. `less -S`).
 *
 * `sendInput` is called with encoded key sequences for the alternate buffer.
 * Returns a function that detaches the listeners.
 */
export function attachTouchScroll(
    el: HTMLElement,
    terminal: Terminal,
    sendInput: (data: string) => void,
): () => void {
    let lastX = 0
    let lastY = 0
    let lastTime = 0
    let startX = 0
    let startY = 0
    let axis: 'x' | 'y' | null = null
    // Sub-line remainders, so slow swipes still add up to whole lines
    let pendingY = 0
    let pendingX = 0
    let velocity = 0
    let frame = 0

    const cellHeight = () => el.clientHeight / Math.max(1, terminal.rows)
    const cellWidth = () => el.clientWidth / Math.max(1, terminal.cols)
    const inAlternateBuffer = () => terminal.buffer.active.type === 'alternate'

    function sendKey(key: SpecialKey, times: number) {
        const data = encodeKey(
            { special: key },
            NO_MODS,
            terminal.modes.applicationCursorKeysMode,
        )
        sendInput(data.repeat(times))
    }

    /** dy > 0: finger moved down, i.e. reveal older content */
    function scrollByPixels(dy: number) {
        pendingY += dy
        const lines = Math.trunc(pendingY / cellHeight())
        if (!lines) {
            return
        }
        pendingY -= lines * cellHeight()
        if (inAlternateBuffer()) {
            sendKey(lines > 0 ? 'ArrowUp' : 'ArrowDown', Math.abs(lines))
        } else {
            terminal.scrollLines(-lines)
        }
    }

    /** dx > 0: finger moved right, i.e. reveal content on the left */
    function panByPixels(dx: number) {
        if (!inAlternateBuffer()) {
            return
        }
        pendingX += dx
        const cols = Math.trunc(pendingX / cellWidth())
        if (!cols) {
            return
        }
        pendingX -= cols * cellWidth()
        sendKey(cols > 0 ? 'ArrowLeft' : 'ArrowRight', Math.abs(cols))
    }

    function stopInertia() {
        cancelAnimationFrame(frame)
        frame = 0
        velocity = 0
    }

    function inertia() {
        let previous = performance.now()
        const step = (now: number) => {
            const dt = now - previous
            previous = now
            velocity *= FRICTION ** (dt / 16)
            if (Math.abs(velocity) < MIN_VELOCITY) {
                stopInertia()
                return
            }
            scrollByPixels(velocity * dt)
            frame = requestAnimationFrame(step)
        }
        frame = requestAnimationFrame(step)
    }

    function onTouchStart(e: TouchEvent) {
        stopInertia()
        const touch = e.touches[0]
        if (e.touches.length !== 1 || !touch) {
            axis = null
            return
        }
        startX = lastX = touch.clientX
        startY = lastY = touch.clientY
        lastTime = e.timeStamp
        axis = null
        pendingX = 0
        pendingY = 0
    }

    function onTouchMove(e: TouchEvent) {
        const touch = e.touches[0]
        if (e.touches.length !== 1 || !touch) {
            return
        }
        if (!axis) {
            const dx = touch.clientX - startX
            const dy = touch.clientY - startY
            if (Math.hypot(dx, dy) < SLOP_PX) {
                return
            }
            axis = Math.abs(dy) >= Math.abs(dx) ? 'y' : 'x'
        }
        // We handle the gesture; keep the browser from panning or zooming the page
        e.preventDefault()
        const dt = Math.max(1, e.timeStamp - lastTime)
        if (axis === 'y') {
            const dy = touch.clientY - lastY
            velocity = dy / dt
            scrollByPixels(dy)
        } else {
            panByPixels(touch.clientX - lastX)
        }
        lastX = touch.clientX
        lastY = touch.clientY
        lastTime = e.timeStamp
    }

    function onTouchEnd() {
        // A finger resting still before lifting means no fling
        const idle = performance.now() - lastTime > 80
        if (axis === 'y' && !idle && Math.abs(velocity) > 0.3) {
            inertia()
        }
        axis = null
    }

    // Capture phase: xterm's own gesture handling stops some touch events from
    // bubbling (notably in the alternate buffer)
    el.addEventListener('touchstart', onTouchStart, {
        passive: true,
        capture: true,
    })
    el.addEventListener('touchmove', onTouchMove, {
        passive: false,
        capture: true,
    })
    el.addEventListener('touchend', onTouchEnd, {
        passive: true,
        capture: true,
    })
    el.addEventListener('touchcancel', onTouchEnd, {
        passive: true,
        capture: true,
    })

    return () => {
        stopInertia()
        el.removeEventListener('touchstart', onTouchStart, { capture: true })
        el.removeEventListener('touchmove', onTouchMove, { capture: true })
        el.removeEventListener('touchend', onTouchEnd, { capture: true })
        el.removeEventListener('touchcancel', onTouchEnd, { capture: true })
    }
}
