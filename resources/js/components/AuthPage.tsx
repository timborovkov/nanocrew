import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';

import Logo from '@/components/Logo';
import { useBadge } from '@/lib/badge';

interface Props {
    title: string;
    children: ReactNode;
}

export default function AuthPage({ title, children }: Props) {
    useBadge();

    return (
        <main className="mx-auto flex min-h-dvh max-w-sm flex-col justify-center gap-8 px-5 py-12">
            <Head title={title} />
            <div className="space-y-8">
                <Logo />
                <h1 className="text-heading1 font-semibold">{title}</h1>
            </div>
            {children}
        </main>
    );
}
