import inertia from '@inertiajs/vite';
import babel from '@rolldown/plugin-babel';
import tailwindcss from '@tailwindcss/vite';
import react, { reactCompilerPreset } from '@vitejs/plugin-react';
import laravel from 'laravel-vite-plugin';
import { defineConfig } from 'vite';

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
                            priority: 2,
                        },
                        { name: 'shell', tags: ['$initial'], priority: 1 },
                        // What some of them share, by which ones those are...
                        {
                            name: 'shared',
                            minShareCount: 2,
                            entriesAware: true,
                            entriesAwareMergeThreshold: 40_000,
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
