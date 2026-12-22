import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Glyph from '@/components/Glyph';

export default function AuthLayout({ title, children }: { title: string; children: ReactNode }) {
    return (
        <main className="mx-auto flex min-h-screen max-w-sm flex-col justify-center gap-8 px-5 py-12">
            <Head title={title} />
            <div className="space-y-5">
                <div className="flex gap-3">
                    {[1, 2, 3, 4].map((seed) => (
                        <Glyph key={seed} seed={seed} className="size-8" />
                    ))}
                </div>
                <h1 className="text-3xl font-semibold tracking-tight">{title}</h1>
            </div>
            {children}
        </main>
    );
}
