import { resolve } from 'node:path';

import inertia from '@inertiajs/vite';
import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig } from 'vite';

interface Modules {
    getModuleInfo: (id: string) => { importedIds: string[] } | null;
}

/** Names the chunk for all that these files need, and what that needs in turn. */
function neededBy(name: string, files: string[]) {
    const entries = files.map((file) => resolve(import.meta.dirname, 'resources/js', file));
    let needed: Set<string> | undefined;

    return (id: string, modules: Modules): string | null => {
        if (!needed) {
            needed = new Set(entries);

            // A set also goes through what's added meanwhile...
            for (const module of needed) {
                modules.getModuleInfo(module)?.importedIds.forEach((other) => needed?.add(other));
            }

            entries.forEach((entry) => needed?.delete(entry));
        }

        return needed.has(id) ? name : null;
    };
}

export default defineConfig({
    // Lists what the build contains, because those licences ask for it...
    build: {
        license: { fileName: 'licenses.md' },
        rolldownOptions: {
            output: {
                // By itself a shared one has the names of all pages that share it...
                chunkFileNames: ({ name }) =>
                    `assets/${name.startsWith('shared') ? 'shared' : '[name]'}-[hash].js`,
                // Browsers ask a server without HTTPS for six files at a time, and the smallest takes as long
                // to get there and back as a big one. By itself each page would be over a hundred...
                codeSplitting: {
                    groups: [
                        // What every page needs. Libraries change less often than our own code...
                        {
                            name: 'libraries',
                            tags: ['$initial'],
                            test: /node_modules/,
                            priority: 4,
                        },
                        { name: 'shell', tags: ['$initial'], priority: 3 },
                        // What logging in takes, apart from what only comes after it...
                        {
                            name: neededBy('entrance', [
                                'pages/Auth/Login.tsx',
                                'pages/Auth/Register.tsx',
                                'pages/Invite.tsx',
                            ]),
                            priority: 2,
                        },
                        {
                            name: neededBy('layouts', [
                                'layouts/index.ts',
                                'pages/Nanos/Index.tsx',
                            ]),
                            priority: 1,
                        },
                        // What some of them share, by which ones those are...
                        {
                            name: 'shared',
                            minShareCount: 2,
                            entriesAware: true,
                            entriesAwareMergeThreshold: 8_000,
                        },
                    ],
                },
            },
        },
    },
    plugins: [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            detectTls: false,
        }),
        inertia(),
        react(),
        // So a page only draws what changed, without `memo` everywhere...
        babel({ presets: [reactCompilerPreset()] }),
        tailwindcss(),
    ],
    server: {
        host: 'localhost',
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
