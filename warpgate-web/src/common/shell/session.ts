import { navigateToExternalUrl } from 'common/helpers'
import { api } from 'gateway/lib/api'
import { reloadServerInfo } from 'gateway/lib/store'

export async function logout(): Promise<void> {
    await api.logout()
    await reloadServerInfo()
    location.href = '/@warpgate'
}

export async function singleLogout(): Promise<void> {
    const response = await api.initiateSsoLogout()
    navigateToExternalUrl(response.url)
}

export function initials(name: string): string {
    const [first, second] = name.split(/[\s._@-]+/).filter(Boolean)
    const letters =
        first && second ? first.charAt(0) + second.charAt(0) : name.slice(0, 2)
    return letters.toUpperCase()
}
