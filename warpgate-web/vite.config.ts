import fs from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig, type Plugin } from 'vite'

/**
 * pdf.js loads its image decoders (JPEG 2000, JBIG2, colour management), ICC
 * profiles, standard fonts and CMaps by file name from a base URL, so they're copied to a fixed
 * path instead of going through Vite's hashed asset names. QuickJS (scripts
 * inside PDFs) is deliberately left out.
 */
function pdfjsAssets(): Plugin {
    const root = path.dirname(
        createRequire(import.meta.url).resolve('pdfjs-dist/package.json'),
    )
    const dirs: Record<string, (name: string) => boolean> = {
        wasm: name =>
            !name.startsWith('quickjs') && !name.startsWith('LICENSE'),
        standard_fonts: () => true,
        cmaps: () => true,
        iccs: () => true,
    }
    return {
        name: 'warpgate-pdfjs-assets',
        apply: 'build',
        generateBundle() {
            for (const [dir, include] of Object.entries(dirs)) {
                for (const name of fs.readdirSync(path.join(root, dir))) {
                    if (include(name)) {
                        this.emitFile({
                            type: 'asset',
                            fileName: `assets/pdfjs/${dir}/${name}`,
                            source: fs.readFileSync(path.join(root, dir, name)),
                        })
                    }
                }
            }
        },
    }
}

// https://vitejs.dev/config/
export default defineConfig({
    plugins: [svelte(), pdfjsAssets()],
    base: '/@warpgate',
    build: {
        sourcemap: true,
        manifest: true,
        commonjsOptions: {
            include: [
                'src/gateway/lib/api-client/dist/*.js',
                'src/admin/lib/api-client/dist/*.js',
                '**/*.js',
            ],
            transformMixedEsModules: true,
        },
        rollupOptions: {
            input: {
                admin: 'src/admin/index.html',
                gateway: 'src/gateway/index.html',
                embed: 'src/embed/index.ts',
            },
        },
    },
    resolve: {
        tsconfigPaths: true,
    },
})
