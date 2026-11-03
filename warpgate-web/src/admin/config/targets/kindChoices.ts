import { TargetKind } from 'gateway/lib/api'

export interface KindChoice {
    value: TargetKind
    description: string
    experimental?: boolean
}

/** Target kinds offered when creating a target, in display order */
export const KIND_CHOICES: KindChoice[] = [
    {
        value: TargetKind.Ssh,
        description: 'Expose access to shell, SFTP and port forwarding',
    },
    {
        value: TargetKind.Http,
        description: 'Warpgate will act as a reverse proxy',
    },
    {
        value: TargetKind.MySql,
        description: 'Expose access to a database server',
    },
    {
        value: TargetKind.Postgres,
        description: 'Expose access to a database server',
    },
    {
        value: TargetKind.Kubernetes,
        description: 'Expose Kubernetes API protocol for tools like kubectl',
    },
    {
        value: TargetKind.Vnc,
        description: 'Access a remote desktop in the browser',
    },
    {
        value: TargetKind.Rdp,
        description: 'Access a Windows remote desktop in the browser',
    },
]
