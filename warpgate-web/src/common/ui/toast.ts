import { writable } from 'svelte/store'

export const toastMessage = writable<string | null>(null)

let timer: ReturnType<typeof setTimeout> | undefined

export function showToast(message: string): void {
    clearTimeout(timer)
    toastMessage.set(message)
    timer = setTimeout(() => toastMessage.set(null), 2200)
}
